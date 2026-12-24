use super::*;
use crate::codes::{Phonetic, Plain};
use crate::continuous::{Kind, Search};
use crate::model::tests::Fixture;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

const SCHEMA: &CStr = c"CREATE TABLE phonetic(_id INTEGER primary key autoincrement, code text, code3r text, word text, related text, score integer, 'basescore' type integer)";

fn fixture(path: &str) {
    let db = crate::sqlite::Connection::open(path, false).unwrap();
    db.execute(SCHEMA, &[]).unwrap();
    db.execute(c"INSERT INTO phonetic(code,code3r,word,score,basescore) VALUES
        ('wu0','wu0','天',0,9),('fu4','fu','器',0,3),('fu4','fu','氣',0,5),('fu4','fu','棄',7,1),('fu6','fu','其',0,0),
        ('wu0fu','wu0fu','天棄',0,0),('w',NULL,'ㄊ',0,0),(NULL,'fu','空',0,0),('fu','fu','',0,0)", &[]).unwrap();
}

/// Search as a host does: one snapshot for one key.
fn update(model: &mut Model, search: &mut Search, keys: &str) -> Result<()> {
    model.begin()?;
    let result = (|| {
        let version = model.version()?;
        let info = Info::open(model, "phonetic")?;
        let model = RefCell::new(&mut *model);
        let mut codes = Phonetic(Mapping { model: &model, info: &info });
        search.update(&mut Shared(&model), &mut codes, &version, &wide(keys))
    })();
    model.end()?;
    result
}
fn texts(search: &Search) -> Vec<String> {
    search.candidates().iter().map(|c| String::from_utf16(&c.text).unwrap()).collect()
}

#[test]
fn rows_have_the_order_of_lime() {
    let tmp = Fixture::new();
    let path = tmp.database("model.db");
    fixture(&path);
    let mut model = Model::open(&path, "", true, false).unwrap();
    let info = Info::open(&model, "phonetic").unwrap();
    assert!(Info::open(&model, "phonetic;").is_err());
    let model = RefCell::new(&mut model);
    let mut table = Mapping { model: &model, info: &info };
    let mut words = |column, code: &str| -> Vec<String> {
        table.rows(column, &wide(code)).unwrap().iter().map(|row| String::from_utf16(&row.word).unwrap()).collect()
    };
    assert_eq!(words(Column::Code3r, "fu"), ["棄", "氣", "器", "其", "空"]);
    assert_eq!(words(Column::Code, "fu4"), ["棄", "氣", "器"]);
    assert_eq!((table.longest(Column::Code), table.longest(Column::Code3r)), (3, 3));
    // A table without tones uses the column `code`.
    use crate::codes::Codes;
    assert_eq!(Plain(table).piece(&wide("fu4")).unwrap().len(), 3);
}

/// The user replaced an added phrase, and its mark is -3. The search must see the row as a row without a mark, as the model
/// does. It must not see a row with a mark of a later version. Now only rows with keys have these marks, and this search
/// reads the rows without keys.
#[test]
fn the_search_ignores_the_mark_of_a_replaced_phrase() {
    let tmp = Fixture::new();
    let path = tmp.database("model.db");
    fixture(&path);
    let mut found = Vec::new();
    for mark in ["NULL", "-3", "-1", "2", "-2", "-9"] {
        let db = crate::sqlite::Connection::open(&path, false).unwrap();
        let sql = format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天器',NULL,0,{mark})");
        db.execute(&std::ffi::CString::new(sql).unwrap(), &[]).unwrap();
        drop(db);
        let mut model = Model::open(&path, "", true, false).unwrap();
        let model = RefCell::new(&mut model);
        found.push(Shared(&model).lookup(&wide("天器")).unwrap().order);
    }
    assert_eq!(found, [0, 0, -1, 2, 0, 0]);
}

#[test]
fn the_search_reads_only_and_sees_new_data() {
    let tmp = Fixture::new();
    let path = tmp.database("model.db");
    fixture(&path);
    let before = std::fs::read(&path).unwrap();
    let mut model = Model::open(&path, "", true, false).unwrap();
    let mut search = Search::new(0.75);
    update(&mut model, &mut search, "wu0fu4").unwrap();
    assert_eq!(texts(&search)[..2], ["天棄", "天氣"]);
    assert_eq!(search.candidates()[0].kind, Kind::Row);
    drop(model);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // A write of the same connection and of another connection.
    let mut model = Model::open(&path, "", false, false).unwrap();
    let mut other = Model::open(&path, "", false, false).unwrap();
    let score = |search: &Search| search.results().1.find(|(text, _)| *text == wide("天氣")).unwrap().1;
    update(&mut model, &mut search, "wu0fu").unwrap();
    let mut last = score(&search);
    for writer in [0, 1] {
        let writer = if writer == 0 { &mut model } else { &mut other };
        writer.learn(&[(&[], &wide("天氣"))], 1, crate::model::ANY_GENERATION).unwrap();
        update(&mut model, &mut search, "wu0fu").unwrap();
        assert!(score(&search) > last);
        last = score(&search);
    }
}

mod evaluation;
