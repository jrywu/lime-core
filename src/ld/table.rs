//! An input table of `lime.db` as the host of a session. lime-core reads the rows itself, so LIME gives only the name.
use super::{Host, HostRow};
use crate::codes::{self, Column, Row, Word};
use crate::entry::Result;
use crate::keys::Keyboard;
use crate::reader::{self, Order, Search, Source, State};
use crate::sqlite::Connection;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::ffi::CString;

/// The longest code of one character that a session accepts
const LONGEST: usize = 64;
/// A shorter code has at most this number of keys, as in LIME 6.
const SHORTER: usize = 5;

pub struct Tables {
    /// The connection has no open transaction between two calls, so it never stops a write.
    db: Connection,
    source: Source,
    /// The same table for the rows of exactly these codes. LIME 6 puts the characters before the phrases there, and only there.
    exact: Source,
    phonetic: bool,
    sort: bool,
    /// The list has the rows of longer and shorter codes.
    near: bool,
    /// The state of the table: the version of the schema, the last `_id`, and the number of rows
    state: CString,
    found: [i32; 3],
    longest: usize,
    /// The condition that leaves out removed rows, see `common::live`
    live: &'static str,
    /// `data_version` and the number of the host in the last check
    seen: [i32; 2],
    /// The number of the changes that this value found
    changes: i32,
}

impl Tables {
    /// The result is `None` for an unknown name. A known table can be empty, and it can be missing in an older file.
    pub fn open(database: &str, name: &str, sort: bool, near: bool) -> Result<Option<Self>> {
        let Some(source) = Source::new(name, if sort { Order::Selected } else { Order::Entered }, false) else { return Ok(None) };
        let Some(exact) = Source::new(name, if sort { Order::Lime } else { Order::Entered }, false) else { return Ok(None) };
        let db = Connection::open(database, true)?;
        db.execute(c"PRAGMA busy_timeout=100", &[])?;
        // The name is in the list, so it is safe here.
        let state = format!("SELECT max(_id),count(*) FROM main.[{name}]");
        let state = CString::new(state).map_err(|_| 1)?;
        let live = crate::common::live(&db, "main", name)?;
        let mut table = Self { live, db, source, exact, phonetic: name == "phonetic", sort, near, state, found: [-1; 3], longest: 1, seen: [0; 2], changes: 0 };
        table.seen[0] = table.version()?;
        table.look(true)?;
        Ok(Some(table))
    }

    pub fn is_phonetic(&self) -> bool {
        self.phonetic
    }

    pub fn longest(&self) -> usize {
        self.longest
    }

    fn version(&mut self) -> Result<i32> {
        self.db.number(c"PRAGMA data_version")
    }

    /// Read the longest code again if the table has other rows. This reads the complete table, so a pick of the user must
    /// not cause it.
    fn look(&mut self, always: bool) -> Result<()> {
        let schema = self.db.number(c"PRAGMA schema_version")?;
        let found = self.db.query(&self.state, &[]).and_then(|mut stmt| {
            stmt.next()?;
            Ok([schema, stmt.int(0), stmt.int(1)])
        });
        // The error 1 shows that the table does not exist.
        let found = if found == Err(1) { [-1; 3] } else { found? };
        if always || found != self.found {
            let longest = if found[2] > 0 { reader::longest(&mut self.db, &self.source)?[usize::from(self.phonetic)] } else { 0 };
            (self.found, self.longest) = (found, longest.clamp(1, LONGEST));
        }
        Ok(())
    }

    /// Visit the rows of these codes in one state of the file. A word of spaces only stays out, as in the lists of LIME 6.
    fn visit(&mut self, search: Search, codes: &[&[u16]], mut visit: impl FnMut(&reader::Row) -> bool) -> Result<()> {
        self.db.execute(c"BEGIN", &[])?;
        // A table without rows, or one that an upgrade still fills, has no result.
        let source = if search == Search::Exact { self.exact } else { self.source };
        let result = reader::rows(&mut self.db, &[source], search, codes, |row| row.word.iter().all(|&unit| unit == u16::from(b' ')) || visit(row));
        let _ = self.db.execute(c"ROLLBACK", &[]);
        result.map(|_| ())
    }

    /// The rows with a longer code that starts with these keys, in the order of the table. Each word is there one time.
    pub fn longer(&mut self, keys: &[u16], limit: usize) -> Result<Vec<HostRow>> {
        let (mut rows, mut words) = (Vec::new(), HashSet::new());
        if limit > 0 && !keys.is_empty() {
            self.visit(Search::Beginning, &[keys], |one| {
                if words.insert(one.word.to_vec()) {
                    rows.push(row(one));
                }
                rows.len() < limit
            })?;
        }
        Ok(rows)
    }

    /// The characters whose code starts with these keys and is longer. No limit is here, because the model decides later which ones the
    /// user sees.
    fn begun(&mut self, keys: &[u16]) -> Result<Vec<HostRow>> {
        let mut rows = Vec::new();
        self.db.execute(c"BEGIN", &[])?;
        let result = reader::state(&mut self.db, &[self.source]).and_then(|state| {
            if state == State::Missing {
                return Ok(());
            }
            reader::begun(&mut self.db, &self.source, keys, &mut |code, word| {
                if word != [u16::from(b' ')] {
                    rows.push(HostRow { asked: 0, row: Row { code, word }, used: false });
                }
            })
        });
        let _ = self.db.execute(c"ROLLBACK", &[]);
        result.map(|()| rows)
    }

    /// The rows whose shorter code is a start of these keys. The words that the user selects often come first, and then the
    /// longer codes, as in LIME 6.
    fn shorter(&mut self, keys: &[u16]) -> Result<Vec<HostRow>> {
        let codes: Vec<&[u16]> = (1..keys.len().min(SHORTER + 1)).map(|size| &keys[..size]).collect();
        self.merged(Search::Exact, &codes, |one| one.code.len())
    }

    /// The rows of all these codes as one list in the order of the table. `then` decides between two rows with the same scores.
    fn merged(&mut self, search: Search, codes: &[&[u16]], then: impl Fn(&reader::Row) -> usize) -> Result<Vec<HostRow>> {
        let (mut rows, sort) = (Vec::new(), self.sort);
        self.visit(search, codes, |one| {
            let scores = if sort { (one.score, one.base) } else { (0, 0) };
            rows.push((Reverse((scores, then(one))), one.id, row(one)));
            true
        })?;
        rows.sort_by_key(|(place, id, _)| (*place, *id));
        Ok(rows.into_iter().map(|(_, _, row)| row).collect())
    }
}

fn row(row: &reader::Row) -> HostRow {
    HostRow { asked: row.text, row: Row { code: row.code.to_vec(), word: row.word.to_vec() }, used: row.score > 0 }
}

impl Tables {
    /// Does a code start with these keys, or is it these keys?
    fn starts(&mut self, code: &[u16], toned: bool) -> Result<bool> {
        let searches = if toned { [Search::Exact, Search::Beginning] } else { [Search::Toneless, Search::BeginningToneless] };
        let mut found = false;
        for search in searches {
            self.visit(search, &[code], |_| {
                found = true;
                false
            })?;
            if found {
                break;
            }
        }
        Ok(found)
    }
}

/// The keys of 許氏 or 倚天26 in LIME 6: the standard key for a first key, the one for a later key, the pairs of keys with a
/// second meaning, the keys after which the next key is read as a first one, and the single keys that are read so.
struct DualKeys {
    typed: &'static str,
    first: &'static str,
    later: &'static str,
    one: &'static str,
    other: &'static str,
    ends: &'static str,
    alone: &'static str,
}

const HSU: DualKeys = DualKeys {
    typed: "azwsxedcrfvtgbyhnujmikolpq,.",
    first: "hylnju2vbzfwe18csm5a9d.xq`<>",
    later: "hyl7ju6vb3fwe18csm4a9d.xq`<>",
    one: "vbf45x/uhecsad763",
    other: "g8t5r/-,okip0;n2z",
    ends: "sdfj ",
    alone: "aesdfj",
};

const ETEN26: DualKeys = DualKeys {
    typed: "qazwsxedcrfvtgbyhnujmikolp,.",
    first: "y8lhnju2vkzewr1tcsmba9dixq<>",
    later: "y8lhnju7vk6ewr1tcsm3a94ixq<>",
    one: "yhvewrscpaxqs3467",
    other: "o,gf;5p-s0/.pbdz2",
    ends: "dfjk ",
    alone: "qwdfjk",
};

/// The most codes that the second meanings give at one time
const MOST_DUAL: usize = 256;

impl DualKeys {
    /// `preProcessingRemappingCode` of LIME 6
    fn remap(&self, keys: &[u16]) -> Word {
        let has = |text: &str, key: u16| text.bytes().any(|one| u16::from(one) == key);
        let mapped = |map: &str, key: u16| self.typed.bytes().position(|one| u16::from(one) == key).map_or(key, |place| u16::from(map.as_bytes()[place]));
        keys.iter()
            .enumerate()
            .map(|(place, &key)| {
                let first = match keys.len() {
                    1 => has(self.alone, key),
                    _ => place == 0 || place > 1 && has(self.ends, keys[place - 1]),
                };
                mapped(if first { self.first } else { self.later }, key)
            })
            .collect()
    }

    /// The second meaning of a key of the standard keyboard. LIME 6 reads the pairs in their order, and a key that is a second
    /// meaning has none, unless a later pair gives it one.
    fn second(&self, key: u16) -> Option<u16> {
        let mut found = key;
        for (one, other) in self.one.bytes().zip(self.other.bytes()) {
            if u16::from(one) == key {
                found = u16::from(other);
            }
            if u16::from(other) == key {
                found = key;
            }
        }
        (found != key).then_some(found)
    }
}

impl Tables {
    /// Does the table have a row with this code in the column `code` (`toned`) or `code3r`, or with `longer` also a code that
    /// starts with it? A row without a word counts, as in the check of LIME 6, so `visit` cannot tell this.
    fn has_row(&mut self, toned: bool, code: &[u16], longer: bool) -> Result<bool> {
        let column = if toned { "code" } else { "code3r" };
        let condition = if longer { format!("{column}>=?1 AND {column}<?2") } else { format!("{column}=?1") };
        let live = self.live;
        let sql = CString::new(format!("SELECT 1 FROM main.[{}] WHERE {condition}{live} LIMIT 1", self.source.name)).map_err(|_| 1)?;
        let after = [code, &[0xdbff, 0xdfff]].concat();
        let values: &[&[u16]] = if longer { &[code, &after] } else { &[code] };
        self.db.query(&sql, values).and_then(|mut stmt| stmt.next())
    }

    /// The rows of `getMappingByCode` of LIME 6 for 許氏 and 倚天26: the rows of the typed code, of longer codes and of the
    /// starts, for each meaning of the keys that the table has, as one list in the order of LIME 6.
    fn dual_rows(&mut self, keyboard: Keyboard, keys: &[u16]) -> Result<Vec<HostRow>> {
        let map = if keyboard == Keyboard::Hsu { &HSU } else { &ETEN26 };
        let main = map.remap(keys);
        // A tone after the first key
        let toned = |code: &[u16]| code.iter().skip(1).any(|&key| codes::tone(key));
        let trim = |mut code: Word| {
            while code.last() == Some(&codes::SPACE) {
                code.pop();
            }
            code
        };
        let mut meant = vec![Word::new()];
        for &key in &main {
            let mut next = Vec::new();
            for front in &meant {
                for meaning in [Some(key), map.second(key)].into_iter().flatten() {
                    let one = [&front[..], &[meaning]].concat();
                    let code = codes::bare(&one);
                    if next.len() < MOST_DUAL && (code.is_empty() || self.has_row(false, &code, true)?) {
                        next.push(one);
                    }
                }
            }
            meant = next;
        }
        // The column `code` (true) or `code3r`, and the code
        let mut others: Vec<(bool, Word)> = Vec::new();
        for code in &meant {
            let bare = codes::bare(code);
            let middle = code.len() > 2 && code[1..code.len() - 1].iter().any(|&key| codes::tone(key));
            for one in [Some(code.clone()), Some(bare).filter(|bare| middle && !bare.is_empty())].into_iter().flatten() {
                let column = toned(&one);
                let cut = column && (one.len() > 4 || one.len() > 2 && one[1..one.len() - 1].iter().any(|&key| codes::tone(key)));
                let plain = if cut { codes::bare(&one) } else { one.clone() };
                let asked = trim(one.clone());
                if one == main || asked.is_empty() || others.contains(&(column, asked.clone())) {
                    continue;
                }
                let mut found = main.len() < 2;
                if !found {
                    found = self.has_row(column, &asked, false)?;
                    if !found && plain != one {
                        found = self.has_row(false, &trim(plain), false)?;
                    }
                }
                if found {
                    others.push((column, asked));
                }
            }
        }
        let column = toned(&main);
        let cut = column && (main.len() > 4 || main.len() > 2 && main[1..main.len() - 1].iter().any(|&key| codes::tone(key)));
        let code = trim(if cut { codes::bare(&main) } else { main });
        let length = code.len();
        if length == 0 {
            return Ok(Vec::new());
        }
        others.insert(0, (column, code));
        let (mut rows, mut ids, sort) = (Vec::new(), HashSet::new(), self.sort);
        for (toned_column, asked) in &others {
            let starts: Vec<&[u16]> = (1..asked.len().min(SHORTER + 1)).map(|size| &asked[..size]).collect();
            let exact = [&asked[..]];
            let (whole, begun) = match toned_column {
                true => (Search::Exact, Search::Beginning),
                false => (Search::Toneless, Search::BeginningToneless),
            };
            for (search, list, typed) in [(whole, &exact[..], true), (begun, &exact[..], false), (whole, &starts[..], false)] {
                if list.is_empty() {
                    continue;
                }
                self.visit(search, list, |one| {
                    // A row of the typed code can come again from a longer code.
                    if typed || ids.insert(one.id) {
                        let size = if column { one.code.len() } else { codes::bare(one.code).len() };
                        let usual = typed && sort && codes::one_character(one.word) && (one.score > 0 || one.base > 0);
                        let scores = if sort { (one.score, one.base) } else { (0, 0) };
                        let short = if size <= length.min(SHORTER) { size } else { 0 };
                        rows.push(((!typed, size < length, Reverse((usual, scores, short))), one.id, row(one)));
                    }
                    true
                })?;
            }
        }
        rows.sort_by_key(|(place, id, _)| (*place, *id));
        Ok(rows.into_iter().map(|(_, _, row)| row).collect())
    }
}

/// The column and the start of a longer code in 注音, as LIME 6 has it: keys with a tone after the first key are compared with
/// `code`, without Space, and other keys with `code3r`.
fn phonetic_start(keys: &[u16]) -> (Word, bool) {
    let toned = keys.iter().skip(1).any(|&key| codes::tone(key));
    let code = keys.iter().copied().filter(|&key| !toned || key != codes::SPACE).collect();
    (code, toned)
}

impl Host for Tables {
    fn longer_without_tones(&mut self, _: &Word, codes: &[Word]) -> Result<Vec<HostRow>> {
        if !self.near {
            return Ok(Vec::new());
        }
        if let [code] = codes {
            return self.longer(code, usize::MAX);
        }
        let codes: Vec<&[u16]> = codes.iter().map(|code| &code[..]).collect();
        let mut words = HashSet::new();
        let mut rows = self.merged(Search::Beginning, &codes, |_| 0)?;
        rows.retain(|one| words.insert(one.row.word.clone()));
        Ok(rows)
    }

    fn rows_of_codes(&mut self, codes: &[Word]) -> Result<Vec<HostRow>> {
        if codes.len() == 1 {
            return self.read(Column::Code, codes);
        }
        // The rows of several codes are one list, as in LIME 6.
        let codes: Vec<&[u16]> = codes.iter().map(|code| &code[..]).collect();
        let (mut rows, sort) = (Vec::new(), self.sort);
        self.visit(Search::Exact, &codes, |one| {
            let usual = sort && codes::one_character(one.word) && (one.score > 0 || one.base > 0);
            let scores = if sort { (one.score, one.base) } else { (0, 0) };
            rows.push((Reverse((usual, one.code.len(), scores)), one.id, row(one)));
            true
        })?;
        rows.sort_by_key(|(place, id, _)| (*place, *id));
        Ok(rows.into_iter().map(|(_, _, row)| row).collect())
    }

    fn ranks(&mut self, codes: &[&[u16]]) -> Result<Option<Vec<(i32, i32)>>> {
        let (mut ranks, sort) = (vec![(0, 0); codes.len()], self.sort);
        self.visit(Search::Exact, codes, |one| {
            // Without sort, a pick moves no row, so only the supplied order counts.
            let scores = (if sort { one.score } else { 0 }, one.base);
            ranks[one.text] = ranks[one.text].max(scores);
            true
        })?;
        Ok(Some(ranks))
    }

    fn lime_shorter(&mut self, codes: &[Word], toned: bool) -> Result<Option<Vec<Word>>> {
        // Without sort and without `near_codes`, LIME 6 has no such list, so the order stays.
        if !self.sort && !self.near {
            return Ok(None);
        }
        let codes: Vec<&[u16]> = codes.iter().map(|code| &code[..]).collect();
        let search = if toned { Search::Exact } else { Search::Toneless };
        // LIME 6 has the score, the basescore (both only with sort), the length of the code, and `_id`.
        let rows = self.merged(search, &codes, |one| codes[one.text].len())?;
        Ok(Some(rows.into_iter().map(|one| one.row.word).collect()))
    }

    fn lime_front(&self) -> bool {
        true
    }

    fn lime_dual(&mut self, keyboard: Keyboard, keys: &[u16]) -> Result<Option<Vec<HostRow>>> {
        if !self.near {
            return Ok(None);
        }
        self.dual_rows(keyboard, keys).map(Some)
    }

    fn has_code(&mut self, code: &[u16]) -> Result<bool> {
        self.starts(code, true)
    }

    fn has_near(&self) -> bool {
        self.near
    }

    fn lime_order(&mut self, code: &[u16]) -> Result<Vec<HostRow>> {
        if !self.sort {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        self.db.execute(c"BEGIN", &[])?;
        let result = reader::rows(&mut self.db, &[self.exact], Search::Toneless, &[code], |one| {
            rows.push(row(one));
            true
        });
        let _ = self.db.execute(c"ROLLBACK", &[]);
        result.map(|_| rows)
    }

    fn phrases(&mut self, keys: &[u16], starts: &[Word], count: usize) -> Result<Vec<HostRow>> {
        let (mut rows, sort) = (Vec::new(), self.sort);
        let mut take = |one: &reader::Row| {
            let length = char::decode_utf16(one.word.iter().copied()).count();
            if length > 1 {
                let code = codes::bare(one.code);
                let place = (length > count, Reverse(code.len().min(keys.len())), code != keys);
                let scores = if sort { (one.score, one.base) } else { (0, 0) };
                rows.push((place, Reverse(scores), one.id, row(one)));
            }
            true
        };
        let mut whole = vec![keys];
        whole.extend(starts.iter().map(|code| &code[..]));
        self.visit(Search::Toneless, &whole, &mut take)?;
        self.visit(Search::BeginningToneless, &[keys], &mut take)?;
        rows.sort_by_key(|(place, scores, id, _)| (*place, *scores, *id));
        Ok(rows.into_iter().map(|(.., row)| row).collect())
    }

    fn removes_tones(&self) -> bool {
        false
    }

    fn phonetic_near(&mut self, _: &Word, meanings: &[Word], most: usize) -> Result<(Vec<HostRow>, bool)> {
        if !self.near {
            return Ok((Vec::new(), true));
        }
        let mut typed = vec![Word::new()];
        for meaning in meanings {
            let mut next = Vec::new();
            for front in &typed {
                for &key in meaning {
                    let one = [&front[..], &[key]].concat();
                    let (code, toned) = phonetic_start(&one);
                    // Keys with one meaning need no look at the table.
                    if meaning.len() == 1 || self.starts(&code, toned)? {
                        next.push(one);
                    }
                }
            }
            typed = next;
        }
        let (mut rows, mut words, sort) = (Vec::new(), HashSet::new(), self.sort);
        // One code has its rows in the order of the list, so the read can stop.
        let one = typed.len() == 1;
        for keys in &typed {
            let (code, toned) = phonetic_start(keys);
            let search = if toned { Search::Beginning } else { Search::BeginningToneless };
            self.visit(search, &[&code], |found| {
                if !one || words.insert(found.word.to_vec()) {
                    let scores = if sort { (found.score, found.base) } else { (0, 0) };
                    rows.push((Reverse(scores), found.id, row(found)));
                }
                !one || rows.len() < most
            })?;
        }
        let complete = !one || rows.len() < most;
        if !one {
            rows.sort_by_key(|(place, id, _)| (*place, *id));
            rows.retain(|(_, _, one)| words.insert(one.row.word.clone()));
        }
        Ok((rows.into_iter().map(|(_, _, row)| row).collect(), complete))
    }

    fn near(&mut self, keys: &Word, most: usize) -> Result<(Vec<HostRow>, bool)> {
        if !self.near {
            return Ok((Vec::new(), true));
        }
        let mut rows = self.longer(keys, most)?;
        let complete = rows.len() < most;
        if complete {
            rows.extend(self.shorter(keys)?);
        }
        Ok((rows, complete))
    }

    fn read(&mut self, column: Column, codes: &[Word]) -> Result<Vec<HostRow>> {
        if column == Column::Near {
            return codes.first().map_or_else(|| Ok(Vec::new()), |keys| Ok(self.near(keys, usize::MAX)?.0));
        }
        if column == Column::Begun {
            return codes.first().map_or_else(|| Ok(Vec::new()), |keys| self.begun(keys));
        }
        let codes: Vec<&[u16]> = codes.iter().map(|code| &code[..]).collect();
        if column == Column::Readings {
            return self.merged(Search::Toneless, &codes, |_| 0);
        }
        let mut rows = Vec::new();
        self.visit(if column == Column::Code { Search::Exact } else { Search::Toneless }, &codes, |one| {
            rows.push(row(one));
            true
        })?;
        Ok(rows)
    }

    fn refresh(&mut self, told: i32, _: usize) -> Result<(i32, usize)> {
        let seen = [self.version()?, told];
        if seen != self.seen {
            self.look(told != self.seen[1])?;
            self.seen = seen;
            self.changes = self.changes.wrapping_add(1);
        }
        Ok((self.changes, self.longest))
    }
}
