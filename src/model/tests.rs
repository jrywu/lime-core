use super::*;

pub(crate) use crate::fixture::Fixture;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn read_only_and_unusable_files() {
    let tmp = Fixture::new();
    let seed = tmp.database("seed.db");
    let path = tmp.path("missing.db");
    assert!(Model::open(&path, &seed, true, true).is_err());
    assert!(Model::open(&path, &seed, false, false).is_err());
    assert!(!Path::new(&path).exists());
    fs::write(&path, b"invalid sqlite data").unwrap();
    assert!(Model::open(&path, &seed, false, true).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"invalid sqlite data");
    let before = fs::read(&seed).unwrap();
    let mut model = Model::open(&seed, "", true, false).unwrap();
    assert!(model.add(&wide("@wu0"), &wide("天"), ANY_GENERATION).is_err());
    assert!(model.learn(&[(&[], &wide("天"))], 1, ANY_GENERATION).is_err());
    model.sync(&wide("天"), &[&wide("晴")]).unwrap();
    assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().base, -2.75);
    drop(model);
    assert_eq!(fs::read(seed).unwrap(), before);
}

#[test]
fn simultaneous_first_use_keeps_one_complete_profile() {
    let tmp = Fixture::new();
    let seed = tmp.database("seed.db");
    let file = tmp.path("Phrase.db");
    let barrier = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                barrier.wait();
                let mut model = Model::open(&file, &seed, false, true).unwrap();
                assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().base, -2.75);
            });
        }
    });
    assert_eq!(fs::read(&file).unwrap(), fs::read(&seed).unwrap());
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
}

#[test]
fn upgrade_preserves_personal_rows_and_rolls_back_on_error() {
    let tmp = Fixture::new();
    let seed = tmp.database("seed.db");
    for version in [1, 2] {
        let file = tmp.database(&format!("v{version}.db"));
        let db = Connection::open(&file, false).unwrap();
        db.execute(
            if version == 1 {
                c"PRAGMA user_version=1"
            } else {
                c"PRAGMA user_version=2"
            },
            &[],
        )
        .unwrap();
        db.execute(
            c"UPDATE ngram SET basescore=-8,userscore=4,customorder=2",
            &[],
        )
        .unwrap();
        db.execute(c"CREATE TRIGGER reject BEFORE UPDATE ON metadata BEGIN SELECT RAISE(ABORT,'reject'); END", &[]).unwrap();
        let mut model = Model::open(&file, &seed, false, false).unwrap();
        assert_eq!(model.db.number(c"PRAGMA user_version"), Ok(version));
        assert_eq!(model.lookup(&wide("@wu0"), &wide("天")).unwrap().base, -8.0);
        drop(model);
        db.execute(c"DROP TRIGGER reject", &[]).unwrap();
        let mut model = Model::open(&file, &seed, false, false).unwrap();
        assert_eq!(model.db.number(c"PRAGMA user_version"), Ok(3));
        assert_eq!(
            model.lookup(&wide("@wu0"), &wide("天")).unwrap(),
            Entry {
                base: -1.0,
                uses: 4,
                order: 2
            }
        );
        assert_eq!(model.lookup(&wide("~天"), &wide("氣")).unwrap().base, -4.0);
        assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().base, -8.0);
    }
}

/// Another program locks the database. Each call returns soon, so DIME can show the text without the database.
#[test]
fn a_locked_database_gives_an_answer_soon() {
    let tmp = Fixture::new();
    let file = tmp.database("profile.db");
    let mut reader = Model::open(&file, "", false, false).unwrap();
    let mut other = Model::open(&file, "", false, false).unwrap();
    other.db.execute(c"BEGIN EXCLUSIVE", &[]).unwrap();
    let fastest = |call: &mut dyn FnMut()| {
        (0..3)
            .map(|_| {
                let start = std::time::Instant::now();
                call();
                start.elapsed().as_millis()
            })
            .min()
            .unwrap()
    };
    let read = fastest(&mut || assert!(reader.begin().is_err()));
    let open = fastest(&mut || assert!(Model::open(&file, "", false, false).is_err()));
    other.end().unwrap();
    reader.begin().unwrap();
    assert!(read < 100 && open < 170, "read {read} ms, open {open} ms");
}

#[test]
fn cache_invalidation_and_failed_writes() {
    let tmp = Fixture::new();
    let file = tmp.database("profile.db");
    let mut reader = Model::open(&file, "", false, false).unwrap();
    let mut writer = Model::open(&file, "", false, false).unwrap();
    let word = wide("𠀀天");
    reader.begin().unwrap();
    assert_eq!(reader.lookup(&[], &word).unwrap().base, -100.0);
    reader.end().unwrap();
    writer.learn(&[(&[], &word)], 1, ANY_GENERATION).unwrap();
    reader.begin().unwrap();
    assert_eq!(reader.lookup(&[], &word).unwrap().uses, 1);
    reader.end().unwrap();
    assert!(reader.learn(&[(&[], &word), (&[], &[])], 2, ANY_GENERATION).is_err());
    assert_eq!(reader.lookup(&[], &word).unwrap().uses, 1);
    assert_eq!(reader.db.number(c"PRAGMA busy_timeout"), Ok(1000));
    reader.db.execute(c"BEGIN IMMEDIATE", &[]).unwrap();
    let mut busy = Model::open(&file, "", false, false).unwrap();
    assert_eq!(busy.db.number(c"PRAGMA busy_timeout"), Ok(0));
    assert!(busy.sync(&wide("𠀀"), &[&wide("天")]).is_err());
    reader.end().unwrap();
    busy.sync(&wide("𠀀"), &[&wide("天"), &wide("天")]).unwrap();
    assert_eq!(busy.lookup(&[], &word).unwrap().order, 2);
    busy.sync(&wide("𠀀"), &[]).unwrap();
    assert_eq!(
        busy.lookup(&[], &word).unwrap(),
        Entry {
            base: -100.0,
            uses: 1,
            order: 0
        }
    );
}

#[test]
fn a_repeated_scan_has_the_present_rows() {
    let tmp = Fixture::new();
    let file = tmp.database("profile.db");
    let mut reader = Model::open(&file, "", false, false).unwrap();
    let mut writer = Model::open(&file, "", false, false).unwrap();
    let (first, word) = (wide("前"), wide("詞"));
    let uses = |model: &mut Model, context: &[u16], head: &[u16]| {
        model.begin().unwrap();
        let rows = model.scan(context, head).unwrap();
        assert_eq!(model.scan(context, head).unwrap(), rows);
        model.end().unwrap();
        rows.iter().map(|row| row.1.uses).sum::<i32>()
    };
    // A write of a different connection, and one of the same connection
    for n in 0..3 {
        assert_eq!(uses(&mut reader, &first, &[]), 2 * n);
        assert_eq!(uses(&mut reader, &[], &wide("詞")), 0);
        writer.learn(&[(&first, &word)], 0, ANY_GENERATION).unwrap();
        assert_eq!(uses(&mut reader, &first, &[]), 2 * n + 1);
        reader.learn(&[(&first, &word)], 0, ANY_GENERATION).unwrap();
        assert_eq!(uses(&mut writer, &first, &[]), 2 * n + 2);
    }
    // The context and the start of a word are different values.
    writer.learn(&[(&[], &wide("詞語"))], 1, ANY_GENERATION).unwrap();
    assert_eq!((uses(&mut reader, &[], &word), uses(&mut reader, &word, &[])), (1, 0));
    // The number of rows has a limit, and a larger result does not stay.
    let text = |n: usize| wide(&format!("字{n}"));
    writer.db.write(|db| (0..20_000).try_for_each(|n| db.query(c"INSERT INTO ngram(context,word,userscore) VALUES('多',?,1)", &[&text(n)])?.finish())).unwrap();
    writer.db.write(|db| (0..SCANNED).try_for_each(|n| db.query(c"INSERT INTO ngram(context,word,userscore) VALUES('大',?,1)", &[&text(n)])?.finish())).unwrap();
    reader.begin().unwrap();
    for (context, count) in [("多", 20_000), ("前", 1), ("大", SCANNED), ("多", 20_000), ("前", 1)] {
        assert_eq!(reader.scan(&wide(context), &[]).unwrap().len(), count);
        assert!(reader.cache.scanned <= SCANNED);
        assert_eq!(reader.cache.scanned, reader.cache.scans.values().map(|rows| rows.len() + 1).sum::<usize>());
    }
    // A learned row clears the cache.
    reader.end().unwrap();
    reader.learn(&[(&first, &word)], 0, ANY_GENERATION).unwrap();
    assert_eq!((reader.cache.scans.len(), reader.cache.scanned), (0, 0));
}

#[test]
fn corrections_replace_only_the_matching_reading() {
    let tmp = Fixture::new();
    let file = tmp.database("profile.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let context = wide("前");
    let a = wide("@a:甲");
    let b = wide("@b:乙");
    let c = wide("@a:丙");
    model
        .learn(&[(&context, &a), (&context, &b), (&context, &c)], 0, ANY_GENERATION)
        .unwrap();
    assert_eq!(model.lookup(&context, &a).unwrap().uses, 0);
    assert_eq!(model.lookup(&context, &b).unwrap().uses, 1);
    assert_eq!(model.lookup(&context, &c).unwrap().uses, 1);
}

fn restore(file: &str, value: i32) {
    let mut db = Connection::open(file, false).unwrap();
    db.write(|db| {
        db.execute(c"UPDATE ngram SET userscore=0,basescore=-1 WHERE word='天氣'", &[])?;
        set_generation(db, value)
    })
    .unwrap();
}

#[test]
fn a_new_generation_discards_earlier_learning() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let word = wide("天氣");
    let mut model = Model::open(&file, "", false, false).unwrap();
    model.begin().unwrap();
    assert_eq!(model.generation, 0);
    assert_eq!(model.lookup(&[], &word).unwrap().base, -2.75);
    model.end().unwrap();
    model.learn(&[(&[], &word)], 1, 0).unwrap();
    restore(&file, 1);
    // The learning job has its own connection. It gets the number from the composition.
    let mut job = Model::open(&file, "", false, false).unwrap();
    assert_eq!(job.learn(&[(&[], &word)], 1, 0), Err(OUTDATED));
    assert_eq!(job.add(&wide("@wu0 fu4"), &word, 0), Err(OUTDATED));
    assert!(job.valid);
    model.begin().unwrap();
    assert_eq!(model.generation, 1);
    let entry = model.lookup(&[], &word).unwrap();
    assert_eq!((entry.base, entry.uses), (-1.0, 0));
    model.end().unwrap();
    job.learn(&[(&[], &word)], 1, 1).unwrap();
    model.begin().unwrap();
    assert_eq!(model.lookup(&[], &word).unwrap().uses, 1);
    model.end().unwrap();
}

#[test]
fn a_missing_or_busy_generation_is_safe() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let other = Connection::open(&file, false).unwrap();
    other.execute(c"INSERT INTO metadata VALUES('generation','text')", &[]).unwrap();
    model.begin().unwrap();
    assert_eq!(model.generation, 0);
    model.end().unwrap();
    other.execute(c"BEGIN EXCLUSIVE", &[]).unwrap();
    assert_eq!(model.begin(), Err(5));
    other.execute(c"DROP TABLE metadata", &[]).unwrap();
    other.execute(c"COMMIT", &[]).unwrap();
    // The failed read closed its transaction.
    model.begin().unwrap();
    assert_eq!(model.generation, 0);
    model.end().unwrap();
    set_generation(&mut model.db, 7).unwrap();
    model.begin().unwrap();
    assert_eq!(model.generation, 7);
    model.end().unwrap();
}

#[test]
fn a_new_generation_rebuilds_the_graph() {
    use crate::selection::{Dictionary, Graph, Unit};
    struct Source(Entry, i32);
    impl Dictionary for Source {
        fn lookup(&mut self, _: &[u16]) -> Result<Entry> {
            Ok(self.0)
        }
        fn scan(&mut self, _: &[u16], _: &[u16]) -> Result<Rows> {
            Ok(Rows::new())
        }
        fn generation(&self) -> i32 {
            self.1
        }
    }
    let (first, second) = (wide("天"), wide("田"));
    let unit = || Unit {
        words: vec![&first, &second],
        ..Default::default()
    };
    let mut graph = Graph::default();
    let mut db = Source(Entry { base: -1.0, uses: 0, order: 0 }, 1);
    graph.build(&mut db, &[], &[unit()], false).unwrap();
    db.0.base = -3.0;
    graph.build(&mut db, &[], &[unit(), unit()], false).unwrap();
    let kept = graph.layers[2].more.next.rest;
    db.1 = 2;
    graph.build(&mut db, &[], &[unit(), unit()], false).unwrap();
    assert_eq!(graph.layers.end(), 2);
    // Only a complete build uses the new score in the first layer.
    graph.extend(&mut db, &unit()).unwrap();
    assert!(graph.layers[1].more.next.rest < kept - 1.0);
}

#[test]
fn added_phrases_keep_their_mark() {
    use crate::phrases::{Change, Method, Phrase, State};
    let tmp = Fixture::new();
    let file = tmp.database("live.db");
    let unit = |key: &str, ch: &str| (key.to_string(), ch.to_string());
    let phrase = Phrase::new(Method::DayiTwoKey, &[unit("ab", "天"), unit("cd", "氣")]).unwrap();
    let keys = wide("@#e/ab #e/cd");
    let mut model = Model::open(&file, "", false, false).unwrap();
    // The function of DIME writes the same mark.
    model.add(&keys, &wide("天氣"), ANY_GENERATION).unwrap();
    model.add(&wide("@one"), &wide("甲乙"), ANY_GENERATION).unwrap();
    assert_eq!(model.scan(&keys, &[]).unwrap()[0].1, Entry { base: -100.0, uses: 0, order: -1 });
    assert_eq!(phrase.state(&mut model.db), Ok(State::Added));
    // The import of Phrase.cin
    model.sync(&wide("天"), &[&wide("晴"), &wide("氣")]).unwrap();
    model.sync(&wide("天"), &[]).unwrap();
    assert_eq!(phrase.state(&mut model.db), Ok(State::Added));
    // A correction in the two-key mode removes other learned words. The row of the phrase stays, but the model does
    // not see it.
    model.learn(&[(&keys, &wide("甜器")), (&keys, &wide("天氣"))], 0, ANY_GENERATION).unwrap();
    assert_eq!(model.scan(&keys, &[]).unwrap()[0].1.uses, 1);
    model.learn(&[(&wide("-#e/ab #e/cd"), &wide("甲?"))], 0, ANY_GENERATION).unwrap();
    assert_eq!(model.scan(&keys, &[]).unwrap(), []);
    assert_eq!(model.db.number(c"SELECT customorder*100+userscore FROM ngram WHERE context<>'' AND word='天氣'"), Ok(-300));
    #[cfg(feature = "model-tests")]
    model.clear().unwrap();
    assert_eq!(phrase.state(&mut model.db), Ok(State::Added));
    // The cache of the model has no old row.
    assert_eq!(model.change_phrase(&phrase, Change::Remove, 0, ANY_GENERATION), Ok(State::Added));
    assert_eq!(model.scan(&keys, &[]).unwrap(), []);
    assert_eq!(model.change_phrase(&phrase, Change::Add, 0, 5), Err(OUTDATED));
    drop(model);
    let mut reader = Model::open(&file, "", true, false).unwrap();
    assert_eq!(reader.change_phrase(&phrase, Change::Add, 0, ANY_GENERATION), Err(8));
    assert_eq!(reader.change_phrase(&phrase, Change::Remove, 0, ANY_GENERATION), Err(8));
}

/// 連打 reads many phrases together. The rows are the ones of the single functions, also for removed, replaced, added, and learned phrases.
#[cfg(feature = "continuous")]
#[test]
fn many_phrases_together_have_the_same_rows() {
    let tmp = Fixture::new();
    let file = tmp.database("live.db");
    let words = ["天", "天氣", "天空", "晴", "晴天", "雨", "雨天", "雨傘", "㐀", "㐀天", "𠀀", "𠀀天", "沒有", "@home", "^^", "\u{f000}天"];
    let db = Connection::open(&file, false).unwrap();
    db.execute(c"DELETE FROM ngram", &[]).unwrap();
    // Each word has another mix of a score, uses, the mark of its text, and the mark of the row with its keys.
    let values = |i: usize| (["NULL", "-2.5"][i % 2], i % 3, ["NULL", "-1", "-2", "-3", "4", "-9"][i % 6]);
    let mut rows = Vec::new();
    for (i, word) in words.iter().enumerate().filter(|(_, word)| **word != "沒有") {
        let (base, uses, mark) = values(i);
        rows.push(format!("('','{word}',{base},{uses},{mark})"));
        let mark = ["-1", "-2", "-3", "7"][i % 4];
        rows.push(format!("('@#e/k{i}','{word}',NULL,0,{mark})"));
        for (n, next) in words.iter().enumerate() {
            let (base, uses, mark) = values(i + n);
            rows.push(format!("('{word}','{next}',{base},{uses},{mark}),('~{word}','{next}',{base},{uses},{mark})"));
        }
    }
    // An added phrase without a row for its text
    rows.push("('@#e/x','晴雨',NULL,0,-1)".into());
    let sql = std::ffi::CString::new(format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES{}", rows.join(","))).unwrap();
    db.execute(&sql, &[]).unwrap();
    drop(db);
    let texts: Vec<_> = words.iter().chain(&["晴雨"]).map(|word| wide(word)).collect();
    let contexts: Vec<_> = texts.iter().cloned().chain(texts.iter().map(|text| [&[u16::from(b'~')], &text[..]].concat())).collect();
    let (words, contexts): (Vec<&[u16]>, Vec<&[u16]>) = (texts.iter().map(|one| &one[..]).collect(), contexts.iter().map(|one| &one[..]).collect());
    let mut model = Model::open(&file, "", false, false).unwrap();
    // Without a transaction, and with the caches of one
    for reading in [false, true] {
        if reading {
            model.begin().unwrap();
        }
        let mut phrases = Phrases(&mut model);
        let entries = phrases.lookup_all(&words).unwrap();
        assert_eq!(entries, words.iter().map(|word| phrases.lookup(word).unwrap()).collect::<Vec<_>>());
        assert!([0, -1, 4].iter().all(|order| entries.iter().any(|entry| entry.order == *order)));
        let rows = phrases.scan_all(&contexts).unwrap();
        assert_eq!(rows, contexts.iter().map(|context| phrases.scan(context, &[]).unwrap()).collect::<Vec<_>>());
        assert!(rows.iter().filter(|rows| rows.len() > 3).count() > 20);
        // A removed phrase is known after each of the functions.
        assert!(phrases.blocked(&wide("天氣")) && !phrases.blocked(&wide("晴雨")));
    }
    model.end().unwrap();
}

/// `learn` clears the uses of the other words with the same keys. Each table of LIME thus has its own prefix.
#[cfg(feature = "backup")]
#[test]
fn learning_in_one_table_does_not_change_another_table() {
    use crate::phrases::{Change, Phrase, State, Table};
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("live.db"), "", false, false).unwrap();
    let tables = [("cj5", "#cj5/"), ("scj", "#scj/"), ("cj", "#c/"), ("cj4", "#cj4/"), ("array", "#a/"), ("array10", "#array10/"),
        ("imtable2", "#imtable2/"), ("imtable10", "#imtable10/"), ("custom", "#g/"), ("phonetic", "")];
    let keys = |prefix: &str| wide(&format!("@{prefix}ab"));
    let two = |prefix: &str| wide(&format!("@{prefix}ab {prefix}c"));
    let units = [("ab".to_string(), "明".to_string()), ("c".to_string(), "日".to_string())];
    let words = ["明", "名", "鳴"];
    for (i, (name, prefix)) in tables.iter().enumerate() {
        // An added phrase and a learned phrase have the same keys.
        let phrase = Phrase::new_in(Table::named(name).unwrap(), &units).unwrap();
        assert_eq!(model.change_phrase(&phrase, Change::Add, 0, ANY_GENERATION), Ok(State::None), "{name}");
        model.learn(&[(&keys(prefix), &wide(words[i % 3])), (&two(prefix), &wide("明日"))], 0, ANY_GENERATION).unwrap();
    }
    let uses = |model: &mut Model, prefix: &str| -> Vec<(String, i32)> {
        let rows = model.scan(&keys(prefix), &[]).unwrap().into_iter();
        rows.filter(|row| row.1.uses != 0).map(|(word, e)| (String::from_utf16(&word).unwrap(), e.uses)).collect()
    };
    for (i, (name, prefix)) in tables.iter().enumerate() {
        assert_eq!(uses(&mut model, prefix), [(words[i % 3].to_string(), 1)], "{name}");
        assert_eq!(model.scan(&two(prefix), &[]).unwrap(), [(wide("明日"), Entry { base: -100.0, uses: 1, order: -1 })], "{name}");
    }
    // Another word for the same keys of cj5 replaces only the word of cj5.
    model.learn(&[(&keys("#cj5/"), &wide("鳴")), (&two("#cj5/"), &wide("鳴日"))], 0, ANY_GENERATION).unwrap();
    for (i, (name, prefix)) in tables.iter().enumerate() {
        let word = if *name == "cj5" { "鳴" } else { words[i % 3] };
        assert_eq!(uses(&mut model, prefix), [(word.to_string(), 1)], "{name}");
        let phrase = Phrase::stored_in(Table::named(name), &units).unwrap();
        assert_eq!(phrase.state(&mut model.db), Ok(State::Added), "{name}");
    }
}

/// The next words from one database with the model, the learning, and Phrase.cin
#[test]
fn the_next_words_of_one_database() {
    let folder = Fixture::new();
    let mut model = Model::open(&folder.database("dime.db"), "", false, false).unwrap();
    let next = |model: &mut Model, text: &str, last: usize, limit: usize| -> Vec<String> {
        let found = model.next(&wide(text), last, &[], limit).unwrap();
        found.iter().map(|one| format!("{}{}{}", String::from_utf16_lossy(&one.text), one.before, one.kind)).collect()
    };
    for sql in [
        c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天',-3,0,NULL),('','天空',-4,0,NULL),('','天使',NULL,0,NULL),('天','的',-0.5,0,NULL)",
        c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','今天',-3,0,NULL),('今天','天氣',-1,0,NULL),('今天','的',-0.5,0,NULL)",
    ] {
        model.db.execute(sql, &[]).unwrap();
    }
    // The digits are `before` and `kind`.
    assert_eq!(next(&mut model, "今天", 2, 10), ["的28", "天氣28", "氣14", "空14"]);
    // Phrase.cin has the value of the last text of a short list, and one use moves a text only a little.
    model.sync(&wide("天"), &[&wide("馬行空"), &wide("空")]).unwrap();
    model.learn(&[(&wide("天"), &wide("的"))], 0, -1).unwrap();
    assert_eq!(next(&mut model, "天", 1, 10), ["氣14", "的19", "馬行空16", "空16"]);
    // LIME removed a phrase. The mark is in the row with the keys.
    model.db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0fu4','天氣',NULL,0,-2),('@','天空',NULL,0,-2)", &[]).unwrap();
    model.cache.clear();
    assert_eq!(next(&mut model, "天", 1, 10), ["的19", "馬行空16"]);
    // The host can have a transaction open. Then the function does not end it.
    model.begin().unwrap();
    assert_eq!(next(&mut model, "天", 1, 1), ["的19"]);
    assert!(model.reading);
    model.end().unwrap();
    assert!(model.valid && !model.reading);
}

#[test]
fn the_first_copy_never_replaces_a_file() {
    let folder = Fixture::new();
    let read = |name: &str| fs::read(folder.path(name)).unwrap();
    for name in ["seed", "other", "live"] {
        fs::write(folder.path(name), name.repeat(100_000)).unwrap();
    }
    assert!(super::rename_new(folder.path("other").as_ref(), folder.path("live").as_ref()).is_err());
    assert_eq!((read("other"), read("live")), ("other".repeat(100_000).into(), "live".repeat(100_000).into()));
    // The file of the user stays, also if the caller did not see it.
    initialize(folder.path("live").as_ref(), folder.path("seed").as_ref()).unwrap();
    assert_eq!(read("live"), "live".repeat(100_000).as_bytes());
    assert!(initialize(folder.path("no.db").as_ref(), folder.path("missing").as_ref()).is_err());
    // No temporary file stays.
    let mut names: Vec<_> = fs::read_dir(&folder.0).unwrap().map(|file| file.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["live", "other", "seed"]);
}

/// The rows of the usual test, one next word, a phrase that the user removed, and the decisions of LIME
fn next_file(folder: &Fixture) -> String {
    let path = folder.database("lime.db");
    let db = Connection::open(&path, false).unwrap();
    db.execute(
        c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天',-2,0,NULL),('','天空',-3,0,NULL),('','天下',-3.5,0,NULL),('天','的',-0.5,0,NULL),('天','使',-1,0,NULL),
        ('@ab','天空',NULL,0,-2)",
        &[],
    )
    .unwrap();
    path
}

#[test]
fn the_next_words_come_from_the_file_and_from_the_host() {
    let tmp = Fixture::new();
    let path = next_file(&tmp);
    let mut model = Model::open(&path, "", true, false).unwrap();
    let list = |model: &mut Model, own: &[next::Pair], limit| -> Vec<String> {
        model.next(&wide("今天"), 1, own, limit).unwrap().iter().map(|one| String::from_utf16(&one.text).unwrap()).collect()
    };
    // The user removed 天空.
    assert_eq!(list(&mut model, &[], 10), ["的", "氣", "使", "下"]);
    assert_eq!(list(&mut model, &[], 2), ["的", "氣"]);
    let own = [next::Pair { word: wide("晴"), before: 1, uses: 0 }];
    // The model does not know 晴. It has the value of the last text here, because the list is short.
    assert_eq!(list(&mut model, &own, 10), ["的", "氣", "使", "晴", "下"]);
    // Another program deletes and adds a pair. The next call sees it, also in a file that this program cannot write.
    let other = Connection::open(&path, false).unwrap();
    other.execute(c"CREATE TABLE pair_decision(first TEXT, second TEXT, removed INTEGER, time INTEGER, PRIMARY KEY(first,second)) WITHOUT ROWID", &[]).unwrap();
    other.execute(c"INSERT INTO pair_decision VALUES('天','氣',1,5),('天','😀',0,5)", &[]).unwrap();
    assert_eq!(list(&mut model, &[], 10), ["的", "使", "😀", "下"]);
}

/// The build of the supplied model can leave out a pair. The program has no list and no rule for it, so the user teaches it as each
/// other pair.
#[test]
fn a_pair_that_the_supplied_model_left_out_is_learned_from_the_user() {
    let tmp = Fixture::new();
    let path = next_file(&tmp);
    let mut model = Model::open(&path, "", false, false).unwrap();
    let list = |model: &mut Model| -> Vec<String> {
        model.next(&wide("今天"), 1, &[], 1000).unwrap().iter().map(|one| String::from_utf16(&one.text).unwrap()).collect()
    };
    let typed = |model: &mut Model, word: &str, times: usize| {
        for _ in 0..times {
            assert_eq!(model.typed_next(&wide("今天"), &wide(word), ANY_GENERATION), Ok(true));
        }
    };
    assert_eq!(list(&mut model), ["的", "氣", "使", "下"]);
    // The score decides the place, and nothing else. 使 is in the model. 晴 and 籟 are not.
    // One use can be an accident, so it has the last place.
    typed(&mut model, "晴", 1);
    assert_eq!(list(&mut model), ["的", "氣", "使", "下", "晴"]);
    typed(&mut model, "籟", 3);
    let found = list(&mut model);
    let place = |word: &str| found.iter().position(|one| one == word).unwrap();
    assert!(place("籟") < place("晴") && place("的") < place("籟"), "{found:?}");
    typed(&mut model, "晴", 200);
    assert_eq!(list(&mut model)[0], "晴");
}

/// 智慧選字 reads each row with the keys and the texts of the units. The typed pairs have their own context.
#[test]
fn typed_pairs_do_not_change_the_rows_of_smart_selection() {
    let tmp = Fixture::new();
    let path = next_file(&tmp);
    let mut model = Model::open(&path, "", false, false).unwrap();
    let read = |model: &mut Model| {
        let contexts = ["", "天", "今天", "OK", "😀", "@wu0", "@ab", "@", "~天", "*wu0", "+wu0", "^", "@>"];
        let heads = ["", "天", "今", "O", "😀"];
        let rows: Vec<_> = contexts.iter().flat_map(|c| heads.map(|h| (c, h))).map(|(c, h)| model.scan(&wide(c), &wide(h)).unwrap()).collect();
        let words: Vec<_> = contexts.iter().flat_map(|c| ["氣", "天", "天氣", "使", "OK", "😀"].map(|w| (c, w))).map(|(c, w)| model.lookup(&wide(c), &wide(w)).unwrap()).collect();
        (rows, words)
    };
    let before = read(&mut model);
    for _ in 0..50 {
        for word in ["氣", "使", "天", "天氣", "OK", "😀"] {
            assert_eq!(model.typed_next(&wide("今天"), &wide(word), ANY_GENERATION), Ok(true));
            assert_eq!(model.picked_next(&wide("今天OK"), 2, &wide(word), 0, ANY_GENERATION), Ok(true));
            assert_eq!(model.picked_next(&wide("今天😀"), 1, &wide(word), 0, ANY_GENERATION), Ok(true));
        }
    }
    assert_eq!(read(&mut model), before);
    // A pick is a decision of the user, so 智慧選字 sees it.
    assert_eq!(model.picked_next(&wide("今天"), 1, &wide("使"), next::FOLLOWING, ANY_GENERATION), Ok(true));
    assert_ne!(read(&mut model), before);
}
