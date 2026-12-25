//! Random work with the two files of iOS, compared with a simple model. The model counts each use one time and knows no run, no
//! number, and no part. The limits are small, so the rare states come often.
//!
//! The normal test runs a few sequences with a fixed start value. For a long run, set LIME_LEARN_SEQUENCES to their number, and
//! LIME_LEARN_START to the start value of the first one. A failure prints its start value and its work.
use super::*;

/// These words have only uses, so their number is exact.
const COUNTED: [&str; 4] = ["天氣", "你好", "公園", "朋友"];
/// The user adds and removes these words. The model has their mark.
const DECIDED: [&str; 3] = ["明天", "今天", "喜歡"];

pub struct Numbers(u64);

impl Numbers {
    pub fn new(start: u64) -> Self {
        Self(start.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }
}

/// What both files must have at the end
#[derive(Clone, Debug, Default, PartialEq)]
struct Truth {
    uses: [i32; COUNTED.len()],
    /// 0 is no mark.
    marks: [i32; DECIDED.len()],
}

struct World {
    folder: Fixture,
    keyboard: String,
    app: String,
    truth: Truth,
    numbers: Numbers,
    /// Copies of the app for a restore
    backups: Vec<String>,
    /// Copies of both files from the same time line, for a restored phone
    phones: Vec<[String; 2]>,
    /// Restored phones have two known cases that count two times. They need small limits, so these sequences have large ones.
    restores_phones: bool,
    has_copy: bool,
    /// The app lost the file of this copy.
    lost_copy: bool,
    /// The user changed nothing in the app after the copy.
    fresh: bool,
    /// The last change of the user for this word was in the keyboard, and the app accepts it. An older copy must not undo it.
    holds: [bool; DECIDED.len()],
    /// A restored phone made no transfer yet. The two files can be from different moments, so no rule tells which change is later.
    uncertain: bool,
    files: usize,
    /// The clock. Each step has its own second, because a later decision has a later time.
    now: i32,
    log: Vec<String>,
}

fn mark_of(path: &str, word: &str) -> i32 {
    number(path, &format!("SELECT coalesce((SELECT max(customorder) FROM ngram WHERE substr(context,1,1)='@' AND word='{word}'),0)"))
}

fn content(path: &str) -> Truth {
    Truth { uses: COUNTED.map(|word| uses(path, word)), marks: DECIDED.map(|word| mark_of(path, word)) }
}

fn generation(path: &str) -> i32 {
    common::generation(&mut open_file(path)).unwrap()
}

impl World {
    fn new(start: u64) -> Self {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        let mut numbers = Numbers::new(start);
        let restores_phones = numbers.below(3) == 0;
        let part = 2 + numbers.below(4);
        LIMITS.set(Some(if restores_phones { (part, LONGEST_LIST, RUNS) } else { (part, 6 + 4 * numbers.below(2) as i32, part as i32 + 1) }));
        let mut world = Self {
            folder, keyboard, app, truth: Truth::default(), numbers, backups: vec![], phones: vec![], restores_phones, has_copy: false, lost_copy: false, fresh: false,
            holds: [false; DECIDED.len()], uncertain: false, files: 0, now: 1000,
            log: vec![],
        };
        world.new_process();
        world
    }

    fn new_process(&mut self) {
        self.files += 1;
        process(&format!("p{}-", self.files));
    }

    fn new_path(&mut self) -> String {
        self.files += 1;
        self.folder.path(&format!("file{}.db", self.files))
    }

    /// The generation of the app that the keyboard follows
    fn seen(&self) -> i32 {
        let mut db = open_file(&self.keyboard);
        if exists(&db, "main", "lime_core").unwrap() { seen(&mut db).unwrap().0 } else { NO_APP }
    }

    /// The keyboard knows the last reset or restore, or it has no app yet. Otherwise its changes are from before the reset.
    /// A new file of the app has a smaller generation, and it gets everything.
    fn follows(&self) -> bool {
        let seen = self.seen();
        seen == NO_APP || seen >= generation(&self.app)
    }

    /// The revision of the app that a change in the keyboard has when it arrives there
    fn revision(&self) -> i32 {
        let (mut keyboard, mut app) = (open_file(&self.keyboard), open_file(&self.app));
        let (at, revision) = seen(&mut keyboard).unwrap();
        let (known, there) = (get(&mut keyboard, APP_NAME).unwrap(), app_name(&mut app).unwrap());
        let last = if exists(&app, "main", "lime_core").unwrap() { get_number(&mut app, REVISION).unwrap() } else { 0 };
        let other = at != NO_APP && (at != common::generation(&mut app).unwrap() || known.is_some() && known != there);
        if other { 0 } else { revision.min(last) }
    }

    /// The app has a new file, and the keyboard sent nothing to it yet. The next transfer sends each mark with its time.
    fn new_file(&self) -> bool {
        let (mut keyboard, mut app) = (open_file(&self.keyboard), open_file(&self.app));
        let (at, _) = seen(&mut keyboard).unwrap();
        let (known, there) = (get(&mut keyboard, APP_NAME).unwrap(), app_name(&mut app).unwrap());
        let generation = common::generation(&mut app).unwrap();
        at != NO_APP && (at > generation || at == generation && known.is_some() && known != there)
    }

    /// The keyboard has a part of the old rows.
    fn clears(&self) -> bool {
        let db = open_file(&self.keyboard);
        exists(&db, "main", "lime_core").unwrap()
            && count(&db, "SELECT count(*) FROM lime_core WHERE key='learning_taking' AND value LIKE '% reset %'").unwrap() > 0
    }

    /// The uses that wait in the keyboard and that the app does not have
    fn waiting_uses(&self) -> [i32; COUNTED.len()] {
        let (keyboard, mut app) = (open_file(&self.keyboard), open_file(&self.app));
        let mut uses = [0; COUNTED.len()];
        if exists(&keyboard, "main", "learn_waiting").unwrap() {
            for row in read(&keyboard, "SELECT run,number,word,uses FROM learn_waiting WHERE kind=1") {
                let row: Vec<&str> = row.split('|').collect();
                if let Some(i) = COUNTED.iter().position(|word| *word == row[2])
                    && row[1].parse::<i32>().unwrap() > taken(&mut app, &wide(row[0])).unwrap()
                {
                    uses[i] += row[3].parse::<i32>().unwrap();
                }
            }
        }
        uses
    }

    /// The keyboard without an app sends all of its uses later.
    fn own_uses(&self) -> Truth {
        if self.seen() == NO_APP { content(&self.keyboard) } else { Truth::default() }
    }

    fn join_own(&mut self, app: Truth) {
        let own = self.own_uses();
        self.truth = app;
        for (all, own) in self.truth.uses.iter_mut().zip(own.uses) {
            *all += own;
        }
        for (all, own) in self.truth.marks.iter_mut().zip(own.marks) {
            // The first change of a keyboard without an app has the revision 0.
            if own != 0 && *all == 0 {
                *all = own;
            }
        }
    }

    /// Another file came, so the decisions and the copy are from before it.
    fn other_file(&mut self) {
        self.phones.clear();
        self.holds = [false; DECIDED.len()];
        self.fresh = false;
    }

    /// Do this work, and stop it at a random place in one of four cases. Return false after a stop.
    fn stoppable(&mut self, name: &str, work: impl FnOnce(&Self) -> Result<()>) -> bool {
        if self.numbers.below(4) > 0 {
            work(self).unwrap();
            return true;
        }
        let mut left = 1 + self.numbers.below(12);
        let result = hooked(move |_| { left -= 1; if left == 0 { Err(STOP) } else { Ok(()) } }, || work(self));
        assert!(result.is_ok() || result == Err(STOP), "{name} {result:?}");
        if result.is_err() {
            self.log.push("stop".into());
            self.new_process();
        }
        result.is_ok()
    }

    fn step(&mut self) {
        self.now += 1;
        TIME.set(Some(self.now));
        let mut choice = self.numbers.below(100);
        if self.restores_phones && (88..95).contains(&choice) {
            choice += 6;
        }
        let decided = self.numbers.below(DECIDED.len());
        let once = self.numbers.below(2) == 0;
        let call = |work: &dyn Fn() -> Result<bool>| if once { work().map(|_| ()) } else { all(work) };
        let copy = self.folder.path("copy.db");
        let text = match choice {
            0..40 => {
                let words: Vec<usize> = (0..1 + self.numbers.below(3)).map(|_| self.numbers.below(COUNTED.len())).collect();
                let follows = self.follows();
                learn(&self.keyboard, &words.iter().map(|&i| COUNTED[i]).collect::<Vec<_>>());
                if follows {
                    words.iter().for_each(|&i| self.truth.uses[i] += 1);
                }
                format!("learn {words:?}")
            }
            40..46 => {
                // A use of a removed word changes no mark.
                learn(&self.keyboard, &[DECIDED[decided]]);
                format!("use {decided}")
            }
            46..54 => {
                let word = DECIDED[decided];
                let known = {
                    let mut app = open_file(&self.app);
                    if exists(&app, "main", "learn_changed").unwrap() {
                        let mut stmt = app.query(c"SELECT revision FROM learn_changed WHERE word=?", &[&wide(word)]).unwrap();
                        if stmt.next().unwrap() { stmt.int(0) } else { 0 }
                    } else {
                        0
                    }
                };
                let follows = self.follows();
                change(&self.keyboard, word, once, Side::Keyboard);
                let revision = self.revision();
                // The app has a change that the keyboard did not see. Then the change in the app counts. In a new file of the app, the
                // later change counts.
                self.holds[decided] = follows && (revision >= known || self.new_file()) && !self.uncertain;
                if self.uncertain {
                    self.truth.marks[decided] = i32::MIN;
                } else if self.holds[decided] {
                    self.truth.marks[decided] = if once { BLOCKED } else { phrases::ADDED };
                }
                format!("keyboard {decided} {once}, revision {revision}, app {known}")
            }
            54..60 => {
                change(&self.app, DECIDED[decided], once, Side::App);
                self.holds[decided] = false;
                self.fresh = false;
                self.truth.marks[decided] = match (self.uncertain, once) {
                    (true, _) => i32::MIN,
                    (_, true) => BLOCKED,
                    _ => phrases::ADDED,
                };
                format!("app {decided} {once}")
            }
            60..74 => {
                if self.stoppable("transfer", |world| call(&|| transfer(&world.keyboard, &world.app))) {
                    self.uncertain = false;
                }
                format!("transfer {once}")
            }
            74..80 => {
                std::fs::copy(&self.app, &copy).unwrap();
                (self.has_copy, self.lost_copy, self.fresh) = (true, false, true);
                "copy".into()
            }
            80..90 if self.has_copy => {
                let alone = self.seen() == NO_APP;
                // The copy is from a new file of the app that this keyboard did not send anything yet. The keyboard then keeps its own
                // changes until the next transfer.
                let known = get(&mut open_file(&self.keyboard), APP_NAME).ok().flatten();
                let new_file = known.is_some() && known != app_name(&mut open_file(&copy)).unwrap();
                let done = self.stoppable("take", |world| call(&|| take(&copy, &world.keyboard)));
                if alone && !self.follows() {
                    // The first copy that this keyboard saw is from before a restore or a reset, so its uses are too.
                    self.truth = content(&self.app);
                    self.holds = [false; DECIDED.len()];
                }
                if done && !once && self.fresh && !new_file {
                    let found = content(&self.keyboard).marks;
                    for (i, &mark) in self.truth.marks.iter().enumerate().filter(|(_, mark)| **mark != i32::MIN) {
                        assert_eq!(found[i], mark, "the mark {i} after the copy");
                    }
                }
                format!("take {once}")
            }
            90..92 => {
                self.new_process();
                "process".into()
            }
            92 => {
                let path = self.new_path();
                std::fs::copy(&self.app, &path).unwrap();
                self.backups.push(path);
                "backup".into()
            }
            93 => {
                reset(&self.app).unwrap();
                self.join_own(Truth::default());
                self.other_file();
                "reset".into()
            }
            94 if !self.backups.is_empty() => {
                let backup = self.backups[self.numbers.below(self.backups.len())].clone();
                let path = self.new_path();
                std::fs::copy(&backup, &path).unwrap();
                restored(&path, &self.app).unwrap();
                std::fs::copy(&path, &self.app).unwrap();
                self.join_own(content(&self.app));
                self.other_file();
                "restore".into()
            }
            95 => {
                // The keyboard loses its file. The app keeps what it has. A copy can have no more than the app.
                std::fs::remove_file(&self.keyboard).unwrap();
                file(&self.folder, "keyboard.db");
                // The copy of a lost file brings words back that both files lost. This is good, but the model does not have it.
                self.has_copy &= !self.lost_copy;
                self.truth = content(&self.app);
                self.other_file();
                "new keyboard".into()
            }
            96 if !self.clears() => {
                // As above, for a copy with something that this keyboard never saw
                if self.has_copy {
                    let known = get(&mut open_file(&self.keyboard), APP_NAME).ok().flatten();
                    let (own, there) = (content(&self.keyboard), content(&copy));
                    self.has_copy = known.is_some() && known == app_name(&mut open_file(&copy)).unwrap()
                        && own.marks == there.marks && (0..COUNTED.len()).all(|i| own.uses[i] >= there.uses[i]);
                    self.lost_copy = true;
                }
                std::fs::remove_file(&self.app).unwrap();
                file(&self.folder, "app.db");
                self.truth = content(&self.keyboard);
                self.other_file();
                "new app".into()
            }
            97 if self.restores_phones && !self.clears() => {
                let pair = [self.new_path(), self.new_path()];
                std::fs::copy(&self.keyboard, &pair[0]).unwrap();
                std::fs::copy(&self.app, &pair[1]).unwrap();
                self.phones.push(pair);
                "phone".into()
            }
            98.. if !self.phones.is_empty() => {
                // The two files of a restored phone can be from different moments.
                let (one, two) = (self.numbers.below(self.phones.len()), self.numbers.below(self.phones.len()));
                std::fs::copy(&self.phones[one][0], &self.keyboard).unwrap();
                std::fs::copy(&self.phones[two][1], &self.app).unwrap();
                std::fs::copy(&self.app, &copy).unwrap();
                (self.has_copy, self.lost_copy) = (true, false);
                self.new_process();
                // The app has the uses of its own file and the ones that wait and did not arrive there. The keyboard can have more.
                let (keyboard, app) = (content(&self.keyboard), content(&self.app));
                let new = self.waiting_uses();
                self.truth.uses = std::array::from_fn(|i| keyboard.uses[i].max(app.uses[i] + new[i]));
                // No rule tells which mark is later. Both files must only be equal.
                self.truth.marks = [i32::MIN; DECIDED.len()];
                self.other_file();
                self.uncertain = true;
                "restored phone".into()
            }
            _ => return,
        };
        self.log.push(text);
        for i in (0..DECIDED.len()).filter(|&i| self.holds[i]) {
            assert_eq!(mark_of(&self.keyboard, DECIDED[i]), self.truth.marks[i], "the decision {i}");
        }
        // No use counts two times.
        let app = content(&self.app);
        assert!((0..COUNTED.len()).all(|i| app.uses[i] <= self.truth.uses[i]), "app {app:?}, {:?}", self.truth);
        if self.follows() && !self.clears() && self.seen() != NO_APP {
            let keyboard = content(&self.keyboard);
            assert!((0..COUNTED.len()).all(|i| keyboard.uses[i] <= self.truth.uses[i]), "keyboard {keyboard:?}, {:?}", self.truth);
        }
    }

    /// Exchange everything. Then both files have the content of the model.
    fn settle(&mut self) {
        for _ in 0..2 {
            send(&self.keyboard, &self.app);
            bring(&self.folder, &self.app, &self.keyboard);
        }
        (self.has_copy, self.lost_copy, self.fresh) = (true, false, true);
        self.uncertain = false;
        let (keyboard, app) = (content(&self.keyboard), content(&self.app));
        for (i, mark) in self.truth.marks.iter_mut().enumerate().filter(|(_, mark)| **mark == i32::MIN) {
            *mark = app.marks[i];
        }
        assert_eq!((&keyboard, &app), (&self.truth, &self.truth));
        assert_eq!(number(&self.keyboard, "SELECT count(*) FROM learn_waiting"), 0);
        // Both files have the same time for each decision, and no text without a decision.
        for (i, word) in DECIDED.iter().enumerate() {
            let times = [&self.keyboard, &self.app].map(|path| time_of(path, word));
            assert_eq!(times[0], times[1], "the time {i}");
            assert_eq!(times[0] > 0, app.marks[i] != 0, "the time {i}: {times:?}");
        }
    }
}

fn sequence(start: u64) {
    let mut world = World::new(start);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..3 {
            for _ in 0..25 {
                world.step();
            }
            world.settle();
            world.log.push("settle".into());
        }
    }));
    HOOK.take();
    LIMITS.set(None);
    TIME.set(None);
    assert!(result.is_ok(), "LIME_LEARN_START={start}: {:#?}", world.log);
}

#[test]
fn random_work_agrees_with_a_simple_model() {
    let option = |name: &str| std::env::var(name).ok().map(|text| text.parse::<u64>().unwrap());
    let (first, many) = (option("LIME_LEARN_START").unwrap_or(1), option("LIME_LEARN_SEQUENCES").unwrap_or(12));
    let time = Instant::now();
    // Most of the time is for the disk. The hooks and the limits belong to one thread, so the sequences can run side by side.
    let next = std::sync::atomic::AtomicU64::new(first);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let start = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if start >= first + many {
                        break;
                    }
                    sequence(start);
                }
            });
        }
    });
    println!("{many} sequences in {:.1} s", time.elapsed().as_secs_f64());
}
