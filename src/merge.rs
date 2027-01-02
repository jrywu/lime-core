//! The merge of a backup of the other product. DIME and LIME have different tables, so a full copy
//! would delete data. All rules use names, codes, and words, never `_id`. One exception is the number of
//! supplied `related` rows that the seed of DIME carries.
//!
//! A merge takes the larger value and never a sum. Thus a second merge of a package changes nothing.
pub(crate) use crate::common::attach;
use crate::common::{self, EXTRA, KEPT, KEPT_INPUT, LAST_TIME, NGRAM, TABLES, changed, count, exists, filled, run};
use crate::converter::{self, Learning};
use crate::pairs as decisions;
use crate::phrases::{self, TIMES};
use crate::table_decision::{self, Side};
use crate::progress::{Phase, tell};
use crate::sqlite::{Connection, Result};
use pairs::Base;
use scores::Known;
use std::ffi::CString;

pub(crate) mod pairs;
mod places;
mod scores;

/// The product that owns the target, and the source of the package
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Dime,
    /// A package of DIME. LIME fills its words before the merge.
    Lime,
    /// A package of LIME for LIME: both sides have the same layout of the tables.
    BothLime,
    /// A package of DIME for DIME: the same. Only Windows has DIME.
    #[cfg_attr(not(windows), allow(dead_code))]
    BothDime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// The target had no rows. It has the table of the package now.
    Added,
    Merged,
    /// DIME only keeps the table, and the package has a different one. The target has the new table now.
    Replaced,
    /// The package has no rows for this table. The target keeps its table.
    Kept,
    /// The learning file has the converted learning of this database already.
    Converted,
    /// The package has learning for a table that the target does not have.
    Missing,
    /// The table lacks a necessary column. The target did not change.
    Failed,
    /// This version does not know the table.
    Ignored,
    /// A later version wrote the list of the supplied pairs. The target did not change.
    Newer,
    /// The target has a newer supplied table of pairs. It did not change.
    Older,
    /// The user removed the input method on one of the devices, and this is the last decision. `changed` has the rows that went away now.
    Removed,
}

/// The result for one table
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub table: String,
    pub outcome: Outcome,
    /// DIME only keeps the table.
    pub unused: bool,
    pub added: i32,
    pub changed: i32,
    /// The rows that the target did not take, with the reason. The header lists the reasons.
    pub left: Vec<(i32, &'static str)>,
    /// Numbers that a complete merge can have too, for example the supplied rows of the other product. They are
    /// information, so the result stays complete.
    pub notes: Vec<(i32, &'static str)>,
}

pub type Lines = Vec<Line>;

impl Line {
    pub fn new(table: &str, outcome: Outcome) -> Self {
        Self { table: table.to_string(), outcome, unused: false, added: 0, changed: 0, left: Vec::new(), notes: Vec::new() }
    }

    /// The result and the details for the report. The header explains the words.
    pub fn words(&self) -> (&'static str, String) {
        let word = match self.outcome {
            Outcome::Failed => "other-columns",
            Outcome::Ignored => "unknown-table",
            Outcome::Newer => "newer-list",
            Outcome::Older => "newer-table",
            Outcome::Kept => "not-in-package",
            Outcome::Converted => "converted-before",
            Outcome::Missing => "",
            Outcome::Removed => "removed",
            _ if !self.left.is_empty() => "partial",
            Outcome::Added => "added",
            Outcome::Merged => "merged",
            Outcome::Replaced => "replaced",
        };
        let mut words: Vec<_> = self.left.iter().chain(&self.notes).map(|(rows, reason)| format!("{reason}={rows}")).collect();
        if self.unused {
            words.insert(0, "unused".to_string());
        }
        (word, words.join(" "))
    }

    /// Add rows that the target did not take.
    pub fn leave(&mut self, rows: i32, reason: &'static str) {
        add(&mut self.left, rows, reason);
    }

    /// Add a number that is only information.
    pub fn note(&mut self, rows: i32, reason: &'static str) {
        add(&mut self.notes, rows, reason);
    }

    /// Add the numbers of a second table that goes into the same target.
    fn join(&mut self, second: Self) {
        self.added += second.added;
        self.changed += second.changed;
        second.left.into_iter().for_each(|(rows, reason)| self.leave(rows, reason));
        second.notes.into_iter().for_each(|(rows, reason)| self.note(rows, reason));
    }
}

/// Each reason occurs one time.
fn add(list: &mut Vec<(i32, &'static str)>, rows: i32, reason: &'static str) {
    match list.iter_mut().find(|entry| entry.1 == reason) {
        Some(entry) => entry.0 += rows,
        None if rows != 0 => list.push((rows, reason)),
        None => {}
    }
}

const COLUMNS: [&str; 7] = ["code", "code3r", "word", "related", "score", "basescore", "userversion"];
const INFO: [&str; 8] = ["code", "title", "desc", "keyboard", "disable", "selkey", "endkey", "spacestyle"];

/// The columns that both tables have, as a list for SQL.
fn shared(db: &Connection, from: &str, to: &str, wanted: &[&str]) -> Result<String> {
    let source = common::columns(db, "pack", from, wanted)?;
    Ok(common::columns(db, "main", to, &source)?.join(","))
}

fn has(db: &Connection, schema: &str, table: &str, wanted: &[&str]) -> Result<bool> {
    Ok(common::columns(db, schema, table, wanted)?.len() == wanted.len())
}

/// The value of an `im` row, or an empty text.
fn info(db: &Connection, schema: &str, table: &str, title: &str) -> Result<String> {
    if !has(db, schema, "im", &["code", "title", "desc"])? {
        return Ok(String::new());
    }
    let sql = format!("SELECT coalesce(desc,'') FROM {schema}.im WHERE code='{table}' AND title='{title}'");
    let sql = CString::new(sql).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    Ok(if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() })
}

/// Take the learned rows and the phrases of the user from `ngram` in the attached database `from`. The
/// caller owns the transaction.
pub fn merge_model(db: &Connection, from: &str) -> Result<Line> {
    let mut line = Line::new("ngram", Outcome::Merged);
    let good = "typeof(context)='text' AND typeof(word)='text'";
    let rows = || count(db, "SELECT count(*) FROM main.ngram");
    let before = rows()?;
    let mut all = changed(
        db,
        &format!(
            "INSERT INTO main.ngram(context,word,userscore)
            SELECT context,word,min(userscore,1000000) FROM {from}.ngram
            WHERE typeof(userscore)='integer' AND userscore>0 AND {good}
            ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore WHERE excluded.userscore>userscore"
        ),
    )?;
    // The phrases of the package follow the phrases of the target.
    let phrase = phrases::ANY_MARK;
    let last = count(db, &format!("SELECT coalesce(max(customorder),0) FROM main.ngram WHERE NOT ({phrase})"))?;
    all += changed(
        db,
        &format!(
            "INSERT INTO main.ngram(context,word,customorder)
            SELECT context,word,{last}+row_number() OVER (ORDER BY customorder,context,word) FROM {from}.ngram AS p
            WHERE typeof(customorder)='integer' AND {good} AND NOT ({phrase}) AND NOT EXISTS(SELECT 1 FROM main.ngram AS t
                WHERE t.context=p.context AND t.word=p.word AND t.customorder IS NOT NULL)
            ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder"
        ),
    )?;
    let removed = older_decisions(db, from)?;
    // A phrase that the user added or removed on one side has this state in the result.
    let (known, mark) = (format!("({} OR {})", phrases::IS_ADDED, phrases::IS_BLOCKED), phrases::ADDED);
    all += changed(
        db,
        &format!(
            "INSERT INTO main.ngram(context,word,customorder)
            SELECT context,word,CASE WHEN customorder IN (-2,-3) THEN customorder ELSE {mark} END FROM {from}.ngram AS p
            WHERE {known} AND {good} AND word NOT IN (SELECT word FROM temp.older) AND NOT EXISTS(SELECT 1 FROM main.ngram AS t
                WHERE t.context=p.context AND t.word=p.word AND t.customorder IS NOT NULL)
            ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder"
        ),
    )?;
    if has_times(db, from)? {
        run(db, &format!("CREATE TABLE IF NOT EXISTS main.{TIMES}(word TEXT PRIMARY KEY, time INTEGER NOT NULL)"))?;
        run(
            db,
            &format!(
                "INSERT INTO main.{TIMES}(word,time) SELECT word,min(time,{LAST_TIME}) FROM {from}.{TIMES}
                WHERE typeof(time)='integer' AND time>0 AND word NOT IN (SELECT word FROM temp.older)
                AND word IN (SELECT word FROM {from}.ngram WHERE {known} AND {good})
                ON CONFLICT(word) DO UPDATE SET time=excluded.time WHERE excluded.time>time"
            ),
        )?;
    }
    run(db, "DROP TABLE temp.older")?;
    line.added = rows()? - before + removed;
    line.changed = all - line.added;
    line.leave(
        count(db, &format!("SELECT count(*) FROM {from}.ngram WHERE {phrase} AND typeof(customorder)='integer' AND {good} AND NOT {known}"))?,
        "unknown-mark",
    );
    let bad = format!(
        "SELECT count(*) FROM {from}.ngram WHERE typeof(userscore) NOT IN ('integer','null')
        OR typeof(customorder) NOT IN ('integer','null') OR NOT ({good}) AND (userscore>0 OR customorder IS NOT NULL)"
    );
    line.leave(count(db, &bad)?, "wrong-type");
    line.leave(unknown_columns(db, from, "ngram", &NGRAM)?, UNKNOWN_COLUMN);
    if exists(db, from, TIMES)? {
        line.leave(unknown_columns(db, from, TIMES, &["word", "time"])?, UNKNOWN_COLUMN);
    }
    Ok(line)
}

fn has_times(db: &Connection, schema: &str) -> Result<bool> {
    has(db, schema, TIMES, &["word", "time"])
}

/// A phrase can be added on one side and removed on the other side. The newer decision of the user wins. A decision without a
/// time is older than one with a time. With equal times the removal wins, so two devices always get the same result. A time in the
/// future stays as it is: the next decision of the user in the target gets a later time, so the same backup cannot win again.
///
/// Remove the older marks from the target, and give the number of removed rows. `temp.older` gets the phrases with an
/// older decision in `from`.
fn older_decisions(db: &Connection, from: &str) -> Result<i32> {
    let decisions = |schema: &str| -> Result<String> {
        let time = match has_times(db, schema)? {
            true => format!("(SELECT min(time,{LAST_TIME}) FROM {schema}.{TIMES} AS t WHERE t.word=n.word AND typeof(time)='integer')"),
            false => "NULL".to_string(),
        };
        Ok(format!(
            "SELECT word,max({blocked}) AS blocked,coalesce({time},0) AS time FROM {schema}.ngram AS n
            WHERE customorder IS NOT NULL AND ({added} OR {blocked}) AND typeof(word)='text' GROUP BY word",
            added = phrases::IS_ADDED,
            blocked = phrases::IS_BLOCKED
        ))
    };
    let (pack, own) = (decisions(from)?, decisions("main")?);
    run(db, "DROP TABLE IF EXISTS temp.older")?;
    run(db, "DROP TABLE IF EXISTS temp.newer")?;
    run(
        db,
        &format!(
            "CREATE TEMP TABLE newer AS SELECT p.word AS word,p.time>m.time OR p.time=m.time AND p.blocked AS wins FROM ({pack}) AS p JOIN ({own}) AS m ON m.word=p.word
            WHERE p.blocked<>m.blocked"
        ),
    )?;
    let marks = format!(
        "customorder IS NOT NULL AND ({} OR {}) AND word IN (SELECT word FROM temp.newer WHERE wins)",
        phrases::IS_ADDED, phrases::IS_BLOCKED
    );
    // The common file of the sync has no supplied row and no such column.
    let own = if has(db, "main", "ngram", &["basescore"])? { "basescore IS NULL AND userscore=0" } else { "userscore=0" };
    let removed = changed(db, &format!("DELETE FROM main.ngram WHERE {marks} AND {own}"))?;
    run(db, &format!("UPDATE main.ngram SET customorder=NULL WHERE {marks}"))?;
    run(db, "CREATE TEMP TABLE older AS SELECT word FROM temp.newer WHERE NOT wins")?;
    run(db, "DROP TABLE temp.newer")?;
    Ok(removed)
}

/// The learning of a LIME package: the rows of its model file, the rows of `ngram` in its database, and the converted rows
/// of its tables. A package can have each of them.
pub struct Learned {
    pub rows: Option<Learning>,
    /// The model file of the package.
    pub model: Option<String>,
    /// The database of the package has the table `ngram`.
    pub own: bool,
    /// Rows of the tables with a larger score than in the model, although the converter did not run.
    pub behind: i32,
    /// The supplied pairs that the user deleted in LIME 6
    pub deleted: Option<converter::Deleted>,
}

impl Learned {
    /// `lime` is the database of the package, and `model` is its learning file.
    pub fn read(lime: &mut Connection, model: Option<&str>) -> Result<Self> {
        let mut rows = Learning::read(lime)?;
        let own = has(lime, "main", "ngram", &["context", "word", "userscore", "customorder"])?;
        let mut file = model.map(|path| Connection::open(path, true)).transpose()?;
        // A database with its own model has both values of the identity.
        let mut converted = own && converter::converted(lime)?;
        if let Some(file) = &file {
            converted |= converter::converted_into(lime, file)?;
        }
        let model = model.map(str::to_string);
        if !converted {
            return Ok(Self { rows: Some(rows), model, own, behind: 0, deleted: converter::Deleted::of_package(lime)? });
        }
        // A phrase that the user deleted must not come back, so these rows stay in the tables.
        if own {
            rows.keep_behind(lime)?;
        }
        if let Some(file) = &mut file {
            rows.keep_behind(file)?;
        }
        Ok(Self { rows: None, model, own, behind: rows.len(), deleted: None })
    }
}

/// Merge the learning of a LIME package into `ngram` of DIME. The database of the package has the name `pack`, and its model
/// file has the name `model`. The caller owns the transaction.
///
/// Each step takes the larger value, so a use that is in more than one place counts one time.
pub fn merge_learning(db: &mut Connection, learned: &Learned) -> Result<Line> {
    let mut line = Line::new("ngram", Outcome::Merged);
    if learned.model.is_some() {
        line.join(merge_model(db, "model")?);
    }
    if learned.own {
        line.join(merge_model(db, "pack")?);
    } else if filled(db, "pack", "ngram")? {
        // The table lacks a necessary column.
        line.leave(count(db, "SELECT count(*) FROM pack.ngram")?, "not-usable");
    }
    line.leave(learned.behind, "only-in-tables");
    if let Some(rows) = &learned.rows {
        let (added, changed) = rows.write(db)?;
        line.added += added;
        line.changed += changed;
    }
    if let Some(deleted) = &learned.deleted {
        line.note(deleted.hide_unused(db)?, "deleted-pairs");
    }
    Ok(line)
}

/// Merge the learning of a DIME package into DIME. The database of the package has the name `pack`. The caller owns the transaction.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn join_dime(db: &mut Connection) -> Result<Lines> {
    let mut lines = vec![merge_model(db, "pack")?];
    lines.extend(merge_tables(db, Target::BothDime)?);
    // An earlier version of DIME has the selections of 倉頡 in the table.
    if exists(db, "main", "cj")? {
        crate::cj::copy_places(db)?;
    }
    Ok(lines)
}

/// Merge the tables of the attached database `pack` into `main`. The caller owns the transaction.
pub fn merge_tables(db: &mut Connection, target: Target) -> Result<Lines> {
    let dime = matches!(target, Target::Dime | Target::BothDime);
    // The decisions about input methods come first, so that a removed one does not come back.
    let side = if dime { Side::Dime } else { Side::lime() };
    let mut lines = table_decision::merge(db, side)?;
    let removed = table_decision::removed(db, side)?;
    for (i, table) in TABLES.into_iter().enumerate() {
        // The last unit is the work after this loop.
        tell(Phase::Tables, i as u64, TABLES.len() as u64 + 1)?;
        let kept = KEPT.iter().find(|k| k.0 == table).map(|k| k.1);
        let input = KEPT_INPUT.iter().any(|k| k.0 == table);
        let (from, to) = match (target, kept) {
            (Target::Dime, Some(kept)) => (table, kept),
            (Target::BothLime, _) => (table, table),
            (Target::BothDime, Some(kept)) => (kept, kept),
            // The table of a LIME user comes first. Without it, the file has the supplied table of DIME, or an older DIME kept the table of the
            // LIME user under the first name.
            (Target::Lime, Some(kept)) if input && !filled(db, "pack", kept)? => (table, table),
            (Target::Lime, Some(kept)) => (kept, table),
            _ => (table, table),
        };
        let copied = kept.filter(|kept| target == Target::Lime && exists(db, "pack", &format!("{kept}_user")) == Ok(true)).unwrap_or(from);
        let kept = kept.filter(|_| target != Target::BothLime);
        let copy = merge_copy(db, copied, to)?;
        if removed.iter().any(|name| name == table) {
            lines.extend(copy.map(|line| Line { unused: dime, ..line }));
            if (filled(db, "pack", from)? || filled(db, "pack", table)?) && !lines.iter().any(|line| line.table == table) {
                lines.push(Line::new(table, Outcome::Removed));
            }
            continue;
        }
        // DIME has its own supplied tables of 行列 and 注音. It keeps the one of LIME only for the rows of its user.
        if input && target == Target::Dime && common::is_supplied(db, "pack", from)? && own_rows(db, from)? == 0 {
            lines.extend(copy.map(|line| Line { unused: true, ..line }));
            continue;
        }
        // The backup of another computer can have an older table, so it never replaces the table of this one.
        let mut line = merge_table(db, from, to, target == Target::Dime)?;
        if kept.is_some() && !input {
            let second = if dime { take_scores(db, table)? } else { from_dime(db, table, line.is_some() || copy.is_some())? };
            match (dime, &mut line, second) {
                // LIME has one table, and both tables of the package go into it.
                (false, Some(line), Some(second)) => line.join(second),
                (false, None, second) => line = second,
                (_, _, second) => lines.extend(second),
            }
        }
        if line.is_none() && filled(db, "main", to)? {
            line = Some(Line::new(to, Outcome::Kept));
        }
        for mut line in line.into_iter().chain(copy) {
            line.unused = dime;
            lines.push(line);
        }
        if dime && kept.is_some() && !input && filled(db, "main", table)? && !lines.iter().any(|l| l.table == table) {
            lines.push(Line::new(table, Outcome::Kept));
        }
    }
    tell(Phase::Tables, TABLES.len() as u64, TABLES.len() as u64 + 1)?;
    for table in EXTRA {
        let kept = KEPT_INPUT.iter().find(|k| k.0 == table).map(|k| k.1);
        let (from, to) = match (target, kept) {
            (Target::Dime, Some(kept)) => (table, kept),
            (Target::Lime, Some(kept)) if filled(db, "pack", kept)? => (kept, table),
            (Target::BothDime, Some(kept)) => (kept, kept),
            _ => (table, table),
        };
        // A supplied table comes only together with a new 行列, so that the lists of a present 行列 stay as they are.
        let new = !dime && lines.iter().any(|line| line.table == "array" && line.outcome == Outcome::Added);
        if !new && common::is_supplied(db, "pack", from)? || common::is_supplied(db, "main", to)? {
            continue;
        }
        if let Some(mut line) = merge_extra(db, table, from, to)? {
            line.unused = true;
            lines.push(line);
        }
    }
    // The decisions come first, so that a deleted pair does not come into `related`.
    lines.extend(merge_decisions(db)?);
    if !exists(db, "pack", "related")? {
        // There are no pairs to merge.
    } else if pairs::is_newer(db, "pack")? || pairs::is_newer(db, "main")? {
        // This version cannot tell which pairs the user changed.
        lines.push(Line::new("related", Outcome::Newer));
    } else {
        let mut own = Base::find(db, "main", None)?;
        own.complete(db)?;
        let mut pack = Base::find(db, "pack", Some(&own))?;
        // These sides are LIME.
        (own.exact, pack.exact) = (!dime, matches!(target, Target::Dime | Target::BothLime));
        let unknown = pack.prefer(db, "pack", &own)?;
        let changes = pack.places(db, &own)?;
        let mut line = merge_related(db, &pack, &own, &changes.placed)?;
        line.leave(unknown, UNKNOWN);
        own.take_marks(db, &changes)?;
        lines.push(line);
    }
    merge_use(db, &mut lines)?;
    if exists(db, "pack", "im")? && !has(db, "pack", "im", &["code", "title", "desc"])? {
        lines.push(Line::new("im", Outcome::Failed));
    }
    leave_columns(db, target, &mut lines)?;
    unknown_tables(db, "pack", &mut lines)?;
    for name in ["learned", "missing", "old", "base_p", "base_t"] {
        run(db, &format!("DROP TABLE IF EXISTS temp.{name}"))?;
    }
    Ok(lines)
}

/// The decisions of the user about pairs
fn merge_decisions(db: &Connection) -> Result<Option<Line>> {
    let Some(found) = decisions::merge(db, "pack")? else { return Ok(None) };
    let mut line = Line::new(decisions::TABLE, Outcome::Merged);
    (line.added, line.changed) = (found.added, found.changed);
    line.leave(found.left, "not-usable");
    line.leave(unknown_columns(db, "pack", decisions::TABLE, &["first", "second", "removed", "time"])?, UNKNOWN_COLUMN);
    Ok(Some(line))
}

/// Merge only the learned data of the file `pack`, in one transaction: the uses, the phrases, and the decisions with their time. This is the
/// merge of the daily sync, in both directions. `side` owns `db`: an input method that the user removed goes away there. The second value is
/// true if something changed. Without a change, no row of `lime_core` changes.
pub fn merge_learned(db: &mut Connection, pack: &str, side: Side) -> Result<(Lines, bool)> {
    tell(Phase::Learning, 0, 1)?;
    let result = with_package(db, pack, None, |db| {
        // A later time replaces an earlier one, so the sum grows with each change.
        let times = |db: &Connection| -> Result<String> {
            if !exists(db, "main", TIMES)? {
                return Ok("0".into());
            }
            let mut stmt = db.once(c"SELECT CAST(total(time) AS INTEGER)||' '||count(*) FROM main.phrase_time")?;
            Ok(if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() })
        };
        let before = times(db)?;
        let mut lines = vec![merge_model(db, "pack")?];
        lines.extend(table_decision::merge(db, side)?);
        lines.extend(merge_decisions(db)?);
        let changed = lines.iter().any(|line| line.added != 0 || line.changed != 0) || times(db)? != before;
        if changed {
            crate::learn::changed(db)?;
        }
        Ok((lines, changed))
    })?;
    tell(Phase::Learning, 1, 1)?;
    Ok(result)
}

/// The reason for rows with data in a column that this version does not know
const UNKNOWN_COLUMN: &str = "unknown-column";

/// A name from a package for SQL
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The number of rows with data in a column that this version does not know. A merge leaves these values out.
fn unknown_columns(db: &Connection, schema: &str, table: &str, known: &[&str]) -> Result<i32> {
    let sql = CString::new(format!("SELECT name FROM pragma_table_info('{table}','{schema}')")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    let mut tests = Vec::new();
    // SQLite has a limit for the size of an expression.
    while stmt.next()? && tests.len() < 100 {
        let name = String::from_utf16_lossy(&stmt.text(0)?);
        if !known.iter().any(|k| k.eq_ignore_ascii_case(&name)) {
            tests.push(format!("coalesce(t.{},0) NOT IN (0,'')", quoted(&name)));
        }
    }
    drop(stmt);
    if tests.is_empty() {
        return Ok(0);
    }
    match count(db, &format!("SELECT count(*) FROM {schema}.[{table}] AS t WHERE {}", tests.join(" OR "))) {
        // SQLite cannot find a name with a wrong encoding. Then each row can have data there.
        Err(1) => count(db, &format!("SELECT count(*) FROM {schema}.[{table}]")),
        result => result,
    }
}

/// Add the rows with data in an unknown column to the lines of their tables.
fn leave_columns(db: &Connection, target: Target, lines: &mut Lines) -> Result<()> {
    let rows = ["_id", "code", "code3r", "word", "related", "score", "basescore", "userversion"];
    // Early versions of LIME had the codes of both words in `related`.
    let pairs = ["_id", "pword", "cword", "score", "basescore", "user_score", "base_score", "pcode", "ccode", "userversion"];
    let other: [(&str, &[&str]); 3] =
        [("related", &pairs), ("dictionary", &["word", "basescore", "score"]), ("emoji_user", &["value", "last_used", "use_count"])];
    for (table, known) in TABLES.into_iter().map(|table| (table, &rows[..])).chain(other) {
        if !filled(db, "pack", table)? {
            continue;
        }
        let left = unknown_columns(db, "pack", table, known)?;
        if left == 0 {
            continue;
        }
        let kept = KEPT.iter().find(|k| k.0 == table && matches!(target, Target::Dime | Target::BothDime));
        let name = kept.map_or(table, |k| k.1);
        match lines.iter_mut().find(|line| line.table == name) {
            Some(line) => line.leave(left, UNKNOWN_COLUMN),
            None => {
                let mut line = Line::new(name, Outcome::Merged);
                line.leave(left, UNKNOWN_COLUMN);
                lines.push(line);
            }
        }
    }
    Ok(())
}

/// The name of the line for the tables that this version does not know
pub const OTHER_TABLES: &str = "other-tables";

/// The package has tables with rows that this version does not know. All of them have one line with their number. A name comes from the
/// package, so it can have each text, and the report does not show it.
pub fn unknown_tables(db: &Connection, schema: &str, lines: &mut Lines) -> Result<()> {
    // On iOS, the tables learn_* have the state of the exchange between the app and the keyboard. The uses are in `ngram` too.
    const OTHER: [&str; 23] = [
        "android_metadata", "dictionary", "im", "imlist", "keyboard", "learn_changed", "learn_decided", "learn_files", "learn_rejected",
        "learn_taken", "learn_waiting", "lime_core", pairs::TABLE, "lime_score_base", "lime_score_mark", "mapping", "metadata", "ngram", TIMES,
        decisions::TABLE, table_decision::TABLE, "related", "emoji_user",
    ];
    let sql = CString::new(format!("SELECT name FROM {schema}.sqlite_master WHERE type='table' ORDER BY name")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    let mut tables = 0;
    while stmt.next()? {
        let name = String::from_utf16_lossy(&stmt.text(0)?);
        let table = name.strip_suffix("_user").unwrap_or(&name);
        let known = TABLES.contains(&table)
            || KEPT.iter().any(|k| k.1 == table)
            || common::PLACED.contains(&name.as_str())
            || name == common::ARRAY40
            || OTHER.contains(&name.as_str())
            || ["sqlite_", "emoji_data", "emoji_fts"].iter().any(|start| name.starts_with(start));
        // A table that SQLite cannot read counts as a table with rows.
        if known || count(db, &format!("SELECT EXISTS(SELECT 1 FROM {schema}.{})", quoted(&name))) == Ok(0) {
            continue;
        }
        tables += 1;
    }
    let mut line = Line::new(OTHER_TABLES, Outcome::Ignored);
    line.note(tables, "tables");
    // A package can have two databases with the same tables.
    match lines.iter_mut().find(|line| line.table == OTHER_TABLES) {
        Some(known) if known.notes[0].0 < tables => *known = line,
        None if tables > 0 => lines.push(line),
        _ => {}
    }
    Ok(())
}

/// The `im` rows show if two tables have the same source.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Same,
    Different,
    Unknown,
}

fn source(db: &Connection, from: &str, to: &str) -> Result<Source> {
    let mut result = Source::Unknown;
    // The amount changes when the user adds a row, so it says nothing about the source.
    for title in ["source", "import", "version", "name"] {
        let (a, b) = (info(db, "pack", from, title)?, info(db, "main", to, title)?);
        if a.is_empty() || b.is_empty() {
            continue;
        }
        if a != b {
            return Ok(Source::Different);
        }
        result = Source::Same;
    }
    Ok(result)
}

/// The Windows table never goes to LIME, also not from a package that has it under a wrong name.
fn windows(db: &Connection, from: &str) -> Result<bool> {
    Ok(info(db, "pack", from, "version")?.starts_with(common::WINDOWS_DAYI))
}

/// Take the marks of changed and removed rows from the table `from` of the package, see `common::apply_marks`.
fn take_marks(db: &Connection, from: &str, to: &str) -> Result<()> {
    if !exists(db, "pack", from)? || !exists(db, "main", to)? {
        return Ok(());
    }
    run(db, "DROP TABLE IF EXISTS temp.marks")?;
    common::save_marks(db, ("pack", from), "temp.marks", ["code", "word"])?;
    common::apply_marks(db, "temp.marks", to, ["code", "word"])
}

/// Merge a table. `keep` means that the target only keeps it for the other product, so it can take a new
/// table. Return None if the package has no rows for this table.
fn merge_table(db: &mut Connection, from: &str, to: &str, keep: bool) -> Result<Option<Line>> {
    if !filled(db, "pack", from)? || windows(db, from)? {
        return Ok(None);
    }
    if !has(db, "pack", from, &["_id", "code", "word"])? {
        return Ok(Some(Line::new(to, Outcome::Failed)));
    }
    let new = scores::find(db, "pack", from, "base_p")?;
    if !filled(db, "main", to)? {
        let mut line = Line::new(to, Outcome::Added);
        line.added = add_table(db, from, to)?;
        scores::write(db, to, (new == Known::Listed).then_some("base_p"))?;
        if !keep {
            add_keyboard(db, to)?;
        }
        return Ok(Some(line));
    }
    let old = scores::find(db, "main", to, "base_t")?;
    let source = source(db, from, to)?;
    if keep && source == Source::Different && new != Known::Unknown && old != Known::Unknown {
        return replace(db, from, to, new, old).map(Some);
    }
    let mut line = Line::new(to, Outcome::Merged);
    // One list is sufficient for two tables from the same file.
    let shared = source == Source::Same && (new == Known::Listed || old == Known::Listed);
    if shared {
        for (a, b) in [("base_t", "base_p"), ("base_p", "base_t")] {
            run(db, &format!("INSERT OR IGNORE INTO temp.{a} SELECT * FROM temp.{b}"))?;
        }
        if old == Known::Listed {
            run(db, "DELETE FROM temp.base_p")?;
            run(db, "INSERT INTO temp.base_p SELECT * FROM temp.base_t")?;
        }
    }
    let known = shared || new != Known::Unknown && old != Known::Unknown;
    let (new, old) = if shared { (Known::Listed, Known::Listed) } else { (new, old) };
    if known {
        learned(db, "pack", from, (new == Known::Listed).then_some("base_p"))?;
        if source != Source::Same {
            added_rows(db, from)?;
        }
        // Only the package changed this row, so its score is right, also if it is lower.
        let same = new == old && new == Known::Listed && (shared || equal_bases(db)?);
        line.changed = raise(db, to, same.then_some("base_t"))?;
        line.note(larger(db, to)?, LARGER);
    } else {
        learned(db, "pack", from, None)?;
        let other = format!(
            "SELECT count(*) FROM temp.learned AS l WHERE EXISTS(SELECT 1 FROM main.[{to}] AS t WHERE {SAME})
            AND NOT EXISTS(SELECT 1 FROM main.[{to}] AS t WHERE {SAME} AND t.score IS l.score)"
        );
        line.leave(count(db, &other)?, "unknown-scores");
    }
    // A row that the target lacks can be a row of the user, also with the score 0. A row of a different
    // table must not come into a table that somebody uses.
    let every = source == Source::Same || keep && source == Source::Unknown;
    let place = if every || keep { Place::Own } else { Place::Last };
    line.added = add_rows(db, from, to, every, known, place)?;
    if every && keep {
        add_info(db, from, to)?;
    }
    take_marks(db, from, to)?;
    line.leave(missing(db, from, to)?, "other-table");
    if known && old == Known::Listed {
        scores::write(db, to, Some("base_t"))?;
    }
    Ok(Some(line))
}

/// Both lists have the same supplied scores.
fn equal_bases(db: &Connection) -> Result<bool> {
    let other = "SELECT count(*) FROM temp.base_p AS p JOIN temp.base_t AS t ON t.code=p.code AND t.word=p.word WHERE t.score IS NOT p.score";
    Ok(count(db, other)? == 0)
}

/// Take the table of the package. The changed rows of the old table stay.
fn replace(db: &mut Connection, from: &str, to: &str, new: Known, old: Known) -> Result<Line> {
    let mut line = Line::new(to, Outcome::Replaced);
    let columns = common::columns(db, "main", to, &COLUMNS)?.join(",");
    run(db, "DROP TABLE IF EXISTS temp.old")?;
    run(db, &format!("CREATE TEMP TABLE old AS SELECT _id,{columns} FROM main.[{to}]"))?;
    run(db, &format!("DELETE FROM main.[{to}]"))?;
    line.added = add_table(db, from, to)?;
    learned(db, "temp", "old", (old == Known::Listed).then_some("base_t"))?;
    line.changed = raise(db, to, None)?;
    line.changed += changed(
        db,
        &format!(
            "INSERT INTO main.[{to}]({columns}) SELECT {columns} FROM temp.old WHERE _id IN (SELECT l.row FROM temp.learned AS l
            WHERE NOT EXISTS(SELECT 1 FROM main.[{to}] AS t WHERE {SAME})) ORDER BY _id"
        ),
    )?;
    let rows = format!("SELECT count(*) FROM (SELECT code,word FROM temp.old EXCEPT SELECT code,word FROM main.[{to}])");
    // A removed or changed row of the old table stays so.
    run(db, "DROP TABLE IF EXISTS temp.marks")?;
    common::save_marks(db, ("temp", "old"), "temp.marks", ["code", "word"])?;
    common::apply_marks(db, "temp.marks", to, ["code", "word"])?;
    take_marks(db, from, to)?;
    line.leave(count(db, &rows)?, "old-table");
    scores::write(db, to, (new == Known::Listed).then_some("base_p"))?;
    Ok(line)
}

/// Merge `<table>_user`. LIME moves the learned rows there when the user deletes a table, so this can be
/// the only copy.
fn merge_copy(db: &mut Connection, from: &str, to: &str) -> Result<Option<Line>> {
    let (from, to) = (format!("{from}_user"), format!("{to}_user"));
    if !filled(db, "pack", &from)? {
        return Ok(None);
    }
    let needed = ["_id", "code", "word", "score"];
    let mut line = Line::new(&to, Outcome::Added);
    if !has(db, "pack", &from, &needed)? || exists(db, "main", &to)? && !has(db, "main", &to, &needed)? {
        line.outcome = Outcome::Failed;
        return Ok(Some(line));
    }
    if !filled(db, "main", &to)? {
        let columns = common::columns(db, "pack", &from, &COLUMNS)?.join(",");
        run(db, &format!("DROP TABLE IF EXISTS main.[{to}]"))?;
        run(db, &format!("CREATE TABLE main.[{to}] AS SELECT _id,{columns} FROM pack.[{from}]"))?;
        line.added = count(db, &format!("SELECT count(*) FROM main.[{to}]"))?;
        number_rows(db, &to)?;
        return Ok(Some(line));
    }
    line.outcome = Outcome::Merged;
    learned(db, "pack", &from, None)?;
    line.changed = raise(db, &to, None)?;
    line.note(larger(db, &to)?, LARGER);
    line.added = add_rows(db, &from, &to, true, true, Place::Own)?;
    take_marks(db, &from, &to)?;
    number_rows(db, &to)?;
    Ok(Some(line))
}

/// LIME makes these tables without a key, so a new row has no number.
fn number_rows(db: &Connection, table: &str) -> Result<()> {
    run(db, &format!("UPDATE main.[{table}] SET _id=rowid+(SELECT coalesce(max(_id),0) FROM main.[{table}]) WHERE _id IS NULL"))
}

/// DIME fills this table. It takes the learned rows of LIME. The other rows are only in the LIME table.
fn take_scores(db: &mut Connection, table: &str) -> Result<Option<Line>> {
    let copy = format!("{table}_user");
    let from = if filled(db, "pack", table)? { table } else { &copy };
    if !filled(db, "main", table)? || !filled(db, "pack", from)? || !has(db, "pack", from, &["_id", "code", "word", "score"])? {
        return Ok(None);
    }
    let mut line = Line::new(table, Outcome::Merged);
    let listed = scores::find(db, "pack", from, "base_p")? == Known::Listed;
    learned(db, "pack", from, listed.then_some("base_p"))?;
    line.changed = raise(db, table, None)?;
    line.note(larger(db, table)?, LARGER);
    // DIME makes its Dayi table from the Windows file again, so it takes no other row.
    if table != "dayi" {
        line.added = add_rows(db, from, table, false, true, Place::Last)?;
    }
    take_marks(db, from, table)?;
    line.note(missing(db, from, table)?, if windows(db, from)? { "windows-table" } else { "only-in-lime-table" });
    Ok(Some(line))
}

/// The table that DIME fills gives its learned rows to LIME. `other` means that the package also has the
/// table of a LIME user, which has priority.
fn from_dime(db: &mut Connection, table: &str, other: bool) -> Result<Option<Line>> {
    if !filled(db, "pack", table)? {
        return Ok(None);
    }
    let own = filled(db, "main", table)?;
    if !own && !other && table != "dayi" {
        return merge_table(db, table, table, false);
    }
    let mut line = Line::new(table, Outcome::Merged);
    let rows = learned(db, "pack", table, None)?;
    if own {
        line.changed = raise(db, table, None)?;
        line.note(larger(db, table)?, LARGER);
        if table != "dayi" {
            line.added = add_rows(db, table, table, false, true, Place::Last)?;
        }
    } else {
        if rows == 0 {
            return Ok(None);
        }
        line.outcome = Outcome::Missing;
    }
    if own {
        take_marks(db, table, table)?;
    }
    let left = if own { missing(db, table, table)? } else { rows };
    if table == "dayi" && own {
        // The supplied rows of Windows are not a loss. A learned row without a place in the LIME table is one.
        let lost = count(db, &format!("SELECT count(*) FROM temp.learned AS l WHERE NOT EXISTS(SELECT 1 FROM main.[{table}] AS t WHERE {SAME})"))?;
        line.leave(lost, "other-table");
        line.note(left - lost, "windows-table");
    } else {
        line.leave(left, if table == "dayi" { "windows-table" } else { "other-table" });
    }
    Ok(Some(line))
}

/// Copy a complete table with its `im` rows. Return the number of rows.
fn add_table(db: &Connection, from: &str, to: &str) -> Result<i32> {
    run(
        db,
        &format!(
            "CREATE TABLE IF NOT EXISTS main.[{to}](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text,
            word text, related text, score integer, basescore integer, userversion INTEGER)"
        ),
    )?;
    let columns = shared(db, from, to, &COLUMNS)?;
    let rows = changed(db, &format!("INSERT INTO main.[{to}]({columns}) SELECT {columns} FROM pack.[{from}] ORDER BY _id"))?;
    if KEPT.iter().any(|k| k.1 == to) {
        run(db, &format!("CREATE INDEX IF NOT EXISTS main.{to}_idx_code ON [{to}](code)"))?;
    }
    if has(db, "pack", "im", &["code", "title", "desc"])? {
        run(db, &format!("DELETE FROM main.im WHERE code='{to}'"))?;
        add_info(db, from, to)?;
    }
    Ok(rows)
}

/// LIME shows an input method with the layout in its `im` row `keyboard`. DIME needs no layout, so its tables can lack this row. The layout
/// with the name of the table is the usual one.
fn add_keyboard(db: &Connection, table: &str) -> Result<()> {
    let complete = has(db, "main", "im", &["code", "title", "desc", "keyboard"])? && has(db, "main", "keyboard", &["code", "desc"])?;
    if !complete || info(db, "main", table, "version")?.is_empty() {
        return Ok(());
    }
    run(
        db,
        &format!(
            "INSERT INTO main.im(code,title,desc,keyboard) SELECT code,'keyboard',desc,code FROM main.keyboard WHERE code='{table}'
            AND NOT EXISTS(SELECT 1 FROM main.im WHERE code='{table}' AND title='keyboard') LIMIT 1"
        ),
    )
}

/// Take the `im` rows of the package. The code of a row is the name of the table.
fn add_info(db: &Connection, from: &str, to: &str) -> Result<()> {
    if !has(db, "pack", "im", &["code", "title", "desc"])? {
        return Ok(());
    }
    let columns = shared(db, "im", "im", &INFO[1..])?;
    let new = format!("SELECT {columns} FROM pack.im WHERE code='{from}' EXCEPT SELECT {columns} FROM main.im WHERE code='{to}'");
    if count(db, &format!("SELECT count(*) FROM ({new})"))? == 0 {
        return Ok(());
    }
    run(
        db,
        &format!("DELETE FROM main.im AS t WHERE code='{to}' AND EXISTS(SELECT 1 FROM pack.im AS p WHERE p.code='{from}' AND p.title IS t.title)"),
    )?;
    run(
        db,
        &format!("INSERT INTO main.im(code,{columns}) SELECT '{to}',{columns} FROM pack.im WHERE code='{from}' ORDER BY rowid"),
    )
}

/// Keep a table for a later version. All its rows stay, also rows without a word. DIME keeps `table` under its second name.
fn merge_extra(db: &Connection, table: &str, from: &str, to: &str) -> Result<Option<Line>> {
    if !filled(db, "pack", from)? {
        return Ok(None);
    }
    let old = !has(db, "pack", from, &["position"])?;
    if !has(db, "pack", from, &["_id", "code", "word"])? || old && table != "array_special" {
        return Ok(Some(Line::new(to, Outcome::Failed)));
    }
    let complete = || has(db, "main", to, &["code", "position", "word"]);
    if !filled(db, "main", to)? && !complete()? {
        run(db, &format!("DROP TABLE IF EXISTS main.{to}"))?;
        if to == table {
            common::create_for(db, table, false)?;
            common::create_for(db, table, true)?;
        } else {
            run(db, &format!("CREATE TABLE main.{to}(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text)"))?;
            run(db, &format!("CREATE INDEX IF NOT EXISTS main.{to}_idx_code ON {to}(code)"))?;
        }
    }
    // The old form of `array_special` has no places. The order of its rows gives them.
    let names = if old || !complete()? { "code,word" } else { "code,position,word" };
    let mut line = Line::new(to, Outcome::Merged);
    if filled(db, "main", to)? {
        let rows = format!("SELECT count(*) FROM (SELECT {names} FROM pack.{from} EXCEPT SELECT {names} FROM main.{to})");
        line.leave(count(db, &rows)?, "other-table");
    } else {
        line.outcome = Outcome::Added;
        let place = if old { format!("(SELECT count(*) FROM pack.{from} AS b WHERE b.code IS a.code AND b._id<=a._id)") } else { "position".into() };
        // Two rows with one place are an error in the package. Only the table with the second name can keep both.
        let sql = format!("INSERT OR IGNORE INTO main.{to}(code,position,word) SELECT code,{place},word FROM pack.{from} AS a ORDER BY _id");
        line.added = changed(db, &sql)?;
        line.leave(count(db, &format!("SELECT count(*) FROM pack.{from}"))? - line.added, "not-usable");
        // LIME shows each code of `im` as an input method.
        if to != table {
            add_info(db, from, to)?;
        }
    }
    Ok(Some(line))
}

/// Put the changed rows of a table into `temp.learned`: one row for each code and word, with the largest
/// score. Without `base`, each supplied score is 0. Return the number of rows.
fn learned(db: &Connection, schema: &str, from: &str, base: Option<&str>) -> Result<i32> {
    db.execute(c"DROP TABLE IF EXISTS temp.learned", &[])?;
    db.execute(
        c"CREATE TEMP TABLE learned(code, word, score INTEGER, row INTEGER, PRIMARY KEY(code,word)) WITHOUT ROWID",
        &[],
    )?;
    if !has(db, schema, from, &["code", "word", "score"])? {
        return Ok(0);
    }
    let rule = base.map_or("score>0".to_string(), |base| format!("score IS NOT {}", scores::of(base, "p")));
    changed(
        db,
        &format!(
            "INSERT INTO temp.learned SELECT code,word,score,_id FROM (
                SELECT code,word,max(coalesce(score,0)) AS score,_id FROM {schema}.[{from}]
                WHERE typeof(score) IN ('integer','null') AND typeof(code)='text' AND typeof(word)='text' AND word<>''
                GROUP BY code,word) AS p WHERE {rule}"
        ),
    )
}

/// The rows that the user added to a supplied table also count as changed, although their score can be 0. The supplied rows came first, and
/// `amount` has their number. If the user deleted supplied rows, a row at the end can look like a supplied one. It then stays out, so no
/// supplied row of another version comes in.
fn added_rows(db: &Connection, from: &str) -> Result<()> {
    if !info(db, "pack", from, "version")?.starts_with("lime-core-") {
        return Ok(());
    }
    let Some(amount) = info(db, "pack", from, "amount")?.parse::<i64>().ok().filter(|amount| *amount > 0) else { return Ok(()) };
    run(
        db,
        &format!(
            "INSERT OR IGNORE INTO temp.learned SELECT code,word,coalesce(score,0),_id FROM pack.[{from}]
            WHERE _id>=(SELECT min(_id) FROM pack.[{from}])+{amount} AND typeof(score) IN ('integer','null')
            AND typeof(code)='text' AND typeof(word)='text' AND word<>'' ORDER BY _id"
        ),
    )
}

/// The number of the rows with a score or from the user in a table of the package
fn own_rows(db: &mut Connection, from: &str) -> Result<i32> {
    let listed = scores::find(db, "pack", from, "base_p")? == Known::Listed;
    learned(db, "pack", from, listed.then_some("base_p"))?;
    added_rows(db, from)?;
    count(db, "SELECT count(*) FROM temp.learned")
}

const SAME: &str = "l.code=t.code AND l.word=t.word";

/// Take the scores of `temp.learned`. The larger value counts. With `base`, a row that only the package
/// changed takes the score of the package. Return the number of changed rows.
fn raise(db: &Connection, to: &str, base: Option<&str>) -> Result<i32> {
    let larger = "max(l.score,coalesce(t.score,0))";
    let score = match base {
        Some(base) => format!("CASE WHEN coalesce(t.score,0) IS {} THEN l.score ELSE {larger} END", scores::of(base, "t")),
        None => larger.to_string(),
    };
    changed(
        db,
        &format!(
            "UPDATE main.[{to}] AS t SET score=(SELECT {score} FROM temp.learned AS l WHERE {SAME})
            WHERE EXISTS(SELECT 1 FROM temp.learned AS l WHERE {SAME} AND {score} IS NOT coalesce(t.score,0))"
        ),
    )
}

/// The reason for a row that keeps the larger score of the target
const LARGER: &str = "larger-score";

/// After `raise`: the number of rows that did not take the lower score of `temp.learned`.
fn larger(db: &Connection, to: &str) -> Result<i32> {
    count(db, &format!("SELECT count(*) FROM main.[{to}] AS t JOIN temp.learned AS l ON {SAME} WHERE l.score<coalesce(t.score,0)"))
}

/// Find the pairs of code and word that the target does not have. NULL is equal to NULL here.
fn find_missing(db: &Connection, from: &str, to: &str) -> Result<()> {
    run(db, "DROP TABLE IF EXISTS temp.missing")?;
    run(db, &format!("CREATE TEMP TABLE missing AS SELECT code,word FROM pack.[{from}] EXCEPT SELECT code,word FROM main.[{to}]"))?;
    run(db, "CREATE INDEX temp.missing_pair ON missing(code,word)")
}

/// The number of rows that the target does not have.
fn missing(db: &Connection, from: &str, to: &str) -> Result<i32> {
    count(db, &format!("SELECT count(*) FROM (SELECT code,word FROM pack.[{from}] EXCEPT SELECT code,word FROM main.[{to}])"))
}

/// The place of a new row in the list of its code. No present row of the target changes its place.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// Both tables have the same scale, so the row gets the place that its `basescore` gives.
    Own,
    /// The row comes from another version of the table, so it goes behind all rows of its code.
    Last,
}

/// Add the rows that the target does not have: all of them, or only the changed rows.
fn add_rows(db: &Connection, from: &str, to: &str, every: bool, known: bool, place: Place) -> Result<i32> {
    if !every && !known {
        return Ok(0);
    }
    find_missing(db, from, to)?;
    let columns = shared(db, from, to, &COLUMNS)?;
    // The rows of one code come in the order of `basescore` and then of `_id`.
    let last = format!("(SELECT min(coalesce(t.basescore,0)) FROM main.[{to}] AS t WHERE t.code IS p.code)");
    let last = format!("CASE WHEN coalesce(basescore,0)>{last} THEN {last} ELSE basescore END AS basescore");
    let values = if place == Place::Last { columns.replace("basescore", &last) } else { columns.clone() };
    let rule = if every { "" } else { "AND p._id IN (SELECT row FROM temp.learned)" };
    changed(
        db,
        &format!(
            "INSERT INTO main.[{to}]({columns}) SELECT {values} FROM pack.[{from}] AS p
            WHERE EXISTS(SELECT 1 FROM temp.missing AS m WHERE m.code IS p.code AND m.word IS p.word) {rule} ORDER BY _id"
        ),
    )
}

/// The reason for a pair that takes the supplied number, because its table is not known
const UNKNOWN: &str = "unknown-table";

/// Merge the pairs. A supplied pair without a score stays out if the user did not edit it. `pack` and `own` tell
/// which rows are supplied and which `basescore` the user wrote. `places` has the numbers that replace such a `basescore`.
fn merge_related(db: &Connection, pack: &Base, own: &Base, places: &[(String, String, i64)]) -> Result<Line> {
    let mut line = Line::new("related", Outcome::Merged);
    let Some([score, base]) = common::pair_scores(db, "pack")?.filter(|_| has(db, "pack", "related", &["_id"]) == Ok(true)) else {
        line.outcome = Outcome::Failed;
        return Ok(line);
    };
    db.execute(c"DROP TABLE IF EXISTS temp.pairs", &[])?;
    db.execute(
        c"CREATE TEMP TABLE pairs(pword, cword, score INTEGER, base INTEGER, row INTEGER, kind INTEGER, PRIMARY KEY(pword,cword)) WITHOUT ROWID",
        &[],
    )?;
    pack.sort(db, "pack", "pack_kinds")?;
    own.sort(db, "main", "own_kinds")?;
    // `basescore` comes from an edited row, or from the row with the largest score.
    let good = "typeof(pword)='text' AND typeof(cword)='text' AND pword<>'' AND cword<>''";
    run(
        db,
        &format!(
            "INSERT INTO temp.pairs SELECT pword,cword,best,base,last,kind FROM (
                SELECT pword,cword,max(score) OVER (PARTITION BY pword,cword) AS best,base,kind,
                    max(_id) OVER (PARTITION BY pword,cword) AS last,
                    row_number() OVER (PARTITION BY pword,cword ORDER BY kind DESC,score DESC,base DESC,_id) AS place
                FROM (SELECT coalesce((SELECT k.kind FROM temp.pack_kinds AS k WHERE k.row=_id),0) AS kind, pword,cword,_id,CASE WHEN typeof({score})='integer' THEN max({score},0) ELSE 0 END AS score,
                    CASE WHEN typeof({base})='integer' THEN {base} ELSE 0 END AS base FROM pack.related WHERE {good}))
            WHERE place=1"
        ),
    )?;
    if !places.is_empty() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let mut stmt = db.once(c"UPDATE temp.pairs SET base=CAST(? AS INTEGER) WHERE pword=? AND cword=?")?;
        for (first, second, value) in places {
            stmt.again(&[&wide(&value.to_string()), &wide(first), &wide(second)])?;
        }
    }
    let left = format!("SELECT count(*) FROM pack.related WHERE NOT ({good}) AND {score}>0 OR typeof({score}) NOT IN ('integer','null')");
    line.leave(count(db, &left)?, "wrong-type");
    const PAIR: &str = "p.pword=t.pword AND p.cword=t.cword";
    line.changed = changed(
        db,
        &format!(
            "UPDATE main.related AS t SET score=(SELECT p.score FROM temp.pairs AS p WHERE {PAIR})
            WHERE EXISTS(SELECT 1 FROM temp.pairs AS p WHERE {PAIR} AND p.score>coalesce(t.score,0))"
        ),
    )?;
    // The user wrote this `basescore`. LIME writes 0 for a pair that it learned, so 0 counts only for a supplied pair
    // that the user edited and never used. A value of the user in the target stays if it is larger.
    const WRITTEN: &str = "(p.kind>1 AND p.base>0 OR p.kind=3 AND p.score=0 OR p.kind=4)";
    line.changed += changed(
        db,
        &format!(
            "UPDATE main.related AS t SET basescore=(SELECT p.base FROM temp.pairs AS p WHERE {PAIR})
            WHERE EXISTS(SELECT 1 FROM temp.pairs AS p WHERE {PAIR} AND {WRITTEN} AND CASE WHEN t._id IN (SELECT row FROM temp.own_kinds WHERE kind>1)
                THEN p.base>coalesce(t.basescore,0) ELSE p.base IS NOT coalesce(t.basescore,0) END)"
        ),
    )?;
    db.execute(
        c"DELETE FROM temp.pairs WHERE EXISTS(SELECT 1 FROM main.related AS t WHERE t.pword=pairs.pword AND t.cword=pairs.cword)",
        &[],
    )?;
    if exists(db, "main", decisions::TABLE)? {
        let deleted = changed(
            db,
            "DELETE FROM temp.pairs WHERE EXISTS(SELECT 1 FROM main.pair_decision AS d WHERE d.first=pairs.pword AND d.second=pairs.cword AND d.removed=1)",
        )?;
        line.note(deleted, "deleted-pairs");
    }
    // Each pair that is not certainly a supplied one stays.
    line.added = changed(
        db,
        "INSERT INTO main.related(pword,cword,score,basescore) SELECT pword,cword,score,base FROM temp.pairs WHERE score>0 OR kind>0 ORDER BY row",
    )?;
    run(db, "DROP TABLE IF EXISTS temp.marks")?;
    common::save_marks(db, ("pack", "related"), "temp.marks", ["pword", "cword"])?;
    common::apply_marks(db, "temp.marks", "related", ["pword", "cword"])?;
    line.note(count(db, "SELECT count(*) FROM temp.pairs")? - line.added, "supplied-pairs");
    for name in ["pairs", "pack_kinds", "own_kinds"] {
        run(db, &format!("DROP TABLE temp.{name}"))?;
    }
    Ok(line)
}

/// Replace the supplied rows of `related` in the database `lime` with the rows of `supplied`. The new rows are the
/// target of a merge in memory, and the old table is its source. Then the result replaces the old table in one
/// transaction. The other tables do not change.
///
/// The merge needs most of the time, and other processes can write during it. If one of them changed `related`, the
/// merge starts again. The third merge is in the transaction.
///
/// An older table gives the error `pairs::OLDER`, and nothing changes. Only tables with a number have an age.
///
/// `lime` is true for a database of LIME. The function then writes the list of the supplied rows also if there is no
/// other work, because a user of LIME can edit a pair after this call.
pub fn update_related(path: &str, supplied: &str, lime: bool) -> Result<Option<Line>> {
    for _ in 0..2 {
        match replace_pairs(path, supplied, lime, false) {
            Err(5) => {}
            result => return result,
        }
    }
    replace_pairs(path, supplied, lime, true)
}

#[derive(Clone, Copy, PartialEq)]
enum Work {
    Nothing,
    /// The table has the correct rows. Only the list of the supplied rows, or a mark of a deletion, is missing.
    List,
    Rows,
}

/// At least 19 of 20 new rows are in the old table with the same number, words, and `basescore`.
fn equal_rows(db: &Connection) -> Result<bool> {
    let equal = "SELECT count(*) FROM main.related AS n JOIN pack.related AS o ON o._id=n._id AND o.pword=n.pword AND o.cword=n.cword AND o.basescore=n.basescore";
    count(db, &format!("SELECT ({equal})*20>=(SELECT count(*) FROM main.related)*19")).map(|equal| equal != 0)
}

/// Return error 5 if another process changed `related` during the merge.
fn replace_pairs(path: &str, supplied: &str, lime: bool, locked: bool) -> Result<Option<Line>> {
    tell(Phase::Tables, 0, 1)?;
    let mut db = Connection::create(":memory:")?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    db.watch();
    run(&db, "CREATE TABLE main.related(_id INTEGER PRIMARY KEY, pword, cword, score INTEGER, basescore INTEGER)")?;
    attach(&db, "new", supplied)?;
    let Some([_, base]) = common::pair_scores(&db, "new")? else { return Ok(None) };
    run(
        &db,
        &format!(
            "INSERT INTO main.related(pword,cword,score,basescore) SELECT pword,cword,0,CASE WHEN typeof({base})='integer' THEN {base} ELSE 0 END
            FROM new.related WHERE typeof(pword)='text' AND typeof(cword)='text' AND pword<>'' AND cword<>'' ORDER BY _id"
        ),
    )?;
    run(&db, "CREATE INDEX main.pair ON related(pword,cword)")?;
    let mut own = Base::all(&db, "main")?;
    own.take_number(&db, "new")?;
    run(&db, "DETACH DATABASE new")?;
    attach(&db, "live", path)?;
    common::erase_deleted(&mut db)?;
    let known = common::pair_scores(&db, "live")?.is_some_and(|names| names == ["score", "basescore"]);
    if !known || !has(&db, "live", "related", &["_id"])? || !filled(&db, "main", "related")? {
        return Ok(None);
    }
    // The merge reads a copy. A long read of the live database would stop the learning and then the keys.
    attach(&db, "pack", ":memory:")?;
    run(&db, "CREATE TABLE pack.related(_id INTEGER PRIMARY KEY, pword, cword, score, basescore)")?;
    let mut line = Line::new("related", Outcome::Replaced);
    let mut prepare = |db: &mut Connection, own: &mut Base| -> Result<Work> {
        run(db, "INSERT INTO pack.related SELECT _id,pword,cword,score,basescore FROM live.related")?;
        run(db, "CREATE INDEX pack.copy ON related(pword,cword)")?;
        let mut pack = Base::find(db, "live", Some(own))?;
        if own.is_older(&pack) {
            return Err(pairs::OLDER);
        }
        pack.exact = lime;
        let unknown = pack.prefer(db, "pack", own)?;
        let listed = own.is_in(db, "live")?;
        // A database that started from this supplied file has only the number of the rows.
        let started = own.is_numbered(db, "live")? && equal_rows(db)?;
        if started && lime {
            pack.use_list_of(own);
        }
        // Then its edits have the new scale. A second number would move them.
        let current = started || pack.is_from(own);
        let mut changes = pack.changes(db, own, started)?;
        for id in &changes.deleted {
            run(db, &format!("DELETE FROM main.related WHERE _id={id}"))?;
        }
        // The new rows have no marks.
        let mut merged = merge_related(db, &pack, own, &[])?;
        merged.leave(unknown, UNKNOWN);
        let marked = if current {
            own.keep_marks(&pack, &mut changes)
        } else {
            changes.mark(own);
            true
        };
        (line.left, line.notes) = (merged.left, merged.notes);
        line.note(changes.deleted.len() as i32, "deleted-pairs");
        line.note(changes.placed.len() as i32, "placed-pairs");
        for (first, second, value) in changes.placed {
            let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
            db.query(
                c"UPDATE main.related SET basescore=CAST(? AS INTEGER) WHERE pword=? AND cword=?",
                &[&wide(&value.to_string()), &wide(&first), &wide(&second)],
            )?
            .finish()?;
        }
        let pairs = |schema: &str| format!("SELECT pword,cword FROM {schema}.related");
        line.added = count(db, &format!("SELECT count(*) FROM ({} EXCEPT {})", pairs("main"), pairs("pack")))?;
        let rows = |schema: &str| format!("SELECT _id,pword,cword,score,basescore FROM {schema}.related");
        let other = |a: &str, b: &str| count(db, &format!("SELECT count(*) FROM ({} EXCEPT {})", rows(a), rows(b)));
        // Without a list, the number of supplied rows is sufficient while the user edited none of them.
        let equal = other("main", "pack")? + other("pack", "main")? == 0;
        if equal && current {
            line.outcome = Outcome::Merged;
            return Ok(if lime && (marked || !listed) { Work::List } else { Work::Nothing });
        }
        line.changed = count(
            db,
            "SELECT count(*) FROM main.related AS n WHERE EXISTS(SELECT 1 FROM pack.related AS o WHERE o.pword=n.pword AND o.cword=n.cword)
            AND NOT EXISTS(SELECT 1 FROM pack.related AS o WHERE o.pword=n.pword AND o.cword=n.cword
                AND coalesce(o.score,0)=n.score AND coalesce(o.basescore,0)=n.basescore)",
        )?;
        Ok(Work::Rows)
    };
    let mut work = if locked { Work::Rows } else { prepare(&mut db, &mut own)? };
    if work == Work::Nothing {
        tell(Phase::Tables, 1, 1)?;
        return Ok(Some(line));
    }
    #[cfg(test)]
    crate::renew::tests::step("pairs");
    db.write(|db| {
        if locked {
            work = prepare(db, &mut own)?;
        }
        if work == Work::Nothing {
            return Ok(());
        }
        let same = "SELECT (SELECT count(*) FROM pack.related)=(SELECT count(*) FROM live.related) AND NOT EXISTS(
            SELECT 1 FROM live.related AS l LEFT JOIN pack.related AS p ON p._id=l._id WHERE p._id IS NULL
            OR p.pword IS NOT l.pword OR p.cword IS NOT l.cword OR p.score IS NOT l.score OR p.basescore IS NOT l.basescore)";
        if !locked && count(db, same)? == 0 {
            return Err(5);
        }
        if work == Work::List {
            return own.write(db, "live");
        }
        let rows = |schema: &str| format!("SELECT _id,pword,cword,score,basescore FROM {schema}.related");
        common::save_marks(db, ("live", "related"), "temp.marks", ["pword", "cword"])?;
        run(db, "DELETE FROM live.related")?;
        run(db, &format!("INSERT INTO live.related(_id,pword,cword,score,basescore) {} ORDER BY _id", rows("main")))?;
        // `main` of this connection is in memory, so the rows go into a table there first.
        if common::exists(db, "temp", "marks")? {
            common::apply_marks_in(db, "temp.marks", "live", "related", ["pword", "cword"])?;
        }
        own.write(db, "live")
    })?;
    tell(Phase::Tables, 1, 1)?;
    Ok(Some(line))
}

/// The table of LIME, without its reference to `emoji_data`. LIME 7 does not need that table.
const EMOJI_USER: &str = "CREATE TABLE IF NOT EXISTS main.emoji_user(value TEXT PRIMARY KEY,last_used INTEGER,use_count INTEGER NOT NULL DEFAULT 0)";

/// Merge the use of English words and emoji. The use of an emoji stays, also if `emoji_data` does not have the emoji or does
/// not exist. LIME leaves an unknown emoji out of its lists, and a later version can know it.
fn merge_use(db: &Connection, lines: &mut Lines) -> Result<()> {
    let word = "typeof(word)='text' AND word<>'' AND typeof(score)='integer' AND score>0";
    let emoji = "typeof(value)='text' AND value<>'' AND typeof(use_count)='integer' AND use_count>0";
    let time = |name: &str| format!("CASE WHEN typeof({name})='integer' THEN {name} END");
    let time = [time("last_used"), time("excluded.last_used")];
    for (table, columns, rule, used, sql) in [
        (
            "dictionary",
            ["word", "basescore", "score"],
            word.to_string(),
            "score",
            "INSERT INTO main.dictionary(word,basescore,score)
            SELECT word,CASE WHEN typeof(basescore)='integer' THEN basescore ELSE 0 END,score FROM pack.dictionary WHERE {rule}
            ON CONFLICT(word) DO UPDATE SET score=excluded.score WHERE excluded.score>score"
                .to_string(),
        ),
        (
            "emoji_user",
            ["value", "last_used", "use_count"],
            emoji.to_string(),
            "use_count",
            format!(
                "INSERT INTO main.emoji_user(value,last_used,use_count) SELECT value,{0},use_count FROM pack.emoji_user WHERE {{rule}}
                ON CONFLICT(value) DO UPDATE SET last_used=nullif(max(coalesce(last_used,0),coalesce({1},0)),0),
                use_count=max(use_count,excluded.use_count)
                WHERE excluded.use_count>use_count OR coalesce({1},0)>coalesce(last_used,0)",
                time[0], time[1]
            ),
        ),
    ] {
        if !filled(db, "pack", table)? {
            continue;
        }
        // LIME makes this table at the first use of an emoji.
        if table == "emoji_user" && !exists(db, "main", table)? {
            run(db, EMOJI_USER)?;
        }
        let mut line = Line::new(table, Outcome::Merged);
        if !has(db, "pack", table, &columns)? || !has(db, "main", table, &columns)? {
            line.outcome = Outcome::Failed;
            lines.push(line);
            continue;
        }
        let rows = || count(db, &format!("SELECT count(*) FROM main.{table}"));
        let before = rows()?;
        let all = changed(db, &sql.replace("{rule}", &rule))?;
        line.added = rows()? - before;
        line.changed = all - line.added;
        let left = format!("SELECT count(*) FROM pack.{table} WHERE {used} IS NOT NULL AND {used}<>0 AND NOT ({rule})");
        line.leave(count(db, &left)?, "not-usable");
        if count(db, &format!("SELECT count(*) FROM pack.{table} WHERE {used}<>0"))? != 0 {
            lines.push(line);
        }
    }
    Ok(())
}

/// Merge a DIME package into the database of LIME, in one transaction. The rows of the model stay. The learning must be
/// converted before.
pub fn merge_into_lime(db: &mut Connection, pack: &str) -> Result<Lines> {
    merge_package(db, pack, None)
}

/// The same for a package of LIME, so that two devices have the learning of both. `learned` is the learning of the package.
pub fn join_lime(db: &mut Connection, pack: &str, learned: &Learned) -> Result<Lines> {
    merge_package(db, pack, Some(learned))
}

fn merge_package(db: &mut Connection, pack: &str, learned: Option<&Learned>) -> Result<Lines> {
    tell(Phase::Learning, 0, 1)?;
    let model = learned.and_then(|learned| learned.model.as_deref());
    let lines = with_package(db, pack, model, |db| {
        let mut lines = Vec::new();
        let changed = crate::sync_state::changes(db, |db| {
            let (first, target) = match learned {
                Some(learned) => (merge_learning(db, learned)?, Target::BothLime),
                None => (merge_model(db, "pack")?, Target::Lime),
            };
            lines.push(first);
            #[cfg(test)]
            tests::step("model");
            let before = Learning::read(db)?;
            lines.extend(merge_tables(db, target)?);
            if model.is_some() {
                unknown_tables(db, "model", &mut lines)?;
            }
            converter::merge_places(db, &before, "pack")?;
            converter::State::after_merge(&before, db)
        })?;
        if changed { crate::learn::changed(db)? } else { crate::learn::merged(db)? }
        Ok(lines)
    })?;
    tell(Phase::Tables, TABLES.len() as u64 + 1, TABLES.len() as u64 + 1)?;
    Ok(lines)
}

/// Run one transaction with the attached package and its learning file. They are not attached after it, also after an error.
fn with_package<T>(db: &mut Connection, pack: &str, model: Option<&str>, work: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    attach(db, "pack", pack)?;
    let mut value = None;
    let result = model.map_or(Ok(()), |path| attach(db, "model", path)).and_then(|()| {
        db.write(|db| {
            value = Some(work(db)?);
            Ok(())
        })
    });
    if model.is_some() {
        let _ = db.execute(c"DETACH DATABASE model", &[]);
    }
    let detached = db.execute(c"DETACH DATABASE pack", &[]);
    result?;
    detached?;
    value.ok_or(1)
}

#[cfg(test)]
mod tests;
