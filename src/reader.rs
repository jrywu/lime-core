//! The one reader for the input tables in the common database.
//!
//! It has no C interface, and it does not know the host. The caller opens the read transaction, so that all rows of a list
//! come from one version of the data. `charset` has the filters for characters: use them in `visit`.
use crate::common::{self, KEPT, PLACED, TABLES};
use crate::sqlite::{Connection, Result, Statement};
use crate::uses;
use std::ffi::CString;

/// This table can have added rows: rows with a `basescore` below 0. They came later than the other rows, and they never take
/// the place of one. In the order of `basescore`, they are the last rows of their code.
const ADDED: &str = "cj";

/// The table with the selections of the user. `uses::order` gives the context for a list.
const NGRAM: &str = "ngram";

/// The search methods. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// One code
    Exact = 0,
    /// One code without its tones, in the column `code3r`. A table with places has no such column.
    Toneless,
    /// A code pattern, sorted by code. `*` matches any text and `?` matches one character.
    Codes,
    /// A code pattern, in the order of the table
    Pattern,
    /// All codes of a word that a program can show with the names of the keys. See `shown`.
    Word,
    /// The longer codes with this start, in the order of the table. `*` and `?` are plain characters.
    Beginning,
    /// The longer codes without tones with this start, in the column `code3r`. It is not a part of the C interface.
    BeginningToneless,
}

impl Search {
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Exact, Self::Toneless, Self::Codes, Self::Pattern, Self::Word, Self::Beginning].into_iter().find(|s| *s as i32 == number)
    }
}

/// The order of the rows of one table. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// The supplied order: the largest `basescore` first, and then `_id`. The selections of the user do not count.
    Table = 0,
    /// The rows that the user selected come first, the largest number of selections first. Then the supplied order.
    Selected,
    /// The order of LIME for an exact match: single characters with a selection or a `basescore` first, then the number of
    /// selections, then the supplied order
    Lime,
    /// Only `_id`. LIME uses it if the user switched the sorting off.
    Entered,
}

impl Order {
    /// The orders that the desktop can ask for. A selection of the user moves no row there.
    pub fn for_desktop(number: i32) -> Option<Self> {
        [Self::Table, Self::Entered].into_iter().find(|s| *s as i32 == number)
    }

    /// `uses` is the number of selections, see `statement`.
    fn columns(self) -> &'static str {
        match self {
            Self::Table => "coalesce(basescore,0) DESC,_id",
            Self::Selected => "uses DESC,coalesce(basescore,0) DESC,_id",
            Self::Lime => "length(word)=1 AND (uses>0 OR coalesce(basescore,0)>0) DESC,uses DESC,coalesce(basescore,0) DESC,_id",
            Self::Entered => "_id",
        }
    }

    /// The added rows of `cj` come last in a list with the order of the codes. Without this term, a new code would come
    /// before the first row that the user knows. A row that the user selected has its usual place.
    fn added_last(self) -> &'static str {
        match self {
            Self::Table => "coalesce(basescore,0)<0,",
            Self::Selected | Self::Lime => "coalesce(basescore,0)<0 AND uses<=0,",
            Self::Entered => "",
        }
    }
}

/// Each table of an input method, and the name of the method. The two names are different only for the tables of a LIME user that DIME keeps,
/// for example `lime_cj5` for `cj5`. The learning always has the name of the method.
fn inputs() -> impl Iterator<Item = (&'static str, &'static str)> {
    let kept = KEPT.into_iter().filter(|kept| TABLES.contains(&kept.0)).map(|(method, table)| (table, method));
    TABLES.into_iter().chain([common::ARRAY40]).map(|name| (name, name)).chain(kept)
}

/// The titles of the values of `Input`, in the table `im`
pub const VALUES: [&str; 5] = ["name", "selkey", "endkey", "imkeys", "imkeynames"];

/// An input method with rows in this file
pub struct Input {
    pub table: &'static str,
    pub method: &'static str,
    pub rows: i32,
    /// The number of keys of the longest code, also of a phrase
    pub longest: i32,
    /// The reader can use the table. An upgrade can still fill it.
    pub ready: bool,
    /// In the order of `VALUES`. `None` for a missing or empty value
    pub values: [Option<Vec<u16>>; 5],
}

/// All input methods with rows. The function only reads. A value that the file lacks never hides a table.
pub fn tables(db: &mut Connection) -> Result<Vec<Input>> {
    let known = common::columns(db, "main", "im", &["code", "title", "desc"])?.len() == 3;
    let mut found = Vec::new();
    for (table, method) in inputs() {
        if !common::exists(db, "main", table)? {
            continue;
        }
        let mut ready = !common::is_unfinished(db, table)?;
        let live = common::live(db, "main", table)?;
        let mut read = |longest: &str| -> Result<[i32; 2]> {
            let mut stmt = query(db, &format!("SELECT count(*),{longest} FROM main.[{table}] WHERE 1{live}"), &[])?;
            stmt.next()?;
            Ok([stmt.int(0), stmt.int(1)])
        };
        let [rows, longest] = match read("coalesce(max(length(code)),0)") {
            // The table has no codes, so no search can read it.
            Err(1) => {
                ready = false;
                read("0")?
            }
            result => result?,
        };
        if rows == 0 {
            continue;
        }
        let mut values = [const { None }; 5];
        if known {
            let name: Vec<_> = table.encode_utf16().collect();
            let mut stmt = query(db, "SELECT coalesce(title,''),coalesce(desc,'') FROM main.im WHERE code=?1 ORDER BY rowid", &[&name])?;
            while stmt.next()? {
                let title = String::from_utf16_lossy(&stmt.text(0)?);
                let Some(place) = VALUES.iter().position(|value| *value == title) else { continue };
                let value = stmt.text(1)?;
                if values[place].is_none() && !value.is_empty() {
                    values[place] = Some(value);
                }
            }
        }
        found.push(Input { table, method, rows, longest, ready, values });
    }
    Ok(found)
}

/// The input method and the code if this context of `lime_model_learn` is a selection from a list: `^#`, the name of the method, `/`, and
/// the code. `^#c/` is the short form for `cj`.
pub fn picked(context: &[u16]) -> Option<(&'static str, &[u16])> {
    let text = context.strip_prefix(&[b'^' as u16, b'#' as u16])?;
    let end = text.iter().position(|&ch| ch == u16::from(b'/'))?;
    let name = String::from_utf16(&text[..end]).ok()?;
    let name = if name == "c" { "cj" } else { &name };
    let (_, method) = inputs().find(|input| input.1 == name)?;
    Some((method, &text[end + 1..]))
}

/// Count one selection. The caller owns the transaction. An older database without the table, a table that an upgrade still
/// fills, and a word that the table does not have are not errors.
pub fn pick(db: &mut Connection, method: &str, code: &[u16], word: &[u16]) -> Result<()> {
    for (table, _) in inputs().filter(|input| input.1 == method) {
        if !common::exists(db, "main", table)? || common::is_unfinished(db, table)? {
            continue;
        }
        let live = common::live(db, "main", table)?;
        if query(db, &format!("SELECT 1 FROM main.[{table}] WHERE code=? AND word=?{live}"), &[code, word])?.next()? {
            return uses::add(db, &uses::order(method, code), word, 1);
        }
    }
    Ok(())
}

/// One table of a search
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub(crate) name: &'static str,
    /// The input method. A helper table has its own name here.
    method: &'static str,
    placed: bool,
    order: Order,
    /// Only a table with this start of its version counts. A table of the user can have the same name.
    supplied: Option<&'static str>,
}

impl Source {
    /// Only the names of the lists in `common` are tables. The result is `None` for another name, because a name of the
    /// host is never a part of a statement.
    pub fn new(name: &str, order: Order, supplied: bool) -> Option<Self> {
        let placed = PLACED.into_iter().find(|table| *table == name);
        let (name, method) = placed.map(|name| (name, name)).or_else(|| inputs().find(|input| input.0 == name))?;
        let supplied = if supplied { Some(common::supplier(name)?) } else { None };
        Some(Self { name, method, placed: placed.is_some(), order, supplied })
    }
}

#[derive(Debug, PartialEq)]
pub struct Row<'a> {
    /// The place of the table in the list of the call
    pub table: usize,
    /// The place of the text in the list of the call
    pub text: usize,
    pub id: i32,
    /// The place of the word in the list of its code, from 1. It is 0 in a table without places.
    pub place: i32,
    /// The number of selections by the user in the list of this code, and the supplied order. Both are 0 in a table with places.
    pub score: i32,
    pub base: i32,
    /// The full code, also in a search without tones
    pub code: &'a [u16],
    pub word: &'a [u16],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Complete,
    /// A table does not exist, has no rows, comes from another supplier, or an upgrade still fills it.
    Missing,
}

/// 行列30 uses a separate table for each extension group. The apostrophe ends a phrase code.
pub fn array_query(mode: i32, extensions: i32, text: &[u16]) -> Option<(Vec<Source>, Search, &[u16])> {
    const TABLES: [&str; 4] = ["array", "array_ext_b", "array_ext_cd", "array_ext_ej"];
    let main = TABLES.get(..=usize::try_from(extensions).ok()?)?;
    let pattern = text.iter().any(|&key| key == b'*' as u16 || key == b'?' as u16);
    let search = if pattern { Search::Pattern } else { Search::Exact };
    let (names, search, text): (&[&str], _, _) = match mode {
        0 | 1 if text.last() == Some(&(b'\'' as u16)) && text.len() > 1 => {
            (&["array_phrase"], search, &text[..text.len() - 1])
        }
        1 if !pattern && (1..=2).contains(&text.len()) => (&["array_shortcode"], search, text),
        0 | 1 if !text.is_empty() => (main, search, text),
        2 if !pattern && text.len() == 2 => (&["array_special"], Search::Exact, text),
        3 => (&["array_special"], Search::Word, text),
        4 => (main, Search::Word, text),
        _ => return None,
    };
    let sources = names.iter().map(|name| Source::new(name, Order::Table, false)).collect::<Option<_>>()?;
    Some((sources, search, text))
}

/// Tell if each table has all its rows.
pub fn state(db: &mut Connection, sources: &[Source]) -> Result<State> {
    for source in sources {
        if common::is_unfinished(db, source.name)? {
            return Ok(State::Missing);
        }
        let mut sql = format!("SELECT EXISTS(SELECT 1 FROM main.[{}])", source.name);
        if let Some(start) = source.supplied {
            sql += &format!(
                " AND EXISTS(SELECT 1 FROM main.im WHERE code='{}' AND title='version' AND desc GLOB '{start}*' AND desc NOT GLOB '*-lime')",
                source.name
            );
        }
        // SQLite finds a missing table in a new statement, and in the first step of a kept one.
        let found = query(db, &sql, &[]).and_then(|mut stmt| Ok(stmt.next()? && stmt.int(0) != 0));
        if !matches!(found, Err(1)) && found? {
            continue;
        }
        return Ok(State::Missing);
    }
    Ok(State::Complete)
}

/// One value of a table in `im`, such as `imkeys` or `imkeynames`
pub fn info(db: &mut Connection, source: &Source, title: &str) -> Result<Option<Vec<u16>>> {
    let name: Vec<_> = source.name.encode_utf16().collect();
    let title: Vec<_> = title.encode_utf16().collect();
    let mut stmt = query(db, "SELECT coalesce(desc,'') FROM main.im WHERE code=?1 AND title=?2 ORDER BY _id LIMIT 1", &[&name, &title])?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The tables of 倉頡. Their keys are the letters. A supplied table has no names of the keys in `im`.
const CANGJIE: [&str; 5] = ["cj", "cj4", "cj5", "scj", "ecj"];

/// The keys with a name, in lowercase, or `None` if the names are not known.
fn named(db: &mut Connection, source: &Source) -> Result<Option<Vec<u16>>> {
    let (keys, names) = match (info(db, source, "imkeys"), info(db, source, "imkeynames")) {
        // An old file can have no table `im`.
        (Err(1), _) | (_, Err(1)) => (None, None),
        (keys, names) => (keys?.filter(|keys| !keys.is_empty()), names?),
    };
    let Some(keys) = keys else {
        return Ok(CANGJIE.contains(&source.method).then(|| (b'a'..=b'z').map(u16::from).collect()));
    };
    let names = names.unwrap_or_default();
    let names: Vec<_> = names.split(|unit| *unit == b'|' as u16).collect();
    // With another number of names, the name of a key is not certain.
    Ok((names.len() == keys.len()).then(|| keys.iter().zip(names).filter(|pair| !pair.1.is_empty()).map(|pair| lower(*pair.0)).collect()))
}

fn lower(unit: u16) -> u16 {
    if (b'A' as u16..=b'Z' as u16).contains(&unit) { unit + 32 } else { unit }
}

/// Visit the codes of a word. A program shows them with the names of the keys, and a digit without a name shows itself. A code
/// with another key without a name is left out, except if the word has no better code. This rule is for every table.
fn shown(db: &mut Connection, source: &Source, word: &[u16], visit: &mut dyn FnMut(Row) -> bool) -> Result<bool> {
    let mut rows = Vec::new();
    every(db, source, Search::Word, word, &mut |row| {
        rows.push((row.id, [row.place, row.score, row.base], row.code.to_vec()));
        true
    })?;
    if rows.len() > 1
        && let Some(named) = named(db, source)?
    {
        let good = |code: &[u16]| code.iter().all(|&key| named.contains(&lower(key)) || (b'0' as u16..=b'9' as u16).contains(&key));
        if rows.iter().any(|row| good(&row.2)) {
            rows.retain(|row| good(&row.2));
        }
    }
    Ok(rows.iter().all(|(id, [place, score, base], code)| {
        visit(Row { table: 0, text: 0, id: *id, place: *place, score: *score, base: *base, code, word })
    }))
}

/// The number of keys of the longest code of one character, with and without its tones. It reads the complete table.
/// DIME has fixed lengths. The LIME programs use the function.
#[allow(dead_code)]
pub fn longest(db: &mut Connection, source: &Source) -> Result<[usize; 2]> {
    let read = |db: &mut Connection, toneless: &str| {
        let sql = format!("SELECT coalesce(max(length(code)),0),coalesce({toneless},0) FROM main.[{}] WHERE length(word)=1{}", source.name, common::live(db, "main", source.name)?);
        let mut stmt = query(db, &sql, &[])?;
        stmt.next()?;
        Ok([0, 1].map(|column| stmt.int(column).max(0) as usize))
    };
    if source.placed {
        return read(db, "0");
    }
    match read(db, "max(length(code3r))") {
        // A code without its tones is never longer than the full code.
        Err(1) if lacking(db, source)?.contains(&"code3r") => read(db, "max(length(code))"),
        result => result,
    }
}

/// The columns that an old file can lack. The reader uses their default values. `NGRAM` means that the file has no learning.
fn lacking(db: &Connection, source: &Source) -> Result<Vec<&'static str>> {
    let mut names = if source.placed { vec!["position"] } else { vec!["code3r", "score", "basescore", "userversion"] };
    let found = common::columns(db, "main", source.name, &names)?;
    names.retain(|name| !found.contains(name));
    let wanted = ["context", "word", "userscore"];
    if !source.placed && common::columns(db, "main", NGRAM, &wanted)?.len() < wanted.len() {
        names.push(NGRAM);
    }
    Ok(names)
}

/// Visit the rows of the first table for each text, then the rows of the second one. Codes are in lowercase. `visit`
/// returns false to stop. If the result is `Missing`, `visit` did not run. An error is the number of SQLite: 5 is a busy
/// database.
///
/// The function looks at the state of the tables one time, so one call with many texts is faster than many calls.
pub fn rows(db: &mut Connection, sources: &[Source], search: Search, texts: &[&[u16]], mut visit: impl FnMut(&Row) -> bool) -> Result<State> {
    if state(db, sources)? == State::Missing {
        return Ok(State::Missing);
    }
    for (table, source) in sources.iter().enumerate() {
        if matches!(search, Search::Toneless | Search::BeginningToneless) && source.placed {
            continue;
        }
        for (text, wanted) in texts.iter().enumerate() {
            if !one(db, source, search, wanted, &mut |mut row| {
                (row.table, row.text) = (table, text);
                visit(&row)
            })? {
                return Ok(State::Complete);
            }
        }
    }
    Ok(State::Complete)
}

/// Visit the rows of one table for one text. Return false after a stop. The caller knows the state of the table.
pub fn one(db: &mut Connection, source: &Source, search: Search, text: &[u16], visit: &mut dyn FnMut(Row) -> bool) -> Result<bool> {
    if search == Search::Word { shown(db, source, text, visit) } else { every(db, source, search, text, visit) }
}

fn every(db: &mut Connection, source: &Source, search: Search, text: &[u16], visit: &mut dyn FnMut(Row) -> bool) -> Result<bool> {
    let wild = |ch: &u16| *ch == b'*' as u16 || *ch == b'?' as u16;
    let prefix = &text[..text.iter().position(wild).unwrap_or(text.len())];
    let end = [prefix, &[0xdbff, 0xdfff]].concat();
    let glob: Vec<_> = String::from_utf16_lossy(text).replace('[', "[[]").encode_utf16().collect();
    let after = [text, &[0xdbff, 0xdfff]].concat();
    let values: &[&[u16]] = match search {
        Search::Exact | Search::Toneless | Search::Word => &[text],
        Search::Beginning | Search::BeginningToneless => &[text, &after],
        _ if prefix.is_empty() => &[&glob],
        _ => &[prefix, &end, &glob],
    };
    // SQLite gives the error 1 before the first row if a column is missing. Only then the statement has its default value, so a
    // complete table needs no other question.
    let mut without = Vec::new();
    loop {
        match visit_all(db, &statement(source, search, prefix.is_empty(), &without), values, visit) {
            Err(1) if without.is_empty() => {
                without = lacking(db, source)?;
                if without.is_empty() {
                    return Err(1);
                }
            }
            result => return result,
        }
    }
}

/// Visit the codes that start with `prefix` and are longer, for single characters only. The order is the one of the codes. The caller knows
/// the state of the table.
#[cfg(all(feature = "backup", feature = "continuous"))]
pub fn begun(db: &mut Connection, source: &Source, prefix: &[u16], visit: &mut dyn FnMut(Vec<u16>, Vec<u16>)) -> Result<()> {
    let end = [prefix, &[0xdbff, 0xdfff]].concat();
    let sql = format!("SELECT code,word FROM main.[{}] WHERE code>?1 AND code<?2 AND length(word)=1{}", source.name, common::live(db, "main", source.name)?);
    let mut stmt = query(db, &sql, &[prefix, &end])?;
    while stmt.next()? {
        visit(stmt.text(0)?, stmt.text(1)?);
    }
    Ok(())
}

fn visit_all(db: &mut Connection, sql: &str, values: &[&[u16]], visit: &mut dyn FnMut(Row) -> bool) -> Result<bool> {
    let mut stmt = query(db, sql, values)?;
    while stmt.next()? {
        let word = stmt.text(5)?;
        // A row without a word gives nothing to select.
        if word.is_empty() {
            continue;
        }
        let code = stmt.text(4)?;
        let row = Row { table: 0, text: 0, id: stmt.int(0), place: stmt.int(1), score: stmt.int(2), base: stmt.int(3), code: &code, word: &word };
        if !visit(row) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn query<'a>(db: &'a mut Connection, sql: &str, values: &[&[u16]]) -> Result<Statement<'a>> {
    db.query(&CString::new(sql).map_err(|_| 1)?, values)
}

/// `without` has the columns that the table lacks.
fn statement(source: &Source, search: Search, scan: bool, without: &[&str]) -> String {
    let condition = match search {
        Search::Exact => "code=?1",
        Search::Toneless => "code3r=?1",
        Search::Word => "word=?1 AND code<>''",
        Search::Beginning => "code>?1 AND code<?2",
        Search::BeginningToneless => "code3r>?1 AND code3r<?2",
        // The unary plus prevents a search on the code index. A pattern without a prefix reads the complete table.
        _ if scan => "+code GLOB ?1",
        _ => "code>=?1 AND code<?2 AND code GLOB ?3",
    };
    // A file of LIME 6 without `ngram` has the selections in the column `score`.
    let values = if source.placed {
        "position,0 AS uses,0".to_string()
    } else if without.contains(&NGRAM) {
        "0,coalesce(score,0) AS uses,basescore".to_string()
    } else {
        format!(
            "0,coalesce((SELECT n.userscore FROM main.ngram AS n WHERE n.context='{}{}/'||t.code AND n.word=t.word),0) AS uses,basescore",
            uses::ORDER,
            source.method
        )
    };
    // A removed row has a negative `userversion`. A table with places has no such column, and an old table can lack it.
    let condition = if source.placed || without.contains(&"userversion") {
        condition.to_string()
    } else {
        format!("{condition} AND coalesce(userversion,0)>=0")
    };
    // An exact search uses the place, because a merge can change `_id`.
    let order = match (source.placed, search) {
        (true, Search::Exact) => "position",
        (true, Search::Codes) => "code,position",
        (true, _) => "_id",
        (false, _) => source.order.columns(),
    };
    // The first term reads the complete list before the first row, so only a table that can have added rows gets it.
    let added = if search == Search::Codes && source.method == ADDED { source.order.added_last() } else { "" };
    let code = if search == Search::Codes && !source.placed { "code," } else { "" };
    if without.is_empty() {
        return format!("SELECT _id,{values},coalesce(code,''),coalesce(word,'') FROM main.[{}] AS t WHERE {condition} ORDER BY {added}{code}{order}", source.name);
    }
    // A number is 0, and the text is NULL, so a search without tones finds nothing.
    let defaults = without.iter().filter(|name| **name != NGRAM);
    let defaults: String = defaults.map(|name| format!(",{} AS {name}", if *name == "code3r" { "NULL" } else { "0" })).collect();
    format!(
        "SELECT _id,{values},coalesce(code,''),coalesce(word,'') FROM (SELECT *{} FROM main.[{}]) AS t WHERE {condition} ORDER BY {added}{code}{order}{}",
        defaults,
        source.name,
        if source.placed { ",_id" } else { "" }
    )
}

#[cfg(test)]
mod tests;
