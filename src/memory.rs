//! The memory that the tests use. A program can have only one global allocator, so all tests share this one.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The memory of all threads in bytes
#[cfg_attr(not(all(windows, feature = "continuous")), allow(dead_code))] // The measurements of the table read it.
pub(crate) static USED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The memory of this thread in bytes: now, and the largest value
    pub(crate) static MEMORY: Cell<(isize, isize)> = const { Cell::new((0, 0)) };
}

/// The allocator of the system. It counts the memory, so that a test can look at it.
struct Counting;

impl Counting {
    fn add(size: isize) {
        let _ = MEMORY.try_with(|memory| {
            let now = memory.get().0 + size;
            memory.set((now, memory.get().1.max(now)));
        });
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        USED.fetch_add(layout.size(), Ordering::Relaxed);
        Self::add(layout.size() as isize);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, address: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Ordering::Relaxed);
        Self::add(-(layout.size() as isize));
        unsafe { System.dealloc(address, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;
