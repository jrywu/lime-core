//! The supplied score of a row shows if the user changed it. Most supplied tables have the score 0. For
//! the others, a list in the database has the changed rows with their supplied score.
//!
//! `lime_score_base` has one row for each changed pair of code and word. Its score is NULL for a new row.
//! `lime_score_mark` has the name of each table with a complete list. A table without a mark has no known
//! list, for example after a restore of an old backup.
use crate::common::{self, count, exists, run};
use crate::sqlite::{Connection, Result};
use flate2::read::DeflateDecoder;
use sha2::{Digest, Sha256};
use std::io::Read;

/// The scores of `scj.limedb`. scripts/build_scj_scores.py explains the format.
const SCJ: &[u8] = include_bytes!("scj_scores.bin");
const SCJ_LOWEST: i32 = 358;
const SCJ_ROWS: i32 = 77_295;

/// What is known about the supplied scores of a table
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Known {
    /// Each supplied score is 0.
    Zero,
    /// A temporary table has them.
    Listed,
    /// Each row has a score, and the supplied file is not known.
    Unknown,
}

/// Find the supplied scores of a table and put them into the temporary table `base`.
pub fn find(db: &mut Connection, schema: &str, table: &str, base: &str) -> Result<Known> {
    run(db, &format!("DROP TABLE IF EXISTS temp.{base}"))?;
    run(db, &format!("CREATE TEMP TABLE {base}(code, word, score, PRIMARY KEY(code,word)) WITHOUT ROWID"))?;
    // The built-in scores have priority. Released LIME does not write the list, so a list can have gaps.
    if built_in(db, schema, table, base)? {
        return Ok(Known::Listed);
    }
    if marked(db, schema, table)? {
        let list = format!("{schema}.lime_score_base AS b WHERE b.tbl='{table}'");
        run(
            db,
            &format!(
                "INSERT INTO temp.{base} SELECT code,word,max(coalesce(score,0)) FROM {schema}.[{table}] AS t
                WHERE code IS NOT NULL AND word IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM {list} AND b.code=t.code AND b.word=t.word) GROUP BY code,word"
            ),
        )?;
        run(db, &format!("INSERT OR IGNORE INTO temp.{base} SELECT code,word,score FROM {list} AND b.score IS NOT NULL"))?;
        return Ok(Known::Listed);
    }
    if !table.ends_with("scj") {
        return Ok(Known::Zero);
    }
    // The older download `scj.zip` has no version, and all its scores are 0.
    let info = |title: &str| super::info(db, schema, table, title);
    let zeros = format!("SELECT 2*total(coalesce(score,0)=0)>count(*) FROM {schema}.[{table}]");
    let old = info("source")? == "scj" && info("version")?.is_empty() && count(db, &zeros)? != 0;
    Ok(if old { Known::Zero } else { Known::Unknown })
}

fn marked(db: &Connection, schema: &str, table: &str) -> Result<bool> {
    let complete = common::columns(db, schema, "lime_score_base", &["tbl", "code", "word", "score"])?.len() == 4
        && !common::columns(db, schema, "lime_score_mark", &["tbl"])?.is_empty();
    Ok(complete && count(db, &format!("SELECT count(*) FROM {schema}.lime_score_mark WHERE tbl='{table}'"))? != 0)
}

/// Compare the first rows with `scj.limedb`. Rows of the user follow them.
fn built_in(db: &mut Connection, schema: &str, table: &str, base: &str) -> Result<bool> {
    if count(db, &format!("SELECT count(*) FROM {schema}.[{table}]"))? < SCJ_ROWS {
        return Ok(false);
    }
    run(db, "DROP TABLE IF EXISTS temp.first")?;
    run(db, &format!("CREATE TEMP TABLE first AS SELECT code,word FROM {schema}.[{table}] ORDER BY _id LIMIT {SCJ_ROWS}"))?;
    let (hash, data) = SCJ.split_at(32);
    let mut pairs = Vec::new();
    let mut found = Sha256::new();
    {
        let mut stmt = db.once(c"SELECT coalesce(code,''),coalesce(word,'') FROM temp.first ORDER BY code,word")?;
        while stmt.next()? {
            let pair = (stmt.text(0)?, stmt.text(1)?);
            for text in [&pair.0, &pair.1] {
                found.update(text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()).collect::<Vec<_>>());
            }
            pairs.push(pair);
        }
    }
    run(db, "DROP TABLE temp.first")?;
    if found.finalize()[..] != *hash {
        return Ok(false);
    }
    let mut scores = Vec::new();
    DeflateDecoder::new(data).read_to_end(&mut scores).map_err(|_| 1)?;
    let sql = std::ffi::CString::new(format!("INSERT INTO temp.{base} VALUES(?,?,CAST(? AS INTEGER))")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    for ((code, word), score) in pairs.iter().zip(scores) {
        let score: Vec<_> = (SCJ_LOWEST + i32::from(score)).to_string().encode_utf16().collect();
        stmt.again(&[code, word, &score])?;
    }
    Ok(true)
}

/// The supplied score of the row `row`, or NULL
pub fn of(base: &str, row: &str) -> String {
    format!("(SELECT b.score FROM temp.{base} AS b WHERE b.code={row}.code AND b.word={row}.word)")
}

/// Write the list of a table again, or delete an old list if the supplied scores are not known.
pub fn write(db: &Connection, table: &str, base: Option<&str>) -> Result<()> {
    if base.is_none() && !exists(db, "main", "lime_score_mark")? {
        return Ok(());
    }
    run(
        db,
        "CREATE TABLE IF NOT EXISTS main.lime_score_base(tbl TEXT NOT NULL, code TEXT NOT NULL, word TEXT NOT NULL,
        score INTEGER, PRIMARY KEY(tbl,code,word)) WITHOUT ROWID",
    )?;
    run(db, "CREATE TABLE IF NOT EXISTS main.lime_score_mark(tbl TEXT PRIMARY KEY)")?;
    run(db, &format!("DELETE FROM main.lime_score_base WHERE tbl='{table}'"))?;
    run(db, &format!("DELETE FROM main.lime_score_mark WHERE tbl='{table}'"))?;
    if let Some(base) = base {
        let old = of(base, "t");
        run(
            db,
            &format!(
                "INSERT OR IGNORE INTO main.lime_score_base SELECT '{table}',code,word,{old} FROM main.[{table}] AS t
                WHERE code IS NOT NULL AND word IS NOT NULL AND coalesce(score,0) IS NOT {old}"
            ),
        )?;
        run(db, &format!("INSERT INTO main.lime_score_mark VALUES('{table}')"))?;
    }
    Ok(())
}
