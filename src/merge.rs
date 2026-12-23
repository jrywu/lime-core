//! The merge of a backup of the other product. DIME and LIME have different tables, so a full copy
//! would delete data. All rules use names, codes, and words, never `_id`. Two exceptions find the
//! supplied rows of `related`.
//!
//! A merge takes the larger value and never a sum. Thus a second merge of a package changes nothing.
use crate::common::{self, LIME_DAYI, TABLES, count, exists, filled, run};
use crate::converter::{self, Learning};
use crate::sqlite::{Connection, Result};
use std::ffi::CString;

/// The product that owns the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Dime,
    /// LIME fills its words and emoji before the merge.
    Lime,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// The target had no rows. It has the table of the package now.
    Added,
    Merged,
    /// The target keeps its table without a change.
    Kept,
    /// The package has learning for a table that the target does not have.
    Missing,
}

/// The table, the result, and a detail. The detail `unused` means that DIME only keeps the table.
pub type Lines = Vec<(String, Outcome, String)>;

const COLUMNS: [&str; 6] = ["code", "code3r", "word", "related", "score", "basescore"];
const INFO: [&str; 8] = ["code", "title", "desc", "keyboard", "disable", "selkey", "endkey", "spacestyle"];
/// The supplied rows of `related` have the numbers from 1 to this value in each released LIME.
const OLD_PAIRS: i32 = 64_326;

/// Attach the database of the package. A transaction cannot do this.
pub fn attach(db: &Connection, name: &str, path: &str) -> Result<()> {
    let path: Vec<_> = path.encode_utf16().collect();
    let sql = CString::new(format!("ATTACH DATABASE ? AS {name}")).map_err(|_| 1)?;
    db.execute(&sql, &[&path])
}

/// The columns that both tables have, as a list for SQL.
fn shared(db: &Connection, from: &str, to: &str, wanted: &[&str]) -> Result<String> {
    let source = common::columns(db, "pack", from, wanted)?;
    Ok(common::columns(db, "main", to, &source)?.join(","))
}

/// The value of an `im` row, or an empty text.
fn info(db: &Connection, schema: &str, table: &str, title: &str) -> Result<String> {
    if !exists(db, schema, "im")? {
        return Ok(String::new());
    }
    let sql = format!("SELECT coalesce(desc,'') FROM {schema}.im WHERE code='{table}' AND title='{title}'");
    let sql = CString::new(sql).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    Ok(if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() })
}

/// Take the learned rows and the phrases of the user from `ngram` in the attached database `from`. The
/// caller owns the transaction.
pub fn merge_model(db: &Connection, from: &str) -> Result<()> {
    run(
        db,
        &format!(
            "INSERT INTO main.ngram(context,word,userscore)
            SELECT context,word,min(userscore,1000000) FROM {from}.ngram WHERE userscore>0
            ON CONFLICT(context,word) DO UPDATE SET userscore=max(userscore,excluded.userscore)"
        ),
    )?;
    // The phrases of the package follow the phrases of the target.
    let last = count(db, "SELECT coalesce(max(customorder),0) FROM main.ngram WHERE customorder IS NOT NULL")?;
    run(
        db,
        &format!(
            "INSERT INTO main.ngram(context,word,customorder)
            SELECT context,word,{last}+row_number() OVER (ORDER BY customorder,context,word) FROM {from}.ngram AS p
            WHERE customorder IS NOT NULL AND NOT EXISTS(SELECT 1 FROM main.ngram AS t
                WHERE t.context=p.context AND t.word=p.word AND t.customorder IS NOT NULL)
            ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder"
        ),
    )
}

/// The learning of a LIME package: the rows of its model file, or the converted rows of its tables.
pub struct Learned {
    pub rows: Option<Learning>,
    /// The model file of the package.
    pub model: Option<String>,
}

impl Learned {
    /// `lime` is the database of the package, and `model` is its learning file.
    pub fn read(lime: &Connection, model: Option<&str>) -> Result<Self> {
        let mut rows = None;
        let same = match model {
            Some(path) => converter::converted(lime, &Connection::open(path, true)?)?,
            None => false,
        };
        if !same {
            rows = Some(Learning::read(lime)?);
        }
        Ok(Self { rows, model: model.map(str::to_string) })
    }
}

/// Merge the tables of the attached database `pack` into `main`. The caller owns the transaction.
/// `supplied` is the name of an attached database with the supplied `scj` file, if it is known.
pub fn merge_tables(db: &mut Connection, target: Target, supplied: bool) -> Result<Lines> {
    let mut lines = Vec::new();
    for table in TABLES {
        let (from, to) = match (target, table) {
            // DIME builds its Dayi table from the Windows file and keeps the LIME table next to it.
            (Target::Dime, "dayi") => ("dayi", LIME_DAYI),
            (Target::Lime, "dayi") => (LIME_DAYI, "dayi"),
            _ => (table, table),
        };
        let outcome = match merge_table(db, from, to, supplied)? {
            None if filled(db, "main", to)? => Outcome::Kept,
            None => continue,
            Some(outcome) => outcome,
        };
        let unused = target == Target::Dime && table != "cj";
        lines.push((to.to_string(), outcome, if unused { "unused" } else { "" }.to_string()));
    }
    // The other Dayi table gives its scores only. A code without a row stays in the LIME table.
    if learned(db, "dayi", None)? != 0 {
        if filled(db, "main", "dayi")? {
            raise(db, "dayi")?;
        } else if target == Target::Lime {
            lines.push(("dayi".to_string(), Outcome::Missing, String::new()));
        }
    }
    if exists(db, "pack", "related")? {
        merge_related(db)?;
        lines.push(("related".to_string(), Outcome::Merged, String::new()));
    }
    merge_use(db, target)?;
    db.execute(c"DROP TABLE IF EXISTS temp.learned", &[])?;
    Ok(lines)
}

/// Return None if the package has no rows for this table.
fn merge_table(db: &mut Connection, from: &str, to: &str, supplied: bool) -> Result<Option<Outcome>> {
    // The Windows table never goes to LIME, also not from a package that has it under a wrong name.
    if !filled(db, "pack", from)? || info(db, "pack", from, "version")?.starts_with(crate::dayi::VERSION_PREFIX) {
        return Ok(None);
    }
    let outcome = if !filled(db, "main", to)? {
        add_table(db, from, to)?;
        Outcome::Added
    } else if from == "scj" {
        if !supplied || !merge_scj(db)? {
            return Ok(Some(Outcome::Kept));
        }
        Outcome::Merged
    } else {
        learned(db, from, None)?;
        raise(db, to)?;
        add_rows(db, from, to)?;
        Outcome::Merged
    };
    // The old copy of learned rows. Its counts can be old, so a copy in the target has priority.
    let (from, to) = (format!("{from}_user"), format!("{to}_user"));
    if exists(db, "pack", &from)? && !exists(db, "main", &to)? {
        run(db, &format!("CREATE TABLE main.[{to}] AS SELECT * FROM pack.[{from}]"))?;
    }
    Ok(Some(outcome))
}

/// Copy a complete table with its `im` rows.
fn add_table(db: &Connection, from: &str, to: &str) -> Result<()> {
    run(
        db,
        &format!(
            "CREATE TABLE IF NOT EXISTS main.[{to}](_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, code3r text,
            word text, related text, score integer, basescore integer)"
        ),
    )?;
    let columns = shared(db, from, to, &COLUMNS)?;
    run(db, &format!("INSERT INTO main.[{to}]({columns}) SELECT {columns} FROM pack.[{from}] ORDER BY _id"))?;
    if to == LIME_DAYI {
        db.execute(c"CREATE INDEX IF NOT EXISTS main.lime_dayi_idx_code ON lime_dayi(code)", &[])?;
    }
    if exists(db, "pack", "im")? {
        // The code of the row is the name of the table.
        let columns = shared(db, "im", "im", &INFO[1..])?;
        run(db, &format!("DELETE FROM main.im WHERE code='{to}'"))?;
        run(
            db,
            &format!(
                "INSERT INTO main.im(code,{columns}) SELECT '{to}',{columns} FROM pack.im WHERE code='{from}' ORDER BY _id"
            ),
        )?;
    }
    Ok(())
}

/// Put the learned rows of a table into `temp.learned`: one row for each code and word, with the largest
/// score. `supplied` gives an expression for the score of the supplied row. Return the number of rows.
fn learned(db: &Connection, from: &str, supplied: Option<&str>) -> Result<i32> {
    db.execute(c"DROP TABLE IF EXISTS temp.learned", &[])?;
    db.execute(
        c"CREATE TEMP TABLE learned(code, word, score INTEGER, row INTEGER, PRIMARY KEY(code,word)) WITHOUT ROWID",
        &[],
    )?;
    if common::columns(db, "pack", from, &["code", "word", "score"])?.len() < 3 {
        return Ok(0);
    }
    let rule = supplied.map_or("score>0".to_string(), |s| format!("score IS NOT {s}"));
    run(
        db,
        &format!(
            "INSERT INTO temp.learned SELECT code,word,max(score),_id FROM pack.[{from}] AS p
            WHERE typeof(score)='integer' AND code IS NOT NULL AND word<>'' AND {rule} GROUP BY code,word"
        ),
    )?;
    count(db, "SELECT count(*) FROM temp.learned")
}

const SAME: &str = "l.code=t.code AND l.word=t.word";

fn raise(db: &Connection, to: &str) -> Result<()> {
    run(
        db,
        &format!(
            "UPDATE main.[{to}] AS t SET score=(SELECT l.score FROM temp.learned AS l WHERE {SAME})
            WHERE EXISTS(SELECT 1 FROM temp.learned AS l WHERE {SAME} AND l.score>coalesce(t.score,0))"
        ),
    )
}

/// Add the learned rows without a row in the target. They are rows of the user.
fn add_rows(db: &Connection, from: &str, to: &str) -> Result<()> {
    let columns = shared(db, from, to, &COLUMNS)?;
    run(
        db,
        &format!(
            "INSERT INTO main.[{to}]({columns}) SELECT {columns} FROM pack.[{from}] WHERE _id IN (
            SELECT l.row FROM temp.learned AS l WHERE NOT EXISTS(SELECT 1 FROM main.[{to}] AS t WHERE {SAME})) ORDER BY _id"
        ),
    )
}

/// All rows of `scj` have supplied scores, and a pick can lower other rows. Thus only a difference from the
/// supplied file is learning. Return false if the three versions are not the same.
fn merge_scj(db: &Connection) -> Result<bool> {
    let table = if filled(db, "supplied", "scj")? { "scj" } else { "custom" };
    let version = info(db, "supplied", "scj", "version")?;
    let same = |schema: &str| -> Result<bool> { Ok(info(db, schema, "scj", "version")? == version) };
    if version.is_empty() || !filled(db, "supplied", table)? || !same("main")? || !same("pack")? {
        return Ok(false);
    }
    db.execute(c"DROP TABLE IF EXISTS temp.original", &[])?;
    db.execute(
        c"CREATE TEMP TABLE original(code, word, score INTEGER, PRIMARY KEY(code,word)) WITHOUT ROWID",
        &[],
    )?;
    run(
        db,
        &format!(
            "INSERT INTO temp.original SELECT code,word,max(score) FROM supplied.[{table}]
            WHERE code IS NOT NULL AND word IS NOT NULL GROUP BY code,word"
        ),
    )?;
    let original =
        |row: &str| format!("(SELECT o.score FROM temp.original AS o WHERE o.code={row}.code AND o.word={row}.word)");
    learned(db, "scj", Some(&original("p")))?;
    let original = original("t");
    run(
        db,
        &format!(
            "UPDATE main.scj AS t SET score=(SELECT CASE WHEN t.score IS {original} THEN l.score
                ELSE max(l.score,coalesce(t.score,0)) END FROM temp.learned AS l WHERE {SAME})
            WHERE EXISTS(SELECT 1 FROM temp.learned AS l WHERE {SAME})"
        ),
    )?;
    add_rows(db, "scj", "scj")?;
    db.execute(c"DROP TABLE temp.original", &[])?;
    Ok(true)
}

/// Merge the pairs. A supplied pair of LIME without a score stays out, also if the user changed its
/// `basescore`, because the supplied values of LIME are not known.
fn merge_related(db: &Connection) -> Result<()> {
    if common::columns(db, "pack", "related", &["pword", "cword", "score", "basescore"])?.len() < 4 {
        return Ok(());
    }
    db.execute(c"DROP TABLE IF EXISTS temp.pairs", &[])?;
    db.execute(
        c"CREATE TEMP TABLE pairs(pword, cword, score INTEGER, base INTEGER, row INTEGER, PRIMARY KEY(pword,cword)) WITHOUT ROWID",
        &[],
    )?;
    // The row with the largest score also gives `basescore`.
    db.execute(
        c"INSERT INTO temp.pairs SELECT pword,cword,max(score),basescore,max(_id) FROM (
            SELECT pword,cword,CASE WHEN typeof(score)='integer' THEN max(score,0) ELSE 0 END AS score,basescore,_id
            FROM pack.related WHERE pword<>'' AND cword<>'') GROUP BY pword,cword",
        &[],
    )?;
    db.execute(
        c"UPDATE main.related AS t SET score=(SELECT p.score FROM temp.pairs AS p WHERE p.pword=t.pword AND p.cword=t.cword)
        WHERE EXISTS(SELECT 1 FROM temp.pairs AS p WHERE p.pword=t.pword AND p.cword=t.cword AND p.score>coalesce(t.score,0))",
        &[],
    )?;
    db.execute(
        c"DELETE FROM temp.pairs WHERE EXISTS(SELECT 1 FROM main.related AS t WHERE t.pword=pairs.pword AND t.cword=pairs.cword)",
        &[],
    )?;
    // The supplied rows are the first ones. LIME changes `basescore` for a pair of the user, not `score`.
    let last = common::related_rows(db, "pack")?.unwrap_or(OLD_PAIRS);
    run(
        db,
        &format!(
            "INSERT INTO main.related(pword,cword,score,basescore) SELECT pword,cword,score,coalesce(base,0)
            FROM temp.pairs WHERE score>0 OR row>{last} ORDER BY row"
        ),
    )?;
    db.execute(c"DROP TABLE temp.pairs", &[])
}

/// Merge the use of English words and emoji.
fn merge_use(db: &Connection, target: Target) -> Result<()> {
    if exists(db, "pack", "dictionary")? && exists(db, "main", "dictionary")? {
        db.execute(
            c"INSERT INTO main.dictionary(word,basescore,score) SELECT word,basescore,score FROM pack.dictionary
            WHERE score>0 AND word<>'' ON CONFLICT(word) DO UPDATE SET score=max(score,excluded.score)",
            &[],
        )?;
    }
    if exists(db, "pack", "emoji_user")? && exists(db, "main", "emoji_user")? {
        // LIME shows the use only for an emoji that it has. DIME has no emoji and keeps the rows for LIME.
        let known = if target == Target::Lime { "AND value IN (SELECT value FROM main.emoji_data)" } else { "" };
        run(
            db,
            &format!(
                "INSERT INTO main.emoji_user(value,last_used,use_count) SELECT value,last_used,use_count FROM pack.emoji_user
                WHERE use_count>0 AND value<>'' {known} ON CONFLICT(value) DO UPDATE SET
                last_used=nullif(max(coalesce(last_used,0),coalesce(excluded.last_used,0)),0),
                use_count=max(use_count,excluded.use_count)"
            ),
        )?;
    }
    Ok(())
}

/// Merge a DIME package into the two files of LIME. A stop between the files repeats the work, and the
/// larger value makes that safe. `pack` is the checked database of the package.
#[cfg_attr(not(test), allow(dead_code))]
pub fn merge_into_lime(lime: &mut Connection, model: &mut Connection, pack: &str, scj: Option<&str>) -> Result<Lines> {
    attach(model, "pack", pack)?;
    model.write(|db| merge_model(db, "pack"))?;
    #[cfg(test)]
    tests::step("model");
    attach(lime, "pack", pack)?;
    if let Some(path) = scj {
        attach(lime, "supplied", path)?;
    }
    let mut lines = Vec::new();
    lime.write(|db| {
        lines = merge_tables(db, Target::Lime, scj.is_some())?;
        Ok(())
    })?;
    // A failure leaves the names attached until the host closes the connection.
    model.execute(c"DETACH DATABASE pack", &[])?;
    lime.execute(c"DETACH DATABASE pack", &[])?;
    if scj.is_some() {
        lime.execute(c"DETACH DATABASE supplied", &[])?;
    }
    Ok(lines)
}

#[cfg(test)]
mod tests;
