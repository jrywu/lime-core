//! Each `lime.db` gets one form, see `complete`. txt/lime_file_forms.txt has the schemas of real files.
use super::*;

const FORMS: &str = include_str!("../../../txt/lime_file_forms.txt");
pub(crate) const NAMES: [&str; 5] = ["new", "updated", "updated_later", "lime6", "dime2"];

/// Rows of a user in the tables with old indexes. Many have equal scores, so a list without a fixed order can show a change.
const ROWS: &str = "INSERT INTO related(pword,cword,score,basescore) VALUES('你','好',3,90),('你','們',3,90),('我','好',0,80),('我','們',9,0),('你','的',3,90),('他','好',0,NULL);
    INSERT INTO cj5(code,word,score,basescore) VALUES('a','日',5,900),('a','曰',5,900),('ab','明',0,'700');
    INSERT INTO ecj(code,word,score,basescore) VALUES('a','日',10,9),('a','曰',2,'10'),('a','昌',7,NULL),('a','晶',7,10.0);
    INSERT INTO wb(code,word,score,basescore) VALUES('g','一',1,'2'),('g','王',1,10);
    INSERT INTO keyboard(_id,code,name) VALUES(8,'dayisym','大易字根'),(10,'cj','倉頡');
    INSERT INTO im(code,title,desc) VALUES('cj5','name','倉頡五代');
    INSERT INTO emoji_data VALUES('😀','1F600','Smileys','face',1,'grinning','笑臉','happy','開心',1.0);
    INSERT INTO emoji_user VALUES('😀',5,2)";

fn statements(name: &str) -> Vec<&'static str> {
    let start = FORMS.find(&format!("== {name}\r\n")).or_else(|| FORMS.find(&format!("== {name}\n"))).unwrap();
    let text = FORMS[start..].split_once('\n').unwrap().1;
    text.split("\n== ").next().unwrap().split(';').map(str::trim).filter(|sql| !sql.is_empty()).collect()
}

/// A file with this form and with rows of the user
pub(crate) fn make(path: &str, name: &str) {
    fs::File::create_new(path).unwrap();
    let db = open(path);
    crate::fixture::prepare(&db, || {
        for sql in statements(name) {
            // A Windows version can lack FTS4.
            assert!(run(&db, sql).is_ok() || sql.contains(" VIRTUAL "), "{name}: {sql}");
        }
        ROWS.split(";\n").for_each(|sql| run(&db, sql.trim_end_matches('\r')).unwrap());
        let _ = run(&db, "INSERT INTO emoji_fts(emoji_fts) VALUES('rebuild')");
        if exists(&db, "main", "ngram") == Ok(true) {
            run(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-2.75,4,NULL),('你','好',NULL,2,NULL)").unwrap();
        }
        run(&db, "PRAGMA user_version=105").unwrap();
    });
}

/// The complete schema. The way to write a statement does not count, and the declared type of `basescore` can be another one.
pub(crate) fn schema(path: &str) -> Vec<String> {
    let normal = |sql: &str| {
        let text: String = sql.to_lowercase().chars().filter(|ch| !"[]\"'`".contains(*ch)).collect();
        let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for sign in ['(', ')', ',', '='] {
            text = text.replace(&format!(" {sign}"), &sign.to_string()).replace(&format!("{sign} "), &sign.to_string());
        }
        text.replace("basescore type integer", "basescore integer").replace("basescore type)", "basescore integer)").replace("basescore type,", "basescore integer,")
    };
    let mut found: Vec<_> = rows(&open(path), "SELECT type||' '||name||' '||tbl_name||' ',coalesce(sql,'') FROM sqlite_master").iter().map(|row| normal(row)).collect();
    found.sort();
    found
}

/// The rows of each table except `metadata` and the tables of SQLite, in the order in which SQLite gives them
pub(crate) fn content(path: &str) -> Vec<String> {
    let db = open(path);
    let names = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT GLOB 'sqlite_*' AND name NOT GLOB 'emoji_fts*' AND name<>'metadata' ORDER BY name");
    // The upgrade adds `userversion` to each file, so it is not a part of the content that must stay.
    let columns = |name: &str| rows(&db, &format!("SELECT '[' || name || ']' FROM pragma_table_info('{name}') WHERE name<>'userversion'")).join(",");
    let mut found: Vec<_> = names.iter().flat_map(|name| rows(&db, &format!("SELECT '{name}',{} FROM [{name}]", columns(name)))).collect();
    // The searches of LIME, each with a fixed code or text. LIME 6 has no other order for equal scores.
    for sql in [
        "SELECT cword FROM related WHERE pword='你' ORDER BY score DESC,basescore DESC",
        "SELECT pword FROM related WHERE cword='好' ORDER BY score DESC,basescore DESC",
        "SELECT pword,cword FROM related WHERE pword='你' AND cword='好'",
        "SELECT word FROM cj5 WHERE code='a' ORDER BY score DESC,basescore DESC",
        "SELECT word,typeof(basescore) FROM ecj WHERE code='a' ORDER BY basescore DESC",
        "SELECT word,typeof(basescore) FROM wb WHERE code='g' ORDER BY basescore DESC",
    ] {
        found.push(format!("{sql}: {:?}", rows(&db, sql)));
    }
    found
}

/// The work that LIME and DIME do with each file: `convert` for LIME, and `complete_file` in an upgrade.
fn work(path: &str) -> Result<()> {
    if exists(&open(path), "main", "ngram")? {
        return complete_file(path).map(|_| ());
    }
    let mut db = open(path);
    crate::converter::convert(&mut db).map(|_| ())
}

#[test]
fn each_file_gets_one_form() {
    let folder = Fixture::new();
    let mut forms: Vec<(&str, Vec<String>)> = Vec::new();
    for name in NAMES {
        let path = folder.path(&format!("{name}.db"));
        make(&path, name);
        if name.starts_with("updated") {
            // It makes the table of the statistics, as a tool did in the file of LIME 6.
            run(&open(&path), "ANALYZE").unwrap();
        }
        let before = content(&path);
        work(&path).unwrap();
        let after = content(&path);
        let lost: Vec<_> = before.iter().filter(|row| !after.contains(row)).collect();
        assert!(lost.is_empty(), "{name}: {lost:?}");
        assert_eq!(rows(&open(&path), "PRAGMA integrity_check"), ["ok"]);
        // Nothing to do: no byte changes.
        let bytes = fs::read(&path).unwrap();
        assert_eq!(complete_file(&path), Ok(false), "{name}");
        assert_eq!(fs::read(&path).unwrap(), bytes, "{name}");
        forms.push((name, schema(&path)));
    }
    // The index of 快拼 comes with the model, and a renewal brings it.
    let without = |form: &[String]| -> Vec<String> { form.iter().filter(|row| !row.starts_with("table quick")).cloned().collect() };
    for (name, form) in &forms {
        let (own, new) = (without(form), without(&forms[0].1));
        assert_eq!(own.iter().filter(|row| !new.contains(row)).collect::<Vec<_>>(), [""; 0], "only in {name}");
        assert_eq!(new.iter().filter(|row| !own.contains(row)).collect::<Vec<_>>(), [""; 0], "not in {name}");
    }
}

/// A stop leaves the old file, and the next call does the complete work.
#[test]
fn a_stop_leaves_the_old_form() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    make(&path, "updated_later");
    let before = (schema(&path), content(&path));
    let stop = |name: &str| if name == "complete" { panic!("the work stops here") };
    let result = std::panic::catch_unwind(|| crate::renew::tests::with_hook(stop, || complete_file(&path)));
    assert!(result.is_err());
    assert_eq!((schema(&path), content(&path)), before);
    // Another process writes.
    let mut writer = open(&path);
    writer.write(|db| run(db, "INSERT INTO im(code) VALUES('x')")).unwrap();
    writer.execute(c"BEGIN IMMEDIATE", &[]).unwrap();
    assert_eq!(complete_file(&path).map_err(|error| error & 255), Err(5));
    writer.execute(c"ROLLBACK", &[]).unwrap();
    assert_eq!((complete_file(&path), complete_file(&path)), (Ok(true), Ok(false)));
    assert!(schema(&path).iter().any(|row| row.starts_with("table pair_decision ")));
}

/// Only an equal index goes away.
#[test]
fn another_index_of_the_related_words_stays() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    make(&path, "updated");
    let own = [
        "CREATE INDEX both ON related(cword,pword)", "CREATE INDEX part ON related(cword) WHERE score>0", "CREATE INDEX nocase ON related(cword COLLATE NOCASE)",
        "CREATE INDEX down ON related(pword DESC)", "CREATE INDEX \"a \"\"name\"\" [x]\" ON related(pword)", "CREATE INDEX lower ON related(lower(cword))",
    ];
    own.iter().for_each(|sql| run(&open(&path), sql).unwrap());
    assert_eq!(complete_file(&path), Ok(true));
    let indexes = || rows(&open(&path), "SELECT name FROM sqlite_master WHERE tbl_name='related' AND type='index' ORDER BY name");
    assert_eq!(indexes(), ["both", "down", "lower", "nocase", "part", "related_idx_cword", "related_idx_pword"]);
    // An index with the fixed name and with other columns stays too, and no call tries it again.
    ["DROP INDEX related_idx_cword", "CREATE INDEX related_idx_cword ON related(cword,score)", "CREATE INDEX one ON related(cword)"].iter().for_each(|sql| run(&open(&path), sql).unwrap());
    let before = indexes();
    assert_eq!((complete_file(&path), indexes()), (Ok(false), before));
}

/// LIME 6 upgrades an older file itself. A table that is there already looks complete for it.
#[test]
fn a_file_below_version_105_gets_no_table_of_lime() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    fs::File::create_new(&path).unwrap();
    let mut db = open(&path);
    for sql in ["CREATE TABLE related(_id INTEGER PRIMARY KEY, pword TEXT, cword TEXT, score INTEGER, basescore INTEGER)",
        "CREATE TABLE cj(_id INTEGER PRIMARY KEY, code TEXT, word TEXT, score INTEGER)", "PRAGMA user_version=101"] {
        run(&db, sql).unwrap();
    }
    // The conversion waits below 105.
    assert_eq!(crate::converter::convert(&mut db), Ok(None));
    db.write(|db| complete(db)).unwrap();
    let state = |db: &Connection| {
        let there = ["emoji_data", "emoji_fts", "dictionary", "wb", "pair_decision", "array40"].map(|table| exists(db, "main", table).unwrap());
        (there, rows(db, "SELECT name FROM sqlite_master WHERE tbl_name='related' AND type='index' ORDER BY name"))
    };
    let indexes = || ["related_idx_cword", "related_idx_pword"].map(String::from).to_vec();
    assert_eq!(state(&db), ([false, false, false, false, true, true], indexes()));
    assert_eq!(is_complete(&db), Ok(true));
    // LIME 6 made its tables. Its old `cj` has no column `code3r`, and `phonetic` has none either, so one index is not possible.
    run(&db, "CREATE TABLE phonetic(_id INTEGER PRIMARY KEY, code TEXT, word TEXT, score INTEGER)").unwrap();
    run(&db, "CREATE TABLE keyboard(_id INTEGER PRIMARY KEY, code TEXT)").unwrap();
    run(&db, "INSERT INTO keyboard(code) VALUES('cj'),('cj')").unwrap();
    run(&db, "PRAGMA user_version=105").unwrap();
    assert_eq!(is_complete(&db), Ok(false));
    crate::converter::convert(&mut db).unwrap();
    assert_eq!(state(&db), ([true; 6], indexes()));
    assert_eq!(is_complete(&db), Ok(true));
    assert_eq!(rows(&db, "SELECT code FROM keyboard"), ["cj", "cj"]);
}

/// A new search index of the emoji finds the rows that are there already.
#[test]
fn a_new_search_index_has_the_emoji() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    make(&path, "updated");
    let db = open(&path);
    if run(&db, "DROP TABLE emoji_fts").is_err() || run(&db, "CREATE VIRTUAL TABLE temp.x USING fts4(a)").is_err() {
        return;
    }
    assert_eq!(complete_file(&path), Ok(true));
    assert_eq!(rows(&db, "SELECT name_en FROM emoji_data WHERE rowid IN (SELECT docid FROM emoji_fts WHERE emoji_fts MATCH 'grinning')"), ["grinning"]);
}

/// The declared type of `basescore` in LIME 6 is `type integer` or `type`. Only the size of the file could show a difference.
#[test]
fn each_declared_type_of_basescore_works_in_the_same_way() {
    let folder = Fixture::new();
    let path = folder.path("types.db");
    fs::File::create_new(&path).unwrap();
    let db = open(&path);
    let mut found = Vec::new();
    for (table, kind) in [("a", "integer"), ("b", "type integer"), ("c", "type")] {
        run(&db, &format!("CREATE TABLE {table}(_id INTEGER PRIMARY KEY, basescore {kind})")).unwrap();
        run(&db, &format!("INSERT INTO {table}(basescore) VALUES(9),(10),('10'),('2'),(2.0),(2.5),('2.50'),(NULL),('x'),(9007199254740993),('9007199254740993'),(-1),('1e2'),('')")).unwrap();
        run(&db, &format!("CREATE INDEX i{table} ON {table}(basescore)")).unwrap();
        found.push([
            format!("SELECT _id,basescore,typeof(basescore) FROM {table} ORDER BY basescore,_id"),
            format!("SELECT _id FROM {table} WHERE basescore>'9' ORDER BY _id"),
            format!("SELECT _id FROM {table} WHERE basescore='2' OR basescore=10 ORDER BY _id"),
            format!("SELECT _id FROM {table} WHERE basescore IN ('10',2) ORDER BY _id"),
            format!("SELECT max(basescore),sum(basescore) FROM {table}"),
        ].map(|sql| rows(&db, &sql)));
    }
    assert_eq!(found[0], found[1]);
    assert_eq!(found[0], found[2]);
}
