//! Generated databases for the tests of all modules
use crate::common::{count, create, run};
use crate::sqlite::Connection;
use std::ffi::CString;
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct Fixture(pub(crate) PathBuf);

impl Fixture {
    pub(crate) fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "lime-測試-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                // A test that somebody stopped leaves its folder, and a later process can have the same number.
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{}: {error}", dir.display()),
            }
        }
    }

    pub(crate) fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_string()
    }

    pub(crate) fn database(&self, name: &str) -> String {
        let path = self.path(name);
        File::create_new(&path).unwrap();
        let db = Connection::open(&path, false).unwrap();
        db.execute(c"CREATE TABLE ngram(context TEXT,word TEXT,basescore REAL,userscore INTEGER DEFAULT 0,customorder INTEGER,PRIMARY KEY(context,word)) WITHOUT ROWID", &[]).unwrap();
        db.execute(
            c"CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT)",
            &[],
        )
        .unwrap();
        db.execute(c"INSERT INTO metadata VALUES('model','3')", &[])
            .unwrap();
        db.execute(c"PRAGMA user_version=3", &[]).unwrap();
        db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-2.75,0,NULL),('@wu0','天',-1.0,0,NULL),('~天','氣',-4.0,0,NULL)", &[]).unwrap();
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for file in fs::read_dir(&self.0).unwrap() {
            fs::remove_file(file.unwrap().path()).unwrap();
        }
        fs::remove_dir(&self.0).unwrap();
    }
}

pub(crate) fn open(path: &str) -> Connection {
    Connection::open(path, false).unwrap()
}

/// All rows of a query as text. NULL has the text `~`.
pub(crate) fn rows(db: &Connection, sql: &str) -> Vec<String> {
    let columns = count(db, &format!("SELECT count(*) FROM pragma_table_info('{sql}')")).unwrap_or(0);
    let sql = if columns == 0 { sql.to_string() } else { format!("SELECT * FROM [{sql}]") };
    let sql = CString::new(sql).unwrap();
    let mut stmt = db.once(&sql).unwrap();
    let mut result = Vec::new();
    while stmt.next().unwrap() {
        let row: Vec<_> = (0..stmt.columns())
            .map(|i| stmt.text(i).map_or("~".to_string(), |t| String::from_utf16_lossy(&t)))
            .collect();
        result.push(row.join("|"));
    }
    result
}

/// Prepare the data of a test in one transaction. Each transaction waits for the disk, and many small ones make a test slow.
/// Use this only before the work that the test checks.
pub(crate) fn prepare(db: &Connection, work: impl FnOnce()) {
    run(db, "BEGIN IMMEDIATE").unwrap();
    work();
    run(db, "COMMIT").unwrap();
}

/// Add the common tables and a few supplied rows to a database with a model.
pub(crate) fn make_common(path: &str) {
    let db = open(path);
    prepare(&db, || fill_common(&db));
}

fn fill_common(db: &Connection) {
    create(db, |_| Ok(())).unwrap();
    for sql in [
        "INSERT INTO related(pword,cword,basescore) VALUES('你','好',90),('我','們',80)",
        "INSERT INTO keyboard(_id,code,name) VALUES(8,'dayisym','大易字根'),(10,'cj','倉頡')",
        "INSERT INTO cj(code,word,score,basescore) VALUES('a','日',0,900),('ab','明',0,700),('ab','冐',0,0)",
        "INSERT INTO im(code,title,desc,keyboard) VALUES('cj','version','cj-1',NULL),('cj','keyboard','倉頡','cj')",
        "INSERT INTO metadata VALUES('ngram_schema','3'),('ngram_data','2'),('related_rows','2')",
        "PRAGMA user_version=105",
    ] {
        run(db, sql).unwrap();
    }
}
