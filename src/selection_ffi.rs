//! The adapter owns the graph. Inputs and callback arguments live for one call.
//! The test dictionary uses callbacks. Normal builds access the Rust model directly.
use crate::model::{Entry, Model, Rows};
use crate::model_ffi::{Text, boundary};
use crate::selection::{self, Dictionary, Graph, Unit};
use crate::sqlite::Result;
use std::ffi::c_void;
use std::ptr::null_mut;

#[repr(C)]
struct Input {
    words: *const Text,
    count: usize,
    scores: *const f64,
    score_count: usize,
    key: Text,
    value: Text,
    span: usize,
    selected: u32,
    locked: i32,
    punctuation: i32,
    kind: i32,
}

unsafe fn slice<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, count) }
    }
}

impl Input {
    fn borrow(&self) -> Unit<'_> {
        Unit {
            words: unsafe { slice(self.words, self.count) }
                .iter()
                .map(Text::units)
                .collect(),
            scores: unsafe { slice(self.scores, self.score_count) },
            key: self.key.units(),
            value: self.value.units(),
            selected: self.selected,
            locked: self.locked != 0,
            punctuation: self.punctuation != 0,
            span: self.span,
            short: self.kind & 3 == 1,
            symbol: self.kind & 3 == 2,
            boundary: self.kind & 4 != 0,
            two_key: self.kind & 8 != 0,
            end: self.kind & 16 != 0,
        }
    }
}

#[repr(C)]
struct Buffer {
    data: *const Input,
    count: usize,
    before: Text,
    cursor: usize,
    /// 1 is 注音 and 0 is another method. The value 2 more means that a sentence starts at the first unit, see `sentence`. The
    /// value 4 more means that a menu has a fixed order.
    phonetic: i32,
}
impl Buffer {
    /// Each other value is 注音, as before the values 2 and 4 had a meaning.
    fn phonetic(&self) -> bool {
        !matches!(self.phonetic, 0 | 2 | 4 | 6)
    }
    /// A caller of an older version never gives 2 or 3. For it, an empty `before` stays unknown.
    fn sentence(&self) -> bool {
        matches!(self.phonetic, 2 | 3 | 6 | 7)
    }
    fn fixed_order(&self) -> bool {
        matches!(self.phonetic, 4..=7)
    }
    fn units(&self) -> Vec<Unit<'_>> {
        unsafe { slice(self.data, self.count) }
            .iter()
            .map(Input::borrow)
            .collect()
    }
}

type Visitor = unsafe extern "C" fn(*mut c_void, Text, Entry) -> i32;
type Lookup = unsafe extern "C" fn(*mut c_void, Text, *mut Entry) -> i32;
type Scan = unsafe extern "C" fn(*mut c_void, Text, Text, *mut c_void, Visitor) -> i32;
#[repr(C)]
struct Source {
    model: *mut Model,
    fixture: *mut c_void,
    lookup: Option<Lookup>,
    scan: Option<Scan>,
}

unsafe extern "C" fn collect(ctx: *mut c_void, text: Text, entry: Entry) -> i32 {
    boundary(0, || {
        unsafe { &mut *ctx.cast::<Rows>() }.push((text.units().to_vec(), entry));
        1
    })
}

impl Source {
    fn read<T>(&mut self, op: impl FnOnce(&mut Model) -> Result<T>) -> Result<T> {
        let db = unsafe { self.model.as_mut() }
            .filter(|m| m.valid)
            .ok_or(1)?;
        let result = op(db);
        if result.is_err() {
            db.valid = false;
        }
        result
    }
}
impl Dictionary for Source {
    fn generation(&self) -> i32 {
        unsafe { self.model.as_ref() }.map_or(0, |m| m.generation)
    }
    fn blocked(&self, phrase: &[u16]) -> bool {
        unsafe { self.model.as_ref() }.is_some_and(|m| m.blocked(phrase))
    }
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        if let Some(f) = self.lookup {
            let mut e = Entry {
                base: -100.0,
                uses: 0,
                order: 0,
            };
            return (unsafe { f(self.fixture, Text::view(word), &mut e) } != 0)
                .then_some(e)
                .ok_or(1);
        }
        self.read(|db| db.lookup(&[], word))
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        if let Some(f) = self.scan {
            let mut rows = Rows::new();
            return (unsafe {
                f(
                    self.fixture,
                    Text::view(context),
                    Text::view(head),
                    (&raw mut rows).cast(),
                    collect,
                )
            } != 0)
                .then_some(rows)
                .ok_or(1);
        }
        self.read(|db| db.scan(context, head))
    }
    fn supplied(&mut self, context: &[u16], word: &[u16]) -> Result<f64> {
        if context.is_empty() {
            return self.lookup(word).map(|e| e.base);
        }
        if self.scan.is_some() {
            return Ok(self.scan(context, &[])?.into_iter().find(|(w, _)| w == word).map_or(-100.0, |(_, e)| e.base));
        }
        self.read(|db| db.lookup(context, word)).map(|e| e.base)
    }
}

#[repr(C)]
struct State {
    count: usize,
    fixed: usize,
    skipped: usize,
}
impl State {
    fn update(&mut self, g: &Graph) {
        self.count = g.layers.end();
        self.fixed = g.fixed;
        self.skipped = g.skipped;
    }
}
#[cfg_attr(windows, unsafe(no_mangle))]
extern "C" fn lime_graph_new() -> *mut Graph {
    boundary(null_mut(), || Box::into_raw(Box::new(Graph::default())))
}
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_free(ptr: *mut Graph) {
    if !ptr.is_null() {
        boundary((), || drop(unsafe { Box::from_raw(ptr) }));
    }
}
#[cfg_attr(windows, unsafe(no_mangle))]
extern "C" fn lime_graph_highest(a: f64, b: f64, c: f64) -> f64 {
    crate::rank::highest(a, b, c)
}
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_fallback(g: &Graph, index: usize) -> f64 {
    g.layers.get(index + 1).map_or(0.0, |l| l.more.next.rest)
}
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_build(
    g: &mut Graph,
    mut db: Source,
    b: Buffer,
    state: &mut State,
) -> i32 {
    boundary(0, || {
        g.skipped = state.skipped;
        g.sentence = b.sentence();
        let ok = g
            .build(&mut db, b.before.units(), &b.units(), b.phonetic())
            .is_ok();
        state.update(g);
        i32::from(ok)
    })
}
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_extend(
    g: &mut Graph,
    mut db: Source,
    u: &Input,
    state: &mut State,
) -> i32 {
    boundary(0, || {
        let ok = g.extend(&mut db, &u.borrow()).unwrap_or(false);
        state.update(g);
        i32::from(ok)
    })
}
// Finish the read before the Windows adapter calls the host.
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_session_recalculate(
    graph: &mut Graph,
    mut source: Source,
    buffer: Buffer,
    state: &mut State,
) -> i32 {
    boundary(0, || {
        graph.sentence = buffer.sentence();
        let Some(model) = (unsafe { source.model.as_mut() }) else {
            return 0;
        };
        if !model.valid || model.begin().is_err() {
            return 0;
        }
        let ok = boundary(false, || {
            graph
                .build(
                    &mut source,
                    buffer.before.units(),
                    &buffer.units(),
                    buffer.phonetic(),
                )
                .is_ok()
        });
        let model = unsafe { &mut *source.model };
        if model.end().is_err() {
            model.valid = false;
        }
        if !ok || !model.valid {
            return 0;
        }
        state.update(graph);
        1
    })
}

type Apply = unsafe extern "C" fn(*mut c_void, usize, u32, i32);
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_apply(g: &Graph, ctx: *mut c_void, apply: Apply) -> i32 {
    boundary(0, || {
        for c in g.choices() {
            unsafe { apply(ctx, c.position, c.selected, c.end.into()) };
        }
        1
    })
}
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_first(g: &Graph) -> usize {
    boundary(1, || g.first())
}

type Item = unsafe extern "C" fn(*mut c_void, Text, usize, *const u32, usize, f64) -> i32;
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_menu(
    mut db: Source,
    b: Buffer,
    ctx: *mut c_void,
    visit: Item,
) -> i32 {
    boundary(0, || {
        let source = (!db.model.is_null()).then_some(&mut db);
        let Ok(menu) = Graph::menu(
            source,
            &mut b.units(),
            b.cursor,
            b.before.units(),
            b.phonetic(),
            b.sentence(),
            b.fixed_order(),
        ) else {
            return 0;
        };
        report(menu, ctx, visit)
    })
}
fn report(menu: Vec<selection::MenuItem>, ctx: *mut c_void, visit: Item) -> i32 {
    for item in menu {
        if unsafe {
            visit(
                ctx,
                Text::view(&item.word),
                item.start,
                item.indices.as_ptr(),
                item.indices.len(),
                item.score,
            )
        } == 0
        {
            return 0;
        }
    }
    1
}
/// The menu from the graph of the text. 0 means that the caller must use lime_graph_menu.
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_current_menu(
    g: *const Graph,
    b: Buffer,
    ctx: *mut c_void,
    visit: Item,
) -> i32 {
    boundary(0, || {
        let graph = unsafe { g.as_ref() };
        match graph.and_then(|g| g.current_menu(&b.units(), b.cursor, b.fixed_order())) {
            Some(menu) => report(menu, ctx, visit),
            None => 0,
        }
    })
}
type Record = unsafe extern "C" fn(*mut c_void, Text, Text) -> i32;
#[cfg_attr(windows, unsafe(no_mangle))]
unsafe extern "C" fn lime_graph_learning(
    g: *const Graph,
    b: Buffer,
    pairs: i32,
    ctx: *mut c_void,
    visit: Record,
) -> i32 {
    boundary(0, || {
        let units = b.units();
        let phonetic = b.phonetic();
        if pairs != 0 {
            // 2 is one selection of the two-key mode, at the cursor, with the graph before the selection.
            // 3 is text without a selection.
            let choices = match pairs {
                2 => selection::selection_choices(&units, b.cursor, unsafe { g.as_ref() }),
                3 => selection::accepted_choices(&units),
                _ => selection::context_choices(&units, phonetic, unsafe { g.as_ref() }),
            };
            for (key, word) in choices {
                if unsafe { visit(ctx, Text::view(&key), Text::view(&word)) } == 0 {
                    return 0;
                }
            }
        } else {
            for word in selection::corrections(&units, phonetic) {
                if unsafe { visit(ctx, Text::view(&[]), Text::view(&word)) } == 0 {
                    return 0;
                }
            }
        }
        1
    })
}
