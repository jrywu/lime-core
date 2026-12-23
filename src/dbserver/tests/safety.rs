//! Several processes read and learn while other processes restore. The parent also stops restores
//! at random times. All processes use the functions of the product.
//!
//! The normal test uses a small database. Run the complete test with the supplied database:
//!   $env:LIME_TEST_SEED = '<path>\lime.db'
//!   cargo test --release --all-features safety_with_the_supplied -- --ignored --nocapture
use super::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};

const FIRST: &str = "!probe";
const LAST: &str = "\u{fffd}probe";
/// The supplied database has no word with this private character.
const LEARNED: &str = "\u{e000}";
const ROWS: usize = 400;
/// The other processes read and learn without a pause. On a slow computer with 4 processors, 24 of 558 runs had a
/// restore that waited more than 3 seconds, and each further second made such a wait three times less frequent.
const WAIT: Duration = Duration::from_secs(60);

/// Give the probe rows at three places of the database file one value.
fn mark(path: &Path, value: i32) {
    let mut db = open(path);
    let value = wide(&value.to_string());
    db.write(|db| {
        for context in [FIRST, LAST] {
            for i in 0..ROWS {
                let word = wide(&format!("{i:04}{}", "x".repeat(60)));
                db.query(
                    c"INSERT INTO ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
                    ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore",
                    &[&wide(context), &word, &value],
                )?
                .finish()?;
            }
        }
        db.execute(
            c"UPDATE ngram SET userscore=CAST(? AS INTEGER) WHERE context='' AND word>='一' AND word<'丁'",
            &[&value],
        )
    })
    .unwrap();
}

/// Read three places and all learned rows in one transaction, as a key press does.
/// The result is the generation, the value of the probe rows, and a problem.
fn look(model: &mut Model) -> std::result::Result<(i32, i32, Option<String>), i32> {
    model.begin()?;
    let result = (|| {
        let mut found = HashSet::new();
        for (context, head) in [(FIRST, ""), ("", "一"), (LAST, "")] {
            for (_, entry) in model.scan(&wide(context), &wide(head))? {
                found.insert(entry.uses);
            }
        }
        let current = format!("{LEARNED}{}-", model.generation);
        let old = model
            .scan(&[], &wide(LEARNED))?
            .iter()
            .filter(|(word, _)| !String::from_utf16_lossy(word).starts_with(&current))
            .count();
        let problem = if found.len() != 1 {
            Some(format!("mixed data {found:?} in generation {}", model.generation))
        } else {
            (old != 0).then(|| format!("{old} old learned rows in generation {}", model.generation))
        };
        Ok((model.generation, found.into_iter().next().unwrap_or(-1), problem))
    })();
    let _ = model.end();
    result
}

/// Open the live database. An open waits only 30 ms for the other processes, and an application opens it again at
/// the next key.
fn open_live(live: &str) -> Model {
    let end = Instant::now() + WAIT;
    loop {
        match Model::open(live, "", false, false) {
            Err(5) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            result => return result.unwrap_or_else(|e| panic!("the model did not open: SQLite error {e}")),
        }
    }
}

fn worker(role: &str, live: &str, root: &Path, name: &str) {
    let mut model = open_live(live);
    let (mut ok, mut busy, mut stale, mut longest) = (0, 0, 0, 0.0f64);
    let (mut bad, mut acks, mut seen) = (Vec::new(), Vec::new(), HashMap::new());
    let mut last = Instant::now();
    let mut number = 0;
    while !root.join("stop").exists() {
        let result = if role == "reader" {
            look(&mut model).map(|(generation, value, problem)| {
                bad.extend(problem);
                seen.insert(generation.to_string(), value);
            })
        } else {
            // The user sees candidates, waits, and selects one. The learning comes later.
            model.begin().map(|()| (model.generation, model.end())).and_then(|(generation, _)| {
                std::thread::sleep(Duration::from_millis(20));
                number += 1;
                let word = format!("{LEARNED}{generation}-{name}-{number}");
                model.learn(&[(&[], &wide(&word))], 1, generation).map(|()| acks.push((generation, word)))
            })
        };
        match result {
            Ok(()) => {
                ok += 1;
                longest = longest.max(last.elapsed().as_secs_f64() * 1000.0);
                last = Instant::now();
            }
            Err(OUTDATED) => stale += 1,
            Err(5 | 6) => busy += 1,
            Err(e) => bad.push(format!("SQLite error {e}")),
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let result = json!({"role": role, "ok": ok, "busy": busy, "stale": stale, "longest": longest,
        "bad": bad, "acks": acks, "seen": seen});
    fs::write(root.join(format!("{name}.json")), result.to_string()).unwrap();
}

#[test]
fn safety_child() {
    let Ok(role) = std::env::var("LIME_SAFETY_ROLE") else {
        return;
    };
    let root = PathBuf::from(std::env::var("LIME_RESTORE_ROOT").unwrap());
    let live = root.join("data/lime.db");
    let name = std::env::var("LIME_SAFETY_NAME").unwrap();
    worker(&role, live.to_str().unwrap(), &root, &name);
}

/// A different sequence for each run. The test needs no uniform distribution.
fn random(limit: f64) -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let value = std::hash::RandomState::new().build_hasher().finish();
    value as f64 / u64::MAX as f64 * limit
}

/// A restore in a separate process, with its output.
struct Restore {
    child: Child,
    output: BufReader<std::process::ChildStdout>,
    /// The file with the text of an error
    errors: PathBuf,
}

/// Start a restore and wait until it reaches the step.
fn start(computer: &Computer, file: &Path, step: &str) -> Restore {
    let errors = computer.path("restore-errors.txt");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dbserver::tests::child_process", "--nocapture"])
        .env("LIME_RESTORE_CHILD", file)
        .env("LIME_RESTORE_ROOT", &computer.root.0)
        .env("LIME_SIGNAL_AT", step)
        .env("LIME_BUSY_WAIT", WAIT.as_secs().to_string())
        .stdout(Stdio::piped())
        .stderr(File::create(&errors).unwrap())
        .spawn()
        .unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let mut restore = Restore { child, output, errors };
    restore.wait(step);
    restore
}

impl Restore {
    fn wait(&mut self, step: &str) {
        let mut line = String::new();
        while !line.contains(&format!("step {step}.")) {
            line.clear();
            if self.output.read_line(&mut line).unwrap() == 0 {
                self.fail(&format!("the restore ended before {step}"));
            }
        }
    }

    /// Wait for the end of a complete restore.
    fn finish(mut self) {
        io::copy(&mut self.output, &mut io::sink()).unwrap();
        if !self.child.wait().unwrap().success() {
            self.fail("the restore failed");
        }
    }

    fn fail(&mut self, text: &str) -> ! {
        let status = self.child.wait().unwrap();
        panic!("{text}: {status}\n{}", fs::read_to_string(&self.errors).unwrap_or_default());
    }
}

/// A failed test must not leave its processes behind.
struct Workers(Vec<Child>);

impl Drop for Workers {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn scenario(seed: Option<&Path>, complete: usize, stopped: usize) {
    let computer = Computer::new(&[("天氣", 2), ("一", 0), ("一天", 0)]);
    let live = computer.path("data/lime.db");
    if let Some(seed) = seed {
        fs::copy(seed, &live).unwrap();
    }
    let mut files = Vec::new();
    for value in [1, 2] {
        mark(&live, value);
        files.push(computer.path(&format!("{value}.limedb")));
        computer.backup(&files[value as usize - 1]).0.unwrap();
    }
    let size = fs::metadata(&live).unwrap().len();
    let roles = ["reader"; 6].into_iter().chain(["learner"; 3]);
    let mut workers = Workers(roles
        .enumerate()
        .map(|(i, role)| {
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "dbserver::tests::safety::safety_child"])
                .env("LIME_SAFETY_ROLE", role)
                .env("LIME_SAFETY_NAME", format!("p{i}"))
                .env("LIME_RESTORE_ROOT", &computer.root.0)
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect());
    std::thread::sleep(Duration::from_millis(300));
    let mut model = open_live(live.to_str().unwrap());
    let mut inspect = || {
        let end = Instant::now() + WAIT;
        let (generation, value, problem) = loop {
            match look(&mut model) {
                Err(5) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                result => break result.unwrap(),
            }
        };
        assert_eq!(problem, None);
        let mut db = open(&live);
        // The other processes continue to write.
        db.execute(c"PRAGMA busy_timeout=60000", &[]).unwrap();
        assert!(intact(&mut db).unwrap());
        (generation, value)
    };
    let mut state = inspect();
    let (mut all, mut write) = (Vec::new(), Vec::new());
    for i in 0..complete {
        let begin = Instant::now();
        let mut restore = start(&computer, &files[i % 2], "generation-staged");
        let change = Instant::now();
        restore.wait("database-restored");
        write.push(change.elapsed().as_secs_f64() * 1000.0);
        restore.finish();
        all.push(begin.elapsed().as_secs_f64() * 1000.0);
        let next = inspect();
        assert_eq!(next, (state.0 + 1, i as i32 % 2 + 1));
        state = next;
    }
    let shortest = |v: &[f64]| v.iter().copied().fold(f64::MAX, f64::min);
    let (mut old, mut new, mut journals) = (0, 0, 0);
    for i in 0..stopped {
        // Most stops are in the short time when the restore changes the live database.
        let (step, limit) = if i % 4 == 0 {
            ("restore-prepared", shortest(&all))
        } else {
            ("generation-staged", shortest(&write) * 1.2)
        };
        let mut restore = start(&computer, &files[i % 2], step);
        std::thread::sleep(Duration::from_secs_f64(random(limit) / 1000.0));
        let _ = restore.child.kill();
        restore.child.wait().unwrap();
        journals += usize::from(fs::metadata(live.with_extension("db-journal")).is_ok_and(|m| m.len() > 0));
        let next = inspect();
        if next == state {
            old += 1;
        } else {
            assert_eq!(next, (state.0 + 1, i as i32 % 2 + 1), "neither old nor new data");
            new += 1;
        }
        state = next;
    }
    std::thread::sleep(Duration::from_millis(300));
    fs::write(computer.path("stop"), "").unwrap();
    for worker in &mut workers.0 {
        assert!(worker.wait().unwrap().success());
    }
    let results: Vec<Value> = (0..workers.0.len())
        .map(|i| serde_json::from_slice(&fs::read(computer.path(&format!("p{i}.json"))).unwrap()).unwrap())
        .collect();
    let sum = |role: &str, key: &str| -> i64 {
        results.iter().filter(|r| r["role"] == role).map(|r| r[key].as_i64().unwrap()).sum()
    };
    let mut values = HashMap::new();
    let (mut lost, mut expected) = (0, 0);
    for result in &results {
        assert_eq!(result["bad"], json!([]), "{}", result["role"]);
        // All processes see the same data in one generation.
        for (generation, value) in result["seen"].as_object().unwrap() {
            assert_eq!(values.entry(generation.clone()).or_insert(value.clone()), value);
        }
        for ack in result["acks"].as_array().unwrap() {
            if ack[0] == state.0 {
                expected += 1;
                lost += i32::from(uses(&live, ack[1].as_str().unwrap()) != 1);
            }
        }
    }
    let longest = results
        .iter()
        .filter(|r| r["role"] == "reader")
        .map(|r| r["longest"].as_f64().unwrap())
        .fold(0.0, f64::max);
    println!(
        "database {:.1} MB; {complete} restores, total {:.0} to {:.0} ms, live write {:.0} to {:.0} ms",
        size as f64 / 1e6,
        shortest(&all),
        all.iter().copied().fold(0.0, f64::max),
        shortest(&write),
        write.iter().copied().fold(0.0, f64::max),
    );
    println!("{stopped} stopped restores: {old} old data, {new} new data, {journals} with an open journal");
    println!(
        "reads {} ok, {} busy, longest time without a read {longest:.0} ms",
        sum("reader", "ok"),
        sum("reader", "busy")
    );
    println!(
        "learning {} ok, {} busy, {} discarded after a restore, {lost} of {expected} lost",
        sum("learner", "ok"),
        sum("learner", "busy"),
        sum("learner", "stale")
    );
    assert_eq!(lost, 0);
    assert!(sum("reader", "ok") > 0 && sum("learner", "ok") > 0);
}

/// A control: the inspection finds data of two states.
#[test]
fn the_inspection_finds_mixed_data() {
    let computer = Computer::new(&[("天氣", 2), ("一天", 0)]);
    let live = computer.path("data/lime.db");
    mark(&live, 1);
    let mut model = Model::open(live.to_str().unwrap(), "", false, false).unwrap();
    assert_eq!(look(&mut model), Ok((0, 1, None)));
    let mut db = open(&live);
    db.execute(c"UPDATE ngram SET userscore=2 WHERE context='!probe'", &[]).unwrap();
    assert!(look(&mut model).unwrap().2.unwrap().starts_with("mixed data"));
    mark(&live, 2);
    db.execute(c"INSERT INTO ngram(context,word,userscore) VALUES('','0-p1-1',1)", &[]).unwrap();
    assert_eq!(look(&mut model), Ok((0, 2, None)));
    set_generation(&mut db, 1).unwrap();
    assert!(look(&mut model).unwrap().2.unwrap().starts_with("1 old learned"));
}

#[test]
fn safety_with_a_small_database() {
    scenario(None, 3, 12);
}

#[test]
#[ignore = "needs LIME_TEST_SEED and a release build"]
fn safety_with_the_supplied_database() {
    let seed = std::env::var("LIME_TEST_SEED").expect("LIME_TEST_SEED");
    let count = |name: &str, value| std::env::var(name).map_or(value, |v| v.parse().unwrap());
    let (complete, stopped) = (count("LIME_TEST_RESTORES", 8), count("LIME_TEST_STOPS", 24));
    scenario(Some(Path::new(&seed)), complete, stopped);
}
