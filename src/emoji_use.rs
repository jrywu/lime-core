//! The emoji in `emoji_data` and their use in `emoji_user`, for a host whose only connection is the model. The search in
//! `emoji.rs` opens no database.
use crate::emoji::{Session, Source, bytes};
use crate::model::Model;
use crate::sqlite::Result;

impl Model {
    /// A session for the search, with the rows of `emoji_data`. A table without rows is an error.
    pub(crate) fn emoji_session(&mut self) -> Result<Box<Session>> {
        let mut stmt = self.db.query(
            c"SELECT value,group_name,CAST(round(version*10) AS INTEGER),coalesce(name_en,''),coalesce(name_tw,''),coalesce(tags_en,''),
            coalesce(tags_tw,'') FROM emoji_data ORDER BY sort_order,rowid",
            &[],
        )?;
        let mut rows = Vec::new();
        while stmt.next()? {
            let text = |column| stmt.text(column).map(|text| String::from_utf16_lossy(&text));
            let (emoji, group, version) = (text(0)?, text(1)?, text(2)?.parse().map_err(|_| 1)?);
            rows.push(Source { emoji, group, version, names: [text(3)?, text(4)?], tags: [text(5)?, text(6)?] });
        }
        Session::owned(bytes(&rows).ok_or(1)?).map_err(|_| 1)
    }

    /// Count one more use of an emoji. `seconds` is the time of this use.
    pub fn use_emoji(&mut self, emoji: &[u16], seconds: i64) -> Result<()> {
        if self.read_only {
            return Err(8);
        }
        if emoji.is_empty() || seconds <= 0 {
            return Err(1);
        }
        let seconds: Vec<_> = seconds.to_string().encode_utf16().collect();
        self.db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        // The table can have a reference to `emoji_data`, which does not have the new emoji. SQLite ignores it by default.
        self.db.write(|db| {
            db.query(
                c"INSERT INTO emoji_user(value,last_used,use_count) VALUES(?,CAST(? AS INTEGER),1)
                ON CONFLICT(value) DO UPDATE SET last_used=max(coalesce(last_used,0),excluded.last_used),use_count=use_count+1",
                &[emoji, &seconds],
            )?
            .finish()
        })
    }

    /// The last used emoji with the time of the use, the last one first.
    pub fn recent_emoji(&mut self, limit: usize) -> Result<Vec<(Vec<u16>, i64)>> {
        let limit: Vec<_> = limit.min(i32::MAX as usize).to_string().encode_utf16().collect();
        let mut stmt = self.db.query(
            c"SELECT value,last_used FROM emoji_user WHERE typeof(value)='text' AND value<>'' AND typeof(last_used)='integer'
            AND last_used>0 ORDER BY last_used DESC,value LIMIT CAST(? AS INTEGER)",
            &[&limit],
        )?;
        let mut rows = Vec::new();
        while stmt.next()? {
            let seconds = String::from_utf16_lossy(&stmt.text(1)?).parse().map_err(|_| 1)?;
            rows.push((stmt.text(0)?, seconds));
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{Fixture, open, rows};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn recent(model: &mut Model, limit: usize) -> Vec<(String, i64)> {
        let rows = model.recent_emoji(limit).unwrap();
        rows.into_iter().map(|(emoji, seconds)| (String::from_utf16(&emoji).unwrap(), seconds)).collect()
    }

    #[test]
    fn each_use_counts_and_the_last_one_comes_first() {
        let tmp = Fixture::new();
        let path = tmp.database("lime.db");
        // The table of LIME 6. `emoji_data` has no row, so the reference has no target.
        open(&path)
            .execute(c"CREATE TABLE emoji_data(value TEXT PRIMARY KEY)", &[])
            .unwrap();
        open(&path)
            .execute(
                c"CREATE TABLE emoji_user(value TEXT PRIMARY KEY REFERENCES emoji_data(value),last_used INTEGER,
                use_count INTEGER NOT NULL DEFAULT 0)",
                &[],
            )
            .unwrap();
        let mut model = Model::open(&path, "", false, false).unwrap();
        assert!(recent(&mut model, 8).is_empty());
        for (emoji, seconds) in [("✈️", 100), ("👨‍👩‍👧", 5_000_000_000), ("✈️", 200), ("❤️", 150)] {
            model.use_emoji(&wide(emoji), seconds).unwrap();
        }
        let all = [("👨‍👩‍👧", 5_000_000_000), ("✈️", 200), ("❤️", 150)].map(|(emoji, seconds)| (emoji.to_string(), seconds));
        assert_eq!(recent(&mut model, 8), all);
        assert_eq!(recent(&mut model, 2), all[..2]);
        assert!(recent(&mut model, 0).is_empty());
        assert_eq!(recent(&mut model, usize::MAX), all);
        // A clock that goes back does not change the time.
        model.use_emoji(&wide("✈️"), 50).unwrap();
        let db = open(&path);
        assert_eq!(rows(&db, "SELECT last_used,use_count FROM emoji_user WHERE value='✈️'"), ["200|3"]);
        // A row without a use, and rows with wrong data.
        for row in [c"INSERT INTO emoji_user VALUES('😀',NULL,0)", c"INSERT INTO emoji_user VALUES('😁','x',1)", c"INSERT INTO emoji_user VALUES('',9,1)"] {
            db.execute(row, &[]).unwrap();
        }
        assert_eq!(recent(&mut model, 8), all);
        assert!(model.use_emoji(&[], 1).is_err());
        assert!(model.use_emoji(&wide("😀"), 0).is_err());
        assert!(model.valid);
    }

    #[test]
    fn a_session_with_the_rows_of_the_table() {
        let tmp = Fixture::new();
        let path = tmp.database("lime.db");
        let session = || Model::open(&path, "", true, false).unwrap().emoji_session().map(|_| ());
        // An older database has no table, and a common database without emoji has no rows.
        assert!(session().is_err());
        let db = open(&path);
        let table = c"CREATE TABLE emoji_data(value TEXT PRIMARY KEY,cp TEXT NOT NULL,group_name TEXT NOT NULL,subgroup TEXT NOT NULL,
            sort_order INTEGER NOT NULL,name_en TEXT,name_tw TEXT,tags_en TEXT,tags_tw TEXT,version REAL NOT NULL)";
        db.execute(table, &[]).unwrap();
        assert!(session().is_err());
        db.execute(c"INSERT INTO emoji_data VALUES('✈️','','Travel & Places','',2,'airplane','飛機',NULL,'飛',0.6)", &[]).unwrap();
        assert_eq!(session(), Ok(()));
        db.execute(c"INSERT INTO emoji_data VALUES('😀','','x','',1,'a','b','','',1)", &[]).unwrap();
        assert!(session().is_err());
    }

    #[test]
    fn nothing_changes_without_the_table_or_without_write_access() {
        let tmp = Fixture::new();
        let path = tmp.database("old.db");
        let mut model = Model::open(&path, "", false, false).unwrap();
        // The database of an earlier DIME gets the table with the upgrade.
        assert!(model.use_emoji(&wide("😀"), 1).is_err());
        assert!(model.recent_emoji(8).is_err());
        open(&path)
            .execute(c"CREATE TABLE emoji_user(value TEXT PRIMARY KEY,last_used INTEGER,use_count INTEGER NOT NULL DEFAULT 0)", &[])
            .unwrap();
        model.use_emoji(&wide("😀"), 1).unwrap();
        drop(model);
        let mut model = Model::open(&path, "", true, false).unwrap();
        assert!(model.use_emoji(&wide("😁"), 2).is_err());
        assert_eq!(recent(&mut model, 8), [("😀".to_string(), 1)]);
    }
}
