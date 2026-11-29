//! Separate thread-local census. Census output is never timing evidence.
//! Requests count allocator calls and requested capacity, not moved/DRAM bytes.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
    static FREES: Cell<u64> = const { Cell::new(0) };
    static REALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

pub struct CountingAllocator;

fn allocated(bytes: usize, reallocation: bool) {
    if ACTIVE.try_with(Cell::get).unwrap_or(false) {
        CALLS.with(|v| v.set(v.get() + 1));
        BYTES.with(|v| v.set(v.get() + bytes as u64));
        if reallocation {
            REALLOCATIONS.with(|v| v.set(v.get() + 1));
        }
    }
}

// SAFETY: forwards the original pointer/layout to System. Counters allocate no
// memory, are local to the calling thread, and are off during timing passes.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() { allocated(layout.size(), false); }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() { allocated(layout.size(), false); }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ACTIVE.try_with(Cell::get).unwrap_or(false) {
            FREES.with(|v| v.set(v.get() + 1));
        }
        unsafe { System.dealloc(ptr, layout); }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(ptr, layout, size) };
        if !result.is_null() { allocated(size, true); }
        result
    }
}

pub fn start() {
    CALLS.with(|v| v.set(0));
    BYTES.with(|v| v.set(0));
    FREES.with(|v| v.set(0));
    REALLOCATIONS.with(|v| v.set(0));
    ACTIVE.with(|v| v.set(true));
}

pub fn stop() -> [u64; 4] {
    ACTIVE.with(|v| v.set(false));
    [CALLS.with(Cell::get), BYTES.with(Cell::get), FREES.with(Cell::get), REALLOCATIONS.with(Cell::get)]
}
