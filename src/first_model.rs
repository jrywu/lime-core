//! The supplied database as the source of the first model.
//!
//! After an update from LIME 6, `lime_model_renew` needs some time to bring the model into the live `lime.db`. During this time, the
//! sessions read the model from the supplied file and the data of the user from the live file. Both have the same model, so each
//! list is the same as after the work.
//!
//! `metadata` of the live file has the number of the model and the path of the supplied file, because the work and a session can be in two
//! processes. The entry exists only while the first model is incomplete. The path can contain the name of a user, so no package and no
//! restored file has it, and no message shows it. A session trusts no entry: it checks the file before it uses it.
use crate::common::{self, exists, run};
use crate::converter;
use crate::pairs;
use crate::renew;
use crate::sqlite::{Connection, Result};
use std::ffi::CString;
use std::path::Path;

/// The key in `metadata`. The value is the number of the model, a space, and the path.
const KEY: &str = "model_file";
/// The name of the attached file in a session
#[cfg(feature = "continuous")]
const NAME: &str = "supplied";

/// The live file has no complete first model yet.
pub fn wanted(db: &Connection) -> Result<bool> {
    Ok(exists(db, "main", "ngram")? && common::ngram_schema(db)? != 0 && common::ngram_data(db)? == 0)
}

/// Tell the sessions the file before the work starts. Without a table for the model, the live file gets an empty one. Nothing
/// changes if the live file has a complete model or if the supplied file has none.
///
/// The user can have deleted supplied pairs in LIME 6. The decisions about them come in the same transaction, so no session and no
/// package shows such a pair. The caller calls `Deleted::keep` first.
pub fn tell(db: &mut Connection, path: &str) -> Result<()> {
    let path = std::path::absolute(path).ok().and_then(|path| path.to_str().map(String::from)).ok_or(14)?;
    let supplied = match Connection::open(&path, true) {
        Ok(supplied) if renew::has_model(&supplied, "main") == Ok(true) => supplied,
        _ => return Ok(()),
    };
    let number = common::ngram_data(&supplied)?;
    let new = !exists(db, "main", "ngram")? && renew::accepts_model(db)?;
    if number < 1 || !new && !wanted(db)? {
        return Ok(());
    }
    let entry: Vec<_> = format!("{number} {path}").encode_utf16().collect();
    // A damaged page gives an error here. The checks of the caller find it too, and they have a better message.
    let deleted = match converter::Deleted::in_model(db, &supplied) {
        Err(11 | 26) => return Ok(()),
        deleted => deleted?,
    };
    db.write(|db| {
        if new {
            common::add_ngram(db)?;
            common::complete(db)?;
        }
        pairs::hide(db, deleted.iter())?;
        db.query(c"INSERT INTO main.metadata(key,value) SELECT 'model_file',?1 WHERE NOT EXISTS(SELECT 1 FROM main.metadata WHERE key='model_file' AND value=?1)
            ON CONFLICT(key) DO UPDATE SET value=excluded.value", &[&entry])?.finish()
    })
}

/// Remove the path. The caller makes sure that SQLite writes zeros over a deleted row.
pub fn forget(db: &Connection) -> Result<()> {
    if exists(db, "main", "metadata")? { run(db, &format!("DELETE FROM main.metadata WHERE key='{KEY}'")) } else { Ok(()) }
}

/// Remove the path if this computer or phone has no such file, for example after a restore of a copy that another program made.
pub fn forget_missing(db: &mut Connection) -> Result<()> {
    forget_if(db, |path| !path.is_file())
}

/// Remove the path if `wanted` is true for it, and write zeros over it.
pub fn forget_if(db: &mut Connection, wanted: impl Fn(&Path) -> bool) -> Result<()> {
    match SuppliedFile::read(db)? {
        Some(source) if wanted(Path::new(&source.path)) => {
            common::erase_deleted(db)?;
            db.write(|db| forget(db))
        }
        _ => Ok(()),
    }
}

/// The entry of a live file
#[derive(Clone, PartialEq)]
pub struct SuppliedFile {
    #[cfg_attr(not(feature = "continuous"), allow(dead_code))]
    number: i32,
    path: String,
}

impl SuppliedFile {
    pub fn read(db: &Connection) -> Result<Option<Self>> {
        if !exists(db, "main", "metadata")? {
            return Ok(None);
        }
        let sql = CString::new(format!("SELECT value FROM main.metadata WHERE key='{KEY}'")).map_err(|_| 1)?;
        let mut stmt = db.once(&sql)?;
        if !stmt.next()? {
            return Ok(None);
        }
        let entry = String::from_utf16_lossy(&stmt.text(0)?);
        Ok(entry.split_once(' ').and_then(|(number, path)| Some(Self { number: number.parse().ok()?, path: path.into() })))
    }
}

/// The code of SQLite for a file that does not open (SQLITE_CANTOPEN)
const NOT_USABLE: i32 = 14;

/// The model of the supplied file has this word, but the live file does not have it yet. If the file is missing, not readable, or another
/// one, the answer is not known, and this is an error. A correction must not guess, because it changes the learning.
pub fn has_word(db: &Connection, word: &[u16]) -> Result<bool> {
    let Some(source) = SuppliedFile::read(db)? else { return Ok(false) };
    let look = || -> Result<bool> {
        let mut supplied = Connection::open(&source.path, true)?;
        if !renew::has_model(&supplied, "main")? || common::ngram_data(&supplied)? != source.number {
            return Err(NOT_USABLE);
        }
        supplied.query(c"SELECT 1 FROM main.ngram WHERE context='' AND word=? AND basescore IS NOT NULL", &[word])?.next()
    };
    // The codes of a damaged file would tell the host that its live file is damaged.
    look().map_err(|error| if matches!(error & 255, 11 | 26) { NOT_USABLE } else { error })
}

#[cfg(feature = "continuous")]
impl SuppliedFile {
    /// Show the model of the supplied file and the data of the user as the table `ngram`, and the index of the supplied file. Return
    /// false if the file is missing, not readable, or another one. The connection then shows nothing of it.
    pub fn show(&self, db: &Connection) -> bool {
        let shown = self.attach(db).and_then(|good| if good { views(db).map(|()| true) } else { Ok(false) }) == Ok(true);
        if !shown {
            let _ = hide(db);
        }
        shown
    }

    fn attach(&self, db: &Connection) -> Result<bool> {
        if !Path::new(&self.path).is_file() {
            return Ok(false);
        }
        // No program changes this file. With `immutable`, SQLite makes no lock and no other file, also in a folder without write
        // permission.
        common::attach(db, NAME, &(common::uri(&self.path) + "?mode=ro&immutable=1"))?;
        Ok(renew::has_model(db, NAME)? && renew::number(db, NAME, "ngram_data")? == self.number)
    }
}

/// The views have the names that each statement of a session uses. The statements that need only the data of the user do not read
/// the second part, because its values are constants.
#[cfg(feature = "continuous")]
fn views(db: &Connection) -> Result<()> {
    let user = "m.userscore<>0 OR m.customorder IS NOT NULL";
    run(db, &format!(
        "CREATE TEMP VIEW ngram AS SELECT m.context AS context,m.word AS word,(SELECT s.basescore FROM {NAME}.ngram AS s
        WHERE s.context=m.context AND s.word=m.word) AS basescore,m.userscore AS userscore,m.customorder AS customorder FROM main.ngram AS m WHERE {user}
        UNION ALL SELECT s.context,s.word,s.basescore,0,NULL FROM {NAME}.ngram AS s WHERE s.basescore IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM main.ngram AS m WHERE m.context=s.context AND m.word=s.word AND ({user}))"
    ))?;
    for table in ["quick", "quick_keys"] {
        if exists(db, NAME, table)? {
            run(db, &format!("CREATE TEMP VIEW {table} AS SELECT * FROM {NAME}.{table}"))?;
        }
    }
    Ok(())
}

/// The connection shows the model of a supplied file.
#[cfg(feature = "continuous")]
pub fn shown(db: &Connection) -> Result<bool> {
    Ok(common::count(db, &format!("SELECT count(*) FROM pragma_database_list WHERE name='{NAME}'"))? != 0)
}

/// Remove the views and close the supplied file.
#[cfg(feature = "continuous")]
pub fn hide(db: &Connection) -> Result<()> {
    for view in ["ngram", "quick", "quick_keys"] {
        run(db, &format!("DROP VIEW IF EXISTS temp.{view}"))?;
    }
    if shown(db)? {
        run(db, &format!("DETACH DATABASE {NAME}"))?;
    }
    Ok(())
}

#[cfg(all(test, feature = "continuous"))]
mod tests;
