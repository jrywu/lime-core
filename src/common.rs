//! The common database of DIME and LIME: the LIME tables of version 105 and the DIME model.
//!
//! `user_version` 105 or 106 gives the version of the LIME tables. `ngram_schema` in `metadata` gives the
//! version of the model tables. The number alone does not show that a database has a model.
use crate::{maintenance, model, renew};
use crate::sqlite::{Connection, Result};
use std::ffi::{CStr, CString};
use std::{path::Path, time::{Duration, Instant}};

/// The newest number in `user_version` of a common database and of a LIME database. Only the upgrade writes it.
pub const VERSION: i32 = 106;
/// The number of the LIME tables before the upgrade to `VERSION`. A file with this number still works.
pub const TABLES_VERSION: i32 = 105;
/// The version of `ngram` and `metadata`. It is also the last `user_version` of a database with a
/// model only.
pub const NGRAM_SCHEMA: i32 = 3;

/// The columns of the model table
pub(crate) const NGRAM: [&str; 5] = ["context", "word", "basescore", "userscore", "customorder"];

/// The tables of the input methods in a LIME database.
pub const TABLES: [&str; 24] = [
    "array", "array10", "cj", "cj4", "cj5", "custom", "dayi", "ecj", "ez", "hs", "phonetic", "pinyin", "scj",
    "tricode", "wb", "imtable2", "imtable3", "imtable4", "imtable5", "imtable6", "imtable7", "imtable8",
    "imtable9", "imtable10",
];

/// The 40-key 行列 has the columns of the tables above, but only the desktop programs fill it.
pub const ARRAY40: &str = "array40";
/// The other input tables of the desktop programs. They have `code`, `position`, and `word`. `desktop.sql` explains them.
pub const PLACED: [&str; 7] =
    ["array_ext_b", "array_ext_cd", "array_ext_ej", "array_shortcode", "array_special", "array_phrase", "phonetic_symbol"];

/// The start of the version in `im` if a program supplied the rows of this table
pub fn supplier(table: &str) -> Option<&'static str> {
    Some(match table {
        "phonetic_symbol" => "lime-core-phonetic-symbol-",
        "phonetic" => "lime-core-phonetic-",
        "cj" => "lime-core-cj-",
        "cj5" => "lime-core-cj5-",
        "dayi" => WINDOWS_DAYI,
        "array" | ARRAY40 => "lime-core-array-",
        _ if PLACED.contains(&table) => "lime-core-array-",
        _ => return None,
    })
}

/// The start of the version in the `im` rows of the Windows Dayi table
pub const WINDOWS_DAYI: &str = "dime-dayi-";

/// DIME fills these tables. It keeps the table of a LIME user under the second name and does not use it.
pub const KEPT: [(&str, &str); 7] =
    [("cj", "lime_cj"), ("cj5", "lime_cj5"), ("dayi", "lime_dayi"), KEPT_INPUT[0], KEPT_INPUT[1], KEPT_INPUT[2], KEPT_INPUT[3]];
/// The same for the tables without data of the user in DIME: a selection in a list does not change their order.
pub const KEPT_INPUT: [(&str, &str); 4] = [
    ("array", "lime_array"),
    ("phonetic", "lime_phonetic"),
    ("array_shortcode", "lime_array_shortcode"),
    ("array_special", "lime_array_special"),
];

/// Tables for 行列 that a merge takes from a package if no program supplied the rows. The target must have no rows.
#[cfg(feature = "backup")]
pub const EXTRA: [&str; 2] = ["array_shortcode", "array_special"];

/// The decisions of the user about pairs and about input methods. They are in each file, also in one of LIME 6.
const DECISIONS: [&str; 2] = [crate::pairs::TABLE, "table_decision"];

const SCHEMA: &str = include_str!("common/schema.sql");

/// The columns that two databases have in common are the columns of these lists.
const ROWS: &str = "code,code3r,word,related,score,basescore";
const INFO: &str = "code,title,desc,keyboard,disable,selkey,endkey,spacestyle";
const PAIRS: &str = "pword,cword,score,basescore";
const KEYBOARDS: &str = "_id,code,name,desc,type,image,imkb,imshiftkb,engkb,engshiftkb,symbolkb,symbolshiftkb,
    defaultkb,defaultshiftkb,extendedkb,extendedshiftkb,disable";

/// This value in `metadata` has the names of the tables that an upgrade fills now, with a comma between two names.
/// Such a table can have only a part of its rows. The number in `user_version` stays old at this time. A table of the
/// user is never in this list.
const UNFINISHED: &str = "unfinished_tables";

/// The tests stop the process at each of these places.
fn step(_name: &str) {
    #[cfg(test)]
    tests::step(_name);
}

/// The error for learning that belongs to an earlier generation. SQLite does not use this value.
pub const OUTDATED: i32 = -1;
/// Accept each generation.
pub const ANY_GENERATION: i32 = -1;

/// A database without this key has generation 0.
pub(crate) fn generation(db: &mut Connection) -> Result<i32> {
    let read = |db: &mut Connection| {
        let mut stmt = db.query(c"SELECT value FROM metadata WHERE key='generation'", &[])?;
        Ok(if stmt.next()? { stmt.int(0).max(0) } else { 0 })
    };
    match read(db) {
        Err(1) => Ok(0), // The table does not exist.
        result => result,
    }
}

/// The caller makes sure that the live database never had this value.
pub(crate) fn set_generation(db: &mut Connection, value: i32) -> Result<()> {
    let value: Vec<_> = value.to_string().encode_utf16().collect();
    db.execute(
        c"CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY, value TEXT)",
        &[],
    )?;
    db.execute(
        c"INSERT INTO metadata(key,value) VALUES('generation',?)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        &[&value],
    )
}

pub(crate) fn current(db: &mut Connection, expected: i32) -> Result<()> {
    if expected != ANY_GENERATION && generation(db)? != expected {
        return Err(OUTDATED);
    }
    Ok(())
}

/// Attach a database file. A transaction cannot do this.
pub(crate) fn attach(db: &Connection, name: &str, path: &str) -> Result<()> {
    let path: Vec<_> = path.encode_utf16().collect();
    let sql = CString::new(format!("ATTACH DATABASE ? AS {name}")).map_err(|_| 1)?;
    db.execute(&sql, &[&path])
}

/// Attach a database file that SQLite must not write. A usual ATTACH opens it for writes if the process can write it.
/// Then each write transaction locks this file too, and makes one more journal file.
pub(crate) fn attach_read_only(db: &Connection, name: &str, path: &str) -> Result<()> {
    attach(db, name, &(uri(path) + "?mode=ro"))
}

/// The name of a file for SQLite, so that options can follow it.
pub(crate) fn uri(path: &str) -> String {
    let mut uri = String::from(if path.starts_with("//") { "file://" } else { "file:" });
    for c in path.chars() {
        match c {
            '%' => uri.push_str("%25"),
            '?' => uri.push_str("%3f"),
            '#' => uri.push_str("%23"),
            c => uri.push(c),
        }
    }
    uri
}

/// Let SQLite write zeros over each deleted row and page, so that the old text does not stay in the file. SQLite can
/// still leave a copy of a few rows in the unused part of a page, when it moves rows between pages. Only VACUUM removes
/// them, and it would lock the database for too long. `dbserver` uses it for the copy in a package.
pub(crate) fn erase_deleted(db: &mut Connection) -> Result<()> {
    db.query(c"PRAGMA secure_delete=ON", &[])?.finish()
}

/// The largest time of a decision. A larger number in a file is an error, and it counts as this time.
pub(crate) const LAST_TIME: i32 = 1 << 30;

#[cfg(test)]
thread_local! {
    /// A test can set the time of the next call. Each call is one second later.
    pub(crate) static PRETENDED_TIME: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
}

/// The seconds since 2020
pub(crate) fn clock() -> i32 {
    #[cfg(test)]
    if let Some(time) = PRETENDED_TIME.get() {
        PRETENDED_TIME.set(Some(time + 1));
        return time;
    }
    use std::time::{SystemTime, UNIX_EPOCH};
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    time.saturating_sub(1_577_836_800).clamp(1, LAST_TIME as u64) as i32
}

/// The same without an effect on the pretended time of a test
#[cfg(feature = "backup")]
pub(crate) fn seconds() -> i32 {
    #[cfg(test)]
    if let Some(time) = PRETENDED_TIME.get() {
        return time;
    }
    clock()
}

/// Run one statement that is not a constant.
pub(crate) fn run(db: &Connection, sql: &str) -> Result<()> {
    db.execute(&CString::new(sql).map_err(|_| 1)?, &[])
}

/// Run one statement and return the number of changed rows.
pub(crate) fn changed(db: &Connection, sql: &str) -> Result<i32> {
    run(db, sql)?;
    db.number(c"SELECT changes()")
}

/// Read one number with a statement that is not a constant.
pub(crate) fn count(db: &Connection, sql: &str) -> Result<i32> {
    db.number(&CString::new(sql).map_err(|_| 1)?)
}

pub(crate) fn number(db: &Connection, sql: &CStr) -> Result<i32> {
    match db.number(sql) {
        Err(1) => Ok(0), // The table or the row does not exist.
        result => result,
    }
}

/// The number of supplied rows in `related`. They are the first rows of the table. Released LIME has no
/// such value. A LIME version with new rows writes it into `lime_core`.
pub(crate) fn related_rows(db: &Connection, schema: &str) -> Result<Option<i32>> {
    for table in ["metadata", "lime_core"] {
        let sql = format!("SELECT CAST(value AS INTEGER) FROM {schema}.{table} WHERE key='related_rows'");
        match count(db, &sql) {
            Err(1) => {} // The table or the row does not exist.
            result => return result.map(Some),
        }
    }
    Ok(None)
}

/// The names of the two scores in `related`. A LIME database of version 77 has other names.
#[cfg(feature = "backup")]
pub(crate) fn pair_scores(db: &Connection, schema: &str) -> Result<Option<[&'static str; 2]>> {
    let found = columns(db, schema, "related", &["pword", "cword", "score", "user_score", "basescore", "base_score"])?;
    let first = |names: [&'static str; 2]| names.into_iter().find(|name| found.contains(name));
    let score = first(["score", "user_score"]).filter(|_| found.starts_with(&["pword", "cword"]));
    Ok(score.map(|score| [score, first(["basescore", "base_score"]).unwrap_or("NULL")]))
}

/// The version of the model tables, or 0 for a database without this value.
pub fn ngram_schema(db: &Connection) -> Result<i32> {
    number(db, c"SELECT CAST(value AS INTEGER) FROM main.metadata WHERE key='ngram_schema'")
}

/// The version of the supplied model rows, or 0 for a database without this value. A new model gets a
/// larger number, and the other two versions stay.
#[cfg(feature = "backup")]
#[cfg_attr(not(windows), allow(dead_code))]
pub fn ngram_data(db: &Connection) -> Result<i32> {
    number(db, c"SELECT CAST(value AS INTEGER) FROM main.metadata WHERE key='ngram_data'")
}

pub fn is_common(db: &Connection) -> Result<bool> {
    Ok(is_tables(db.number(c"PRAGMA main.user_version")?) && ngram_schema(db)? == NGRAM_SCHEMA)
}

/// The `user_version` of a file with the LIME tables
pub(crate) fn is_tables(version: i32) -> bool {
    version == TABLES_VERSION || version == VERSION
}

/// The supplied database has the common tables.
#[cfg(all(windows, feature = "backup"))]
pub(crate) fn is_common_file(path: &str) -> bool {
    Connection::open(path, true).and_then(|db| is_common(&db)) == Ok(true)
}

/// The attached database `seed` is a common database.
fn common_seed(db: &Connection) -> Result<bool> {
    let schema = c"SELECT CAST(value AS INTEGER) FROM seed.metadata WHERE key='ngram_schema'";
    Ok(is_tables(db.number(c"PRAGMA seed.user_version")?) && number(db, schema)? == NGRAM_SCHEMA)
}

/// The attached database `seed` has the current model tables.
pub(crate) fn model_seed(db: &Connection) -> bool {
    db.number(c"PRAGMA seed.user_version") == Ok(NGRAM_SCHEMA) || common_seed(db) == Ok(true)
}

/// Create the missing tables. `fill` then writes rows, before SQLite makes the indexes.
/// The caller owns the transaction.
pub(crate) fn create(db: &Connection, fill: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
    let statements = || SCHEMA.trim_start_matches('\u{feff}').split(';').filter(|s| s.contains("EXISTS"));
    let last = |sql: &str| sql.contains(" INDEX ") || sql.contains(" VIRTUAL ");
    for sql in statements().filter(|s| !last(s)) {
        run(db, sql)?;
    }
    fill(db)?;
    for sql in statements().filter(|s| last(s)) {
        match run(db, sql) {
            // A Windows version can lack FTS4. DIME never uses this table, and LIME makes its own.
            Err(1) if sql.contains(" VIRTUAL ") => {}
            result => result?,
        }
    }
    give_form(db)
}

const DESKTOP: &str = include_str!("common/desktop.sql");

/// Create the missing input tables of the desktop programs, without rows. The caller owns the transaction.
pub(crate) fn create_desktop(db: &Connection) -> Result<()> {
    PLACED.into_iter().chain([ARRAY40]).try_for_each(|table| {
        create_for(db, table, false)?;
        // An old form of `array_special` has no places. The next supplied table replaces it.
        if has_columns(db, table)? { create_for(db, table, true) } else { Ok(()) }
    })
}

/// The file has the form of the common schema: the tables, the indexes, and the column `userversion`. LIME 6 can restore a file and
/// make its own indexes again. LIME 6 still upgrades its tables below version 105, and it takes a table that is there already as a
/// complete one. So such a file needs only the tables that LIME 6 does not know.
fn is_complete(db: &Connection) -> Result<bool> {
    for table in DECISIONS.into_iter().chain(PLACED).chain([ARRAY40]) {
        if !exists(db, "main", table)? {
            return Ok(false);
        }
    }
    if !related_indexes(db)?.is_empty() {
        return Ok(false);
    }
    if db.number(c"PRAGMA main.user_version")? < TABLES_VERSION {
        return Ok(true);
    }
    for sql in SCHEMA.split(';').chain(DESKTOP.split(';')) {
        if let Some((_, rest)) = sql.split_once("CREATE TABLE IF NOT EXISTS ") {
            let name = rest.split('(').next().unwrap_or("").trim().trim_matches(['[', ']']);
            if !exists(db, "main", name)? {
                return Ok(false);
            }
        } else if let Some((_, rest)) = sql.split_once("CREATE INDEX IF NOT EXISTS ") {
            // An index of an old table with another form cannot come. A unique index can fail for two equal rows.
            let Some((name, on)) = rest.split_once(" ON ") else { continue };
            let Some((table, list)) = on.split_once('(') else { continue };
            let [name, table] = [name, table].map(|text| text.trim().trim_matches(['[', ']']));
            let wanted: Vec<_> = list.split(',').filter_map(|column| column.trim().trim_end_matches(')').split_whitespace().next()).collect();
            if table != "related"
                // A table with places in an old form gets no index, see `create_desktop`.
                && (!PLACED.contains(&table) || has_columns(db, table)?)
                && columns(db, "main", table, &wanted)?.len() == wanted.len()
                && count(db, &format!("SELECT count(*) FROM main.sqlite_master WHERE type='index' AND name='{name}'"))? == 0
            {
                return Ok(false);
            }
        }
    }
    Ok(lacking_userversion(db)?.is_empty())
}

/// The tables with the column `userversion`
fn versioned() -> impl Iterator<Item = &'static str> {
    TABLES.into_iter().chain([ARRAY40, "related", "ngram"]).chain(KEPT.into_iter().map(|kept| kept.1))
}

fn lacking_userversion(db: &Connection) -> Result<Vec<&'static str>> {
    let mut found = Vec::new();
    for table in versioned() {
        if exists(db, "main", table)? && columns(db, "main", table, &["userversion"])?.is_empty() {
            found.push(table);
        }
    }
    Ok(found)
}

/// `userversion` is NULL for an unchanged row, N for a row that changed at the user version N, and -N for a removed row.
fn add_userversion(db: &Connection) -> Result<()> {
    lacking_userversion(db)?.iter().try_for_each(|table| run(db, &format!("ALTER TABLE main.[{table}] ADD COLUMN userversion INTEGER")))
}

/// The condition that leaves out removed rows. An old table can lack the column.
pub(crate) fn live(db: &Connection, schema: &str, table: &str) -> Result<&'static str> {
    Ok(if columns(db, schema, table, &["userversion"])?.is_empty() { "" } else { " AND coalesce(userversion,0)>=0" })
}

/// Keep the marked rows of `from` in the new table `marks`, before `from` changes. `columns` has the names of the columns,
/// and `keys` are the two columns that identify a row. A second call adds the rows that `marks` does not have.
pub(crate) fn save_marks(db: &Connection, from: (&str, &str), marks: &str, keys: [&str; 2]) -> Result<()> {
    let (schema, table) = from;
    if self::columns(db, schema, table, &["userversion"])?.is_empty() {
        return Ok(());
    }
    let wanted = ["code", "code3r", "word", "related", "pword", "cword", "score", "basescore", "userversion"];
    let list = self::columns(db, schema, table, &wanted)?.join(",");
    let [a, b] = keys;
    run(db, &format!("CREATE TABLE IF NOT EXISTS {marks} AS SELECT {list} FROM {schema}.[{table}] WHERE 0"))?;
    let (name_schema, name) = marks.split_once('.').unwrap_or(("main", marks));
    run(db, &format!("CREATE INDEX IF NOT EXISTS {name_schema}.{name}_keys ON {name}({a},{b})"))?;
    run(db, &format!(
        "INSERT INTO {marks}({list}) SELECT {list} FROM {schema}.[{table}] AS t WHERE userversion IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM {marks} AS m WHERE m.{a} IS t.{a} AND m.{b} IS t.{b})"
    ))
}

/// Give the rows of `to` the marks, and add the marked rows that `to` does not have. A mark of `to` stays. So a removed row
/// never comes back as a live one. No other row changes. Then drop `marks`.
pub(crate) fn apply_marks(db: &Connection, marks: &str, to: &str, keys: [&str; 2]) -> Result<()> {
    apply_marks_in(db, marks, "main", to, keys)
}

/// The same with a target in another schema
pub(crate) fn apply_marks_in(db: &Connection, marks: &str, target: &str, to: &str, keys: [&str; 2]) -> Result<()> {
    let (schema, name) = marks.split_once('.').unwrap_or(("main", marks));
    if !exists(db, schema, name)? {
        return Ok(());
    }
    if columns(db, target, to, &["userversion"])?.is_empty() {
        run(db, &format!("ALTER TABLE {target}.[{to}] ADD COLUMN userversion INTEGER"))?;
    }
    let [a, b] = keys;
    let same = format!("m.{a} IS t.{a} AND m.{b} IS t.{b}");
    run(db, &format!(
        "UPDATE {target}.[{to}] AS t SET userversion=(SELECT m.userversion FROM {marks} AS m WHERE {same} LIMIT 1)
        WHERE userversion IS NULL AND EXISTS(SELECT 1 FROM {marks} AS m WHERE {same})"
    ))?;
    let wanted = ["code", "code3r", "word", "related", "pword", "cword", "score", "basescore", "userversion"];
    let list = self::columns(db, target, to, &wanted)?;
    let list: Vec<_> = self::columns(db, schema, name, &wanted)?.into_iter().filter(|column| list.contains(column)).collect();
    let list = list.join(",");
    run(db, &format!(
        "INSERT INTO {target}.[{to}]({list}) SELECT {list} FROM {marks} AS m
        WHERE NOT EXISTS(SELECT 1 FROM {target}.[{to}] AS t WHERE {same})"
    ))?;
    run(db, &format!("DROP TABLE {marks}"))
}

/// Give the file the one form of the common schema: each table, one index with a fixed name for each searched column, and the
/// column `userversion`. A new table has no rows. No row changes. The caller owns the transaction.
///
/// Two differences between the files stay, because only a new copy of all rows could remove them. They have no effect:
/// - The size of a page
/// - The declared type of `basescore` in the tables of LIME 6. SQLite stores and compares the numbers in the same way for each of them.
pub(crate) fn complete(db: &Connection) -> Result<()> {
    if is_complete(db)? {
        return Ok(());
    }
    if db.number(c"PRAGMA main.user_version")? >= TABLES_VERSION {
        create_missing(db)?;
        add_userversion(db)?;
    }
    give_form(db)
}

/// Run the statements of the schema in a file with its own tables.
fn create_missing(db: &Connection) -> Result<()> {
    let search = exists(db, "main", "emoji_fts")?;
    let statements = || SCHEMA.trim_start_matches('\u{feff}').split(';').filter(|s| s.contains("EXISTS"));
    let index = |sql: &str| sql.contains(" INDEX ");
    for sql in statements().filter(|sql| !index(sql)).chain(statements().filter(|sql| index(sql))) {
        match run(db, sql) {
            // A Windows version can lack FTS4.
            Err(1) if sql.contains(" VIRTUAL ") => {}
            // An old table can lack the column of an index, or it can have two rows with one code.
            Err(error) if index(sql) && [1, 19].contains(&(error & 255)) => {}
            result => result?,
        }
    }
    if !search && exists(db, "main", "emoji_fts")? && filled(db, "main", "emoji_data")? {
        run(db, "INSERT INTO main.emoji_fts(emoji_fts) VALUES('rebuild')")?;
    }
    if exists(db, "main", "ngram")? {
        run(db, IMPORTED)?;
    }
    // The statistics of an old `ANALYZE` are for other rows, and SQLite selects an index with them. A new file has none.
    (1..=4).filter(|&i| exists(db, "main", &format!("sqlite_stat{i}")) == Ok(true)).try_for_each(|i| run(db, &format!("DROP TABLE main.sqlite_stat{i}")))
}

fn give_form(db: &Connection) -> Result<()> {
    create_desktop(db)?;
    DECISIONS.iter().try_for_each(|table| create_for(db, table, false))?;
    related_indexes(db)?.iter().try_for_each(|sql| run(db, sql))?;
    run(db, "CREATE TABLE IF NOT EXISTS main.metadata(key TEXT PRIMARY KEY, value TEXT)")
}

/// The statements that give each searched column of `related` one index with the name that DIME and LIME 6 use. Only an index with
/// exactly the same column goes away. The result is empty if there is nothing to do.
fn related_indexes(db: &Connection) -> Result<Vec<String>> {
    let mut work = Vec::new();
    for column in columns(db, "main", "related", &["pword", "cword"])? {
        let wanted = format!("related_idx_{column}");
        let equal = CString::new(format!(
            "SELECT name FROM pragma_index_list('related','main') AS l WHERE origin='c' AND partial=0 AND \"unique\"=0
            AND (SELECT group_concat(lower(x.name)||x.desc||x.coll) FROM pragma_index_xinfo(l.name,'main') AS x WHERE x.key=1)='{column}0BINARY'"
        ));
        let mut stmt = db.once(&equal.map_err(|_| 1)?)?;
        let mut names = Vec::new();
        while stmt.next()? {
            names.push(String::from_utf16_lossy(&stmt.text(0)?));
        }
        if !names.contains(&wanted) {
            if count(db, &format!("SELECT count(*) FROM main.sqlite_master WHERE name='{wanted}'"))? != 0 {
                continue; // Another index has this name.
            }
            work.push(format!("CREATE INDEX main.{wanted} ON related({column})"));
        }
        work.extend(names.iter().filter(|name| **name != wanted).map(|name| format!("DROP INDEX main.\"{}\"", name.replace('"', "\"\""))));
    }
    Ok(work)
}

/// The file has the form of the common schema, or it is no file with the common tables.
fn complete_or_other(path: &str) -> Result<bool> {
    let db = Connection::open(path, true)?;
    Ok(!is_common(&db)? || is_complete(&db)?)
}

/// Give a live file the form of the common schema. Return false if there was nothing to do.
pub(crate) fn complete_file(path: &str) -> Result<bool> {
    // Many processes can call this function. If there is nothing to do, they must not stop each other.
    if complete_or_other(path)? {
        return Ok(false);
    }
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.write(|db| {
        complete(db)?;
        step("complete");
        Ok(())
    })?;
    Ok(true)
}

/// The same with an open connection
#[cfg(feature = "backup")]
pub(crate) fn complete_open(db: &mut Connection) -> Result<()> {
    if is_complete(db)? { Ok(()) } else { db.write(|db| complete(db)) }
}

pub(crate) fn exists(db: &Connection, schema: &str, table: &str) -> Result<bool> {
    let sql = format!("SELECT count(*) FROM {schema}.sqlite_master WHERE type='table' AND name='{table}'");
    Ok(count(db, &sql)? != 0)
}

/// The table exists and has a row.
pub(crate) fn filled(db: &Connection, schema: &str, table: &str) -> Result<bool> {
    Ok(exists(db, schema, table)? && count(db, &format!("SELECT EXISTS(SELECT 1 FROM {schema}.[{table}])"))? != 0)
}

/// The columns of this list that the table has. A missing table has none.
pub(crate) fn columns<'a>(db: &Connection, schema: &str, table: &str, wanted: &[&'a str]) -> Result<Vec<&'a str>> {
    let mut found = Vec::new();
    let sql = CString::new(format!("SELECT lower(name) FROM pragma_table_info('{table}','{schema}')")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    while stmt.next()? {
        found.push(String::from_utf16_lossy(&stmt.text(0)?));
    }
    Ok(wanted.iter().copied().filter(|name| found.iter().any(|f| f == name)).collect())
}

/// It finds the marks of the user without a scan.
const IMPORTED: &str = "CREATE INDEX IF NOT EXISTS main.imported ON ngram(customorder) WHERE customorder IS NOT NULL";

/// Add the tables of the model and the learning to a database of LIME. Present tables stay. The caller owns the transaction.
pub(crate) fn add_ngram(db: &Connection) -> Result<()> {
    for sql in [
        "CREATE TABLE IF NOT EXISTS main.ngram(context TEXT NOT NULL, word TEXT NOT NULL, basescore REAL,
        userscore INTEGER NOT NULL DEFAULT 0, customorder INTEGER, userversion INTEGER, PRIMARY KEY(context,word)) WITHOUT ROWID",
        IMPORTED,
        "CREATE TABLE IF NOT EXISTS main.metadata(key TEXT PRIMARY KEY, value TEXT)",
        "INSERT OR IGNORE INTO main.metadata(key,value) VALUES('model','3'),('ngram_schema','3')",
    ] {
        run(db, sql)?;
    }
    Ok(())
}

/// Create the learning file of a test version of LIME 7. The caller owns the transaction.
#[cfg(all(test, feature = "backup"))]
pub(crate) fn create_learning(db: &mut Connection) -> Result<()> {
    add_ngram(db)?;
    run(db, "PRAGMA user_version=3")
}

#[cfg(all(test, feature = "backup"))]
pub(crate) fn create_tables(db: &Connection) -> Result<()> {
    create(db, |_| Ok(()))
}

/// Upgrade a personal database: add the missing tables, and then replace the supplied model rows if the seed has a
/// larger `ngram_data`, and the supplied values of `cj` if the seed has another version of it. Return false if there was
/// nothing to do.
///
/// The tables come in many short transactions, so another process can read between them. The last transaction sets the
/// version. `renew` explains the second part. After a failure or a stop, the database is usable, and the caller tries
/// again later. Error 5 means that another maintenance task is active. Do not
/// call this function from the thread that handles keys.
///
/// The last part gives the lists of 倉頡 the selections of DIME 2.0. It needs no seed.
///
/// A file with the LIME tables of version 105 first gets version 106, see `raise`. This step needs no seed. This function is
/// the one of DIME: LIME upgrades its file with `converter::convert`.
pub fn upgrade(path: &str, seed: &str) -> Result<bool> {
    let data = upgrade_data(path, seed);
    match crate::cj::take_places(path) {
        Ok(true) if data == Ok(false) => Ok(true),
        Err(error) if data.is_ok() => Err(error),
        _ => data,
    }
}

/// The step from 105 to 106 for a file of DIME: one transaction with the form, the selections of 倉頡, the present scores as
/// the base of later incoming scores, and last the number. It writes no learned row for a score of a table, because that would
/// bring deleted learning back. The caller owns the transaction.
fn raise(db: &mut Connection) -> Result<()> {
    complete(db)?;
    if exists(db, "main", "cj")? {
        crate::cj::copy_places(db)?;
    }
    #[cfg(feature = "backup")]
    crate::converter::keep_dime_base(db)?;
    db.execute(c"PRAGMA main.user_version=106", &[])?;
    step("version");
    Ok(())
}

/// The file has the common tables of version 105.
fn is_older(db: &Connection) -> Result<bool> {
    Ok(db.number(c"PRAGMA main.user_version")? == TABLES_VERSION && ngram_schema(db)? == NGRAM_SCHEMA)
}

fn raise_file(path: &str) -> Result<bool> {
    if Connection::open(path, true).and_then(|db| is_older(&db)) != Ok(true) {
        return Ok(false);
    }
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    let Ok(Some(_lock)) = maintenance::lock(folder, Duration::ZERO) else {
        return Err(5);
    };
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    let mut changed = false;
    db.write(|db| {
        if is_older(db)? {
            raise(db)?;
            changed = true;
        }
        Ok(())
    })?;
    Ok(changed)
}

fn upgrade_data(path: &str, seed: &str) -> Result<bool> {
    // The test of the number comes before each early return.
    let raised = raise_file(path)?;
    upgrade_content(path, seed).map(|changed| changed || raised)
}

fn upgrade_content(path: &str, seed: &str) -> Result<bool> {
    // Many processes call this function. If there is nothing to do, they must not stop each other.
    let ready = Connection::open(path, true).and_then(|db| is_common(&db));
    let new = || Result::Ok(!complete_or_other(path)? || crate::renew::needed(path, seed)? || crate::renew::table::needed(path, seed)? || crate::renew::supplied::needed(path, seed)? || crate::renew::words::needed(path, seed)?);
    if ready == Ok(true) && (!Path::new(seed).is_file() || !new()?) {
        return Ok(false);
    }
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    let Ok(Some(_lock)) = maintenance::lock(folder, Duration::ZERO) else {
        return Err(5);
    };
    // A backup or a restore then knows why it must wait.
    let _update = maintenance::mark_update(folder);
    let tables = upgrade_tables(path, seed, renew::PART, renew::PAUSE);
    if (tables.is_ok() || tables == Err(14)) && Path::new(seed).is_file() {
        // A supplied database without the LIME tables can have a newer model too.
        let model = crate::renew::renew(path, seed)?.is_some();
        let rows = crate::renew::table::renew(path, seed)? || model;
        let rows = complete_file(path)? || rows;
        let rows = crate::renew::supplied::renew(path, seed)? || rows;
        let rows = crate::renew::words::renew(path, seed)? || rows;
        // Such a database cannot give the tables. If its model is in use already, there is nothing to do.
        let ready = tables == Err(14) && !rows && crate::renew::usable(path, seed)?;
        return if rows || ready { Ok(rows) } else { tables };
    }
    tables
}

/// Add the missing tables only. The caller has the lock, or no other process uses the file.
#[cfg_attr(not(feature = "backup"), allow(dead_code))]
pub(crate) fn upgrade_private(path: &str, seed: &str) -> Result<bool> {
    upgrade_tables(path, seed, renew::PART, Duration::ZERO)
}

fn upgrade_tables(path: &str, seed: &str, part: usize, pause: Duration) -> Result<bool> {
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    #[cfg(test)]
    tests::parts::limit(&db);
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    if is_common(&db)? {
        let mut changed = false;
        if is_older(&db)? {
            db.write(|db| {
                if is_older(db)? {
                    raise(db)?;
                    changed = true;
                }
                Ok(())
            })?;
        }
        return Ok(changed);
    }
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    attach_read_only(&db, "seed", seed)?;
    erase_deleted(&mut db)?;
    if !common_seed(&db)? {
        return Err(14);
    }
    match add_tables(&mut db, part, pause) {
        // Another process finished first.
        Err(e) if is_common(&db) == Ok(true) => if e & 255 == 5 { Ok(false) } else { Err(e) },
        result => result,
    }
}

/// The columns of a supplied table
fn supplied_columns(table: &str) -> &'static str {
    match table {
        "related" => PAIRS,
        "keyboard" => KEYBOARDS,
        _ if PLACED.contains(&table) => "code,position,word",
        _ => ROWS,
    }
}

/// The tables that come from the seed: the missing tables, and the tables of an upgrade that did not end.
fn new_tables(db: &Connection) -> Result<Vec<&'static str>> {
    let unfinished = unfinished(db)?;
    let mut new = Vec::new();
    for table in TABLES.into_iter().chain(["related", "keyboard"]) {
        // The Dayi table comes from the Windows file of the user only.
        if table != "dayi" && (unfinished.contains(&table) || !exists(db, "main", table)?) {
            new.push(table);
        }
    }
    Ok(new)
}

/// An upgrade still fills this table. Its rows are not complete, and the next upgrade can write them again.
pub(crate) fn is_unfinished(db: &Connection, table: &str) -> Result<bool> {
    Ok(unfinished(db)?.contains(&table))
}

fn unfinished(db: &Connection) -> Result<Vec<&'static str>> {
    if !exists(db, "main", "metadata")? {
        return Ok(Vec::new());
    }
    let mut stmt = db.once(&CString::new(format!("SELECT value FROM main.metadata WHERE key='{UNFINISHED}'")).map_err(|_| 1)?)?;
    let names = if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() };
    let known = TABLES.into_iter().chain(["related", "keyboard", ARRAY40]).chain(PLACED);
    Ok(known.filter(|table| *table != "dayi" && names.split(',').any(|name| name == *table)).collect())
}

/// Write or remove the name of a table that has only a part of its rows.
pub(crate) fn mark_unfinished(db: &Connection, table: &'static str, mark: bool) -> Result<()> {
    let mut names = unfinished(db)?;
    names.retain(|name| *name != table);
    if mark {
        names.push(table);
    }
    if names.is_empty() {
        return run(db, &format!("DELETE FROM main.metadata WHERE key='{UNFINISHED}'"));
    }
    run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('{UNFINISHED}','{}')", names.join(",")))
}

/// The user removed this supplied table, so an upgrade must not bring it back.
pub(crate) fn is_removed(db: &Connection, table: &str) -> Result<bool> {
    let mut stmt = db.once(c"SELECT value FROM main.metadata WHERE key='removed_tables'")?;
    Ok(stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?).split(',').any(|name| name == table))
}

/// The supplied tables of an input method that each product can use. A phone can lack them, so the common file of several devices has them.
#[cfg(feature = "backup")]
pub const SHARED: [&str; 4] = ["array", "array_shortcode", "array_special", "phonetic"];

/// Take the rows of the supplied input tables out of the copy for a package. Each desktop program has them. The next upgrade fills the
/// tables again. `shared` is true for a package for other devices: it keeps the tables of `SHARED`.
#[cfg(all(windows, feature = "backup"))]
pub(crate) fn remove_supplied(db: &mut Connection, shared: bool) -> Result<()> {
    db.write(|db| {
        for table in PLACED.into_iter().chain([ARRAY40, "array", "phonetic"]) {
            if shared && SHARED.contains(&table) || !exists(db, "main", table)? || !is_supplied(db, "main", table)? {
                continue;
            }
            // Rows that the user changed or removed stay.
            let marked = !columns(db, "main", table, &["userversion"])?.is_empty()
                && count(db, &format!("SELECT EXISTS(SELECT 1 FROM main.[{table}] WHERE userversion IS NOT NULL)"))? != 0;
            run(db, &if marked {
                format!("DELETE FROM main.[{table}] WHERE userversion IS NULL")
            } else if TABLES.contains(&table) {
                format!("DELETE FROM main.[{table}]")
            } else {
                format!("DROP TABLE main.[{table}]")
            })?;
            run(db, &format!("DELETE FROM main.im WHERE code='{table}'"))?;
        }
        // The user cannot change the emoji, and each program reads them from its own file.
        if exists(db, "main", "emoji_data")? {
            run(db, "DELETE FROM main.emoji_data")?;
            // A Windows version can lack FTS4. Then no check reads this index.
            let _ = run(db, "INSERT INTO main.emoji_fts(emoji_fts) VALUES('rebuild')");
        }
        // A package with the common schema has these tables without rows.
        if is_common(db)? { create_desktop(db) } else { Ok(()) }
    })
}

/// The version of the table shows that a program supplied its rows.
#[cfg(feature = "backup")]
pub(crate) fn is_supplied(db: &Connection, schema: &str, table: &str) -> Result<bool> {
    let Some(start) = supplier(table) else { return Ok(false) };
    Ok(exists(db, schema, "im")?
        && !columns(db, schema, "im", &["title", "desc"])?.is_empty()
        && count(db, &format!("SELECT count(*) FROM {schema}.im WHERE code='{table}' AND title='version' AND desc GLOB '{start}*' AND desc NOT GLOB '*-lime'"))? != 0)
}

/// Remove the tables that an upgrade did not complete. A backup calls this function for its copy.
#[cfg(all(windows, feature = "backup"))]
pub(crate) fn remove_unfinished(db: &mut Connection) -> Result<()> {
    let tables = unfinished(db)?;
    if tables.is_empty() {
        return Ok(());
    }
    db.write(|db| {
        for table in tables {
            run(db, &format!("DROP TABLE IF EXISTS main.[{table}]"))?;
        }
        run(db, &format!("DELETE FROM main.metadata WHERE key='{UNFINISHED}'"))?;
        if is_common(db)? { create_desktop(db) } else { Ok(()) }
    })
}

/// Run the statements of the schema for one table: `CREATE TABLE` or `CREATE INDEX`.
pub(crate) fn create_for(db: &Connection, table: &str, index: bool) -> Result<()> {
    let before = if index { " ON " } else { "CREATE TABLE IF NOT EXISTS " };
    let starts = [format!("{before}[{table}]("), format!("{before}{table}(")];
    for sql in SCHEMA.split(';').chain(DESKTOP.split(';')).filter(|sql| sql.contains(" INDEX ") == index && starts.iter().any(|start| sql.contains(start))) {
        run(db, sql)?;
    }
    Ok(())
}

/// Error 5 means that another process does the same work.
fn add_tables(db: &mut Connection, part: usize, pause: Duration) -> Result<bool> {
    let version = db.number(c"PRAGMA main.user_version")?;
    if !(1..=NGRAM_SCHEMA).contains(&version) {
        return Err(1); // a LIME database without a model, or an unknown database
    }
    // Find an incomplete seed before the first change.
    for table in new_tables(db)? {
        db.once(&CString::new(format!("SELECT _id,{} FROM seed.[{table}] LIMIT 0", supplied_columns(table))).map_err(|_| 1)?)?;
    }
    // The number 105 hides an old model. Thus the model gets its upgrade first.
    if version < NGRAM_SCHEMA {
        db.write(|db| {
            if matches!(db.number(c"PRAGMA main.user_version")?, 1 | 2) {
                model::upgrade(db)?;
            }
            step("model");
            Ok(())
        })?;
    }
    let mut filled_tables = Vec::new();
    db.write(|db| {
        if db.number(c"PRAGMA main.user_version")? != NGRAM_SCHEMA {
            return Err(5);
        }
        db.execute(c"CREATE TABLE IF NOT EXISTS main.metadata(key TEXT PRIMARY KEY, value TEXT)", &[])?;
        let old = unfinished(db)?;
        for table in new_tables(db)? {
            // The last transaction creates the tables without rows.
            if old.contains(&table) || filled(db, "seed", table)? {
                create_for(db, table, false)?;
                filled_tables.push(table);
            }
        }
        if old != filled_tables {
            run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('{UNFINISHED}','{}')", filled_tables.join(",")))?;
        }
        step("tables");
        Ok(())
    })?;
    for table in &filled_tables {
        fill_table(db, table, part, pause)?;
        timed(db, pause, |db| create_for(db, table, true))?;
        step("index");
    }
    let mut changed = false;
    db.write(|db| {
        if is_common(db)? {
            return Ok(());
        }
        changed = true;
        finish(db)
    })?;
    Ok(changed)
}

/// Write one short transaction. Then give the database to the other processes.
pub(crate) fn timed(db: &mut Connection, pause: Duration, work: impl FnOnce(&mut Connection) -> Result<()>) -> Result<()> {
    let begin = Instant::now();
    db.write(work)?;
    // Without a pause, no other process uses the file.
    if !pause.is_zero() {
        std::thread::sleep(renew::pause_after(begin.elapsed(), pause));
    }
    Ok(())
}

/// Copy the rows of one table in parts. After a stop, continue after the last row.
pub(crate) fn fill_table(db: &mut Connection, table: &str, part: usize, pause: Duration) -> Result<()> {
    let columns = supplied_columns(table);
    let (mut rows, mut last) = match filled_part(db, table, columns)? {
        Some(place) => place,
        None => {
            // The rows are from another seed.
            loop {
                let mut left = 0;
                timed(db, pause, |db| {
                    require_unfinished(db, table)?;
                    left = changed(db, &format!("DELETE FROM main.[{table}] WHERE _id IN (SELECT _id FROM main.[{table}] LIMIT {part})"))?;
                    Ok(())
                })?;
                step("clear");
                if left == 0 {
                    break;
                }
            }
            db.write(|db| {
                require_unfinished(db, table)?;
                run(db, &format!("DROP TABLE main.[{table}]"))?;
                create_for(db, table, false)
            })?;
            (0, 0)
        }
    };
    loop {
        let end = count(db, &format!("SELECT coalesce(max(_id),0) FROM (SELECT _id FROM seed.[{table}] WHERE _id>{last} ORDER BY _id LIMIT {part})"))?;
        if end == 0 {
            return Ok(());
        }
        timed(db, pause, |db| {
            require_unfinished(db, table)?;
            if count(db, &format!("SELECT count(*) FROM main.[{table}]"))? != rows {
                return Err(5);
            }
            rows += changed(db, &format!("INSERT INTO main.[{table}]({columns}) SELECT {columns} FROM seed.[{table}] WHERE _id>{last} AND _id<={end} ORDER BY _id"))?;
            step("rows");
            Ok(())
        })?;
        last = end;
        step("part");
    }
}

/// Another process can finish the table. Then its rows belong to the user.
fn require_unfinished(db: &Connection, table: &str) -> Result<()> {
    if is_unfinished(db, table)? { Ok(()) } else { Err(5) }
}

/// The number of rows in the table and the last `_id` of these rows in the seed. Return `None` if the rows are not equal
/// to the first rows of the seed.
fn filled_part(db: &Connection, table: &str, columns: &str) -> Result<Option<(i32, i32)>> {
    let values: Vec<_> = columns.split(',').map(|name| format!("quote({})", name.trim())).collect();
    let select = |schema: &str| {
        let sql = format!("SELECT {},_id FROM {schema}.[{table}] ORDER BY _id", values.join("||','||"));
        db.once(&CString::new(sql).map_err(|_| 1)?)
    };
    let (mut main, mut seed) = (select("main")?, select("seed")?);
    let (mut rows, mut last) = (0, 0);
    while main.next()? {
        rows += 1;
        // A new table has the numbers from 1, unless the numbers come from the seed.
        if !seed.next()? || main.text(0)? != seed.text(0)? || !columns.starts_with("_id") && main.int(1) != rows {
            return Ok(None);
        }
        last = seed.int(1);
    }
    Ok(Some((rows, last)))
}

/// Take the `im` rows of the seed.
pub(crate) fn copy_info(db: &Connection, table: &str) -> Result<()> {
    run(db, &format!("DELETE FROM main.im WHERE code='{table}'"))?;
    run(db, &format!("INSERT INTO main.im({INFO}) SELECT {INFO} FROM seed.im WHERE code='{table}' ORDER BY _id"))
}

/// The table has the columns of a supplied table.
pub(crate) fn has_columns(db: &Connection, table: &str) -> Result<bool> {
    let wanted: Vec<_> = supplied_columns(table).split(',').collect();
    Ok(columns(db, "main", table, &wanted)?.len() == wanted.len())
}

/// Add the tables without rows and the information about the new tables, and set the version.
fn finish(db: &mut Connection) -> Result<()> {
    if db.number(c"PRAGMA main.user_version")? != NGRAM_SCHEMA {
        return Err(5);
    }
    let new = new_tables(db)?;
    let complete = unfinished(db)?;
    create(db, |db| {
        for table in new {
            let rows = |schema: &str| count(db, &format!("SELECT count(*) FROM {schema}.[{table}]"));
            if rows("main")? != rows("seed")? || !complete.contains(&table) && rows("seed")? != 0 {
                return Err(5);
            }
            if table == "related" {
                db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) SELECT key,value FROM seed.metadata WHERE key='related_rows'", &[])?;
            }
            if supplied_columns(table) == ROWS {
                copy_info(db, table)?;
            }
        }
        Ok(())
    })?;
    run(db, &format!("DELETE FROM main.metadata WHERE key='{UNFINISHED}'"))?;
    db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) VALUES('ngram_schema','3')", &[])?;
    // This upgrade does not replace the supplied model rows, so it must not take the number of the seed.
    db.execute(c"INSERT OR IGNORE INTO main.metadata(key,value) VALUES('ngram_data','0')", &[])?;
    step("schema");
    db.number(c"SELECT count(*) FROM (SELECT context,word,basescore,userscore,customorder FROM main.ngram LIMIT 1)")?;
    if ngram_schema(db)? != NGRAM_SCHEMA {
        return Err(1);
    }
    raise(db)
}

#[cfg(test)]
pub(crate) mod tests;
