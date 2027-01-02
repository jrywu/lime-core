//! The decisions of the user about input methods: installed or removed, with the time. docs/DESIGN_MERGE_SYNC.md, section 7, has the
//! rules. A merge takes the later decision of both sides, applies it, and keeps it, so that it reaches each device.
//!
//! Two places have the state:
//! - The table `table_decision` has the last decision about each input method with its time. It goes from device to device.
//! - The key `removed_tables` of `metadata` has the tables that are removed in this file. It has no time, and an upgrade of the supplied
//!   tables reads it too. A merge never reads it from a package.
//!
//! Only an action of the user makes a decision. A missing or empty table is no decision.
use crate::common::{self, ARRAY40, KEPT, LAST_TIME, TABLES, changed, count, exists, filled, run};
use crate::merge::{Line, Lines, Outcome};
use crate::sqlite::{Connection, Result};
use crate::uses::is_name;

pub const TABLE: &str = "table_decision";
const TIME: &str = "CASE WHEN typeof(time)='integer' THEN max(0,min(time,1073741824)) ELSE 0 END";

/// The owner of the target of a merge
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    /// LIME on Android and iOS
    Phone,
    Mac,
    Dime,
    /// The common file of the daily sync. It has no input table, so it only passes the decisions on.
    File,
}

#[cfg(test)]
thread_local! {
    /// A test can be LIME on a phone, LIME on a Mac, or DIME, on each system.
    pub static PRETENDED: std::cell::Cell<Side> = const { std::cell::Cell::new(Side::Phone) };
}

impl Side {
    /// LIME on this system
    pub fn lime() -> Self {
        #[cfg(test)]
        let mac = PRETENDED.get() == Self::Mac;
        #[cfg(not(test))]
        let mac = cfg!(target_os = "macos");
        if mac { Self::Mac } else { Self::Phone }
    }

    /// The program that owns the live database on this system. DIME and LIME use the same functions for the daily sync, and only DIME
    /// uses this library on Windows.
    pub fn program() -> Self {
        #[cfg(test)]
        let dime = PRETENDED.get() == Self::Dime;
        #[cfg(not(test))]
        let dime = cfg!(windows);
        if dime { Self::Dime } else { Self::lime() }
    }

    /// This rule is the only one for the input methods that a decision of another device does not touch here. The decision still goes
    /// through this device to the next one.
    fn keeps(self, table: &str) -> bool {
        match self {
            Self::Phone => false,
            // The input methods with an own place in DIME and in LIME on a Mac: 大易, 行列, 行列40, 注音 and 倉頡
            Self::Mac | Self::Dime => ["dayi", "array", ARRAY40, "phonetic", "cj"].contains(&table),
            Self::File => true,
        }
    }
}

fn create(db: &Connection) -> Result<()> {
    common::create_for(db, TABLE, false)
}

/// The tables that are removed in this file
fn list(db: &Connection) -> Result<Vec<String>> {
    if !exists(db, "main", "metadata")? {
        return Ok(Vec::new());
    }
    let mut stmt = db.once(c"SELECT value FROM main.metadata WHERE key='removed_tables'")?;
    let value = if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() };
    Ok(value.split(',').filter(|name| !name.is_empty()).map(str::to_string).collect())
}

/// Write the state of this file. Other names stay.
fn set_list(db: &Connection, table: &str, removed: bool) -> Result<()> {
    let mut names = list(db)?;
    if names.iter().any(|name| name == table) == removed {
        return Ok(());
    }
    names.retain(|name| name != table);
    if removed {
        names.push(table.to_string());
    }
    if names.is_empty() {
        return run(db, "DELETE FROM main.metadata WHERE key='removed_tables'");
    }
    let value: Vec<u16> = names.join(",").encode_utf16().collect();
    run(db, "CREATE TABLE IF NOT EXISTS main.metadata(key TEXT PRIMARY KEY, value TEXT)")?;
    db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) VALUES('removed_tables',?)", &[&value])
}

/// The input methods that this file must not take from a package
pub fn removed(db: &Connection, side: Side) -> Result<Vec<String>> {
    let mut names = list(db)?;
    // DIME keeps the table of LIME with this name for LIME. The list is about the supplied table of DIME.
    names.retain(|name| side != Side::Dime || !side.keeps(name));
    if exists(db, "main", TABLE)? {
        let mut stmt = db.once(c"SELECT name FROM main.table_decision WHERE removed=1")?;
        while stmt.next()? {
            let name = String::from_utf16_lossy(&stmt.text(0)?);
            if !side.keeps(&name) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

/// The user installed or removed this input method now. The caller owns the transaction, and it changes the table itself.
///
/// The last decision can have this second or a time in the future. This one then gets the next second.
pub fn decide(db: &mut Connection, table: &str, removed: bool) -> Result<()> {
    create(db)?;
    let now = common::clock();
    let last = common::number(db, &std::ffi::CString::new(format!("SELECT {TIME} FROM main.{TABLE} WHERE name='{table}'")).map_err(|_| 1)?)?;
    let time = if last >= now { last.saturating_add(1).min(LAST_TIME) } else { now };
    run(db, &format!("INSERT OR REPLACE INTO main.{TABLE}(name,removed,time) VALUES('{table}',{},{time})", i32::from(removed)))?;
    set_list(db, table, removed)?;
    crate::sync_state::changed(db)
}

/// Take the later decisions of the package and apply them. The caller owns the transaction, and it takes the tables after this.
pub fn merge(db: &mut Connection, side: Side) -> Result<Lines> {
    let mut lines = Vec::new();
    if !filled(db, "pack", TABLE)? {
        return Ok(lines);
    }
    let mut line = Line::new(TABLE, Outcome::Merged);
    let all = count(db, &format!("SELECT count(*) FROM pack.{TABLE}"))?;
    let names = ["name", "removed", "time"];
    if common::columns(db, "pack", TABLE, &names)?.len() < names.len() {
        line.outcome = Outcome::Failed;
        lines.push(line);
        return Ok(lines);
    }
    create(db)?;
    let mut later = Vec::new();
    {
        // With equal times the removal wins, so two devices always get the same result.
        let sql = format!(
            "SELECT p.name,p.rank%2,p.rank/2,m.name IS NULL,p.rank>coalesce(m.rank,-1) FROM
                (SELECT name,max({TIME}*2+removed) AS rank FROM pack.{TABLE} WHERE typeof(name)='text' AND typeof(removed)='integer' AND removed IN (0,1) GROUP BY name) AS p
                LEFT JOIN (SELECT name,{TIME}*2+removed AS rank FROM main.{TABLE}) AS m ON m.name=p.name ORDER BY p.name"
        );
        let mut stmt = db.once(&std::ffi::CString::new(sql).map_err(|_| 1)?)?;
        let mut good = 0;
        while stmt.next()? {
            let name = String::from_utf16_lossy(&stmt.text(0)?);
            if !is_name(&name) {
                continue;
            }
            good += 1;
            if stmt.int(4) != 0 {
                later.push((name, stmt.int(1) != 0, stmt.int(2), stmt.int(3) != 0));
            }
        }
        line.leave(all - good, "not-usable");
    }
    let mut applied = Vec::new();
    for (name, removed, time, new) in later {
        // A column of a later version stays.
        run(
            db,
            &format!(
                "INSERT INTO main.{TABLE}(name,removed,time) VALUES('{name}',{},{time}) ON CONFLICT(name) DO UPDATE SET removed=excluded.removed,time=excluded.time",
                i32::from(removed)
            ),
        )?;
        if new { line.added += 1 } else { line.changed += 1 }
        if side.keeps(&name) {
            continue;
        }
        set_list(db, &name, removed)?;
        // A later version can have a table that this one does not know. The decision goes to the next device.
        if removed && TABLES.contains(&name.as_str()) {
            let mut one = Line::new(&name, Outcome::Removed);
            let kept = KEPT.iter().find(|kept| side == Side::Dime && kept.0 == name).map(|kept| kept.1);
            for table in [Some(name.as_str()), kept].into_iter().flatten() {
                one.changed += remove(db, &name, table)?;
            }
            if one.changed > 0 {
                applied.push(one);
            }
        }
    }
    lines.push(line);
    lines.extend(applied);
    Ok(lines)
}

/// Remove the rows of an input method as LIME does it. The learned words are in `ngram` and stay. LIME keeps the learned rows of a removed
/// table in `<table>_user`, and it offers them at the next import.
fn remove(db: &mut Connection, name: &str, table: &str) -> Result<i32> {
    if !filled(db, "main", table)? {
        return Ok(0);
    }
    keep_learned(db, name, table)?;
    let rows = changed(db, &format!("DELETE FROM main.[{table}]"))?;
    if exists(db, "main", "im")? {
        run(db, &format!("DELETE FROM main.im WHERE code='{table}'"))?;
    }
    Ok(rows)
}

fn keep_learned(db: &mut Connection, name: &str, table: &str) -> Result<()> {
    let wanted = ["code", "word", "score"];
    if common::columns(db, "main", table, &wanted)?.len() < wanted.len() {
        return Ok(());
    }
    let places = if exists(db, "main", "ngram")? {
        format!("OR EXISTS(SELECT 1 FROM main.ngram AS n WHERE n.context='@#{name}/'||t.code AND n.word=t.word AND n.userscore>0)")
    } else {
        String::new()
    };
    // A changed or removed row also stays.
    let marked = if common::columns(db, "main", table, &["userversion"])?.is_empty() { "" } else { "OR t.userversion IS NOT NULL" };
    let learned = format!("t.word<>'' AND t.code<>'' AND (t.score>0 {places} {marked})");
    if count(db, &format!("SELECT EXISTS(SELECT 1 FROM main.[{table}] AS t WHERE {learned})"))? == 0 {
        return Ok(());
    }
    let copy = format!("{table}_user");
    if !filled(db, "main", &copy)? {
        run(db, &format!("DROP TABLE IF EXISTS main.[{copy}]"))?;
        return run(db, &format!("CREATE TABLE main.[{copy}] AS SELECT * FROM main.[{table}] AS t WHERE {learned} ORDER BY score DESC"));
    }
    let own = common::columns(db, "main", table, &["_id", "code", "code3r", "word", "related", "score", "basescore", "userversion"])?;
    if own.contains(&"userversion") && common::columns(db, "main", &copy, &["userversion"])?.is_empty() {
        run(db, &format!("ALTER TABLE main.[{copy}] ADD COLUMN userversion INTEGER"))?;
    }
    let columns = common::columns(db, "main", &copy, &own)?;
    if !wanted.iter().all(|name| columns.contains(name)) {
        return Ok(());
    }
    let same = "t.code=u.code AND t.word=u.word";
    run(
        db,
        &format!(
            "UPDATE main.[{copy}] AS u SET score=(SELECT max(t.score) FROM main.[{table}] AS t WHERE {same})
            WHERE EXISTS(SELECT 1 FROM main.[{table}] AS t WHERE {same} AND t.score>coalesce(u.score,0))"
        ),
    )?;
    // A change or a removal by the user also goes to a row that the copy has.
    if columns.contains(&"userversion") {
        run(
            db,
            &format!(
                "UPDATE main.[{copy}] AS u SET userversion=(SELECT t.userversion FROM main.[{table}] AS t WHERE {same} AND t.userversion IS NOT NULL LIMIT 1)
                WHERE EXISTS(SELECT 1 FROM main.[{table}] AS t WHERE {same} AND t.userversion IS NOT NULL)"
            ),
        )?;
    }
    let columns = columns.join(",");
    run(db, &format!("INSERT INTO main.[{copy}]({columns}) SELECT {columns} FROM main.[{table}] AS t WHERE {learned} AND NOT EXISTS(SELECT 1 FROM main.[{copy}] AS u WHERE {same})"))
}

#[cfg(test)]
mod tests;
