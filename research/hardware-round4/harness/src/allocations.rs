//! Optional thread-local allocation census; no shared statistics cache line.
//! Census runs are not timing evidence. Counts are allocator calls, not DRAM bytes.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
    static FREES: Cell<u64> = const { Cell::new(0) };
}

pub struct CountingAllocator;

fn allocated(bytes: usize) {
    if ACTIVE.try_with(Cell::get).unwrap_or(false) {
        CALLS.with(|v| v.set(v.get() + 1));
        BYTES.with(|v| v.set(v.get() + bytes as u64));
    }
}

// SAFETY: every operation forwards the original pointer/layout to System.
// Thread-local counters allocate no memory and are disabled outside census.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            allocated(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            allocated(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ACTIVE.try_with(Cell::get).unwrap_or(false) {
            FREES.with(|v| v.set(v.get() + 1));
        }
        unsafe {
            System.dealloc(ptr, layout);
        }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(ptr, layout, size) };
        if !result.is_null() {
            allocated(size);
        }
        result
    }
}

pub fn start() {
    CALLS.with(|v| v.set(0));
    BYTES.with(|v| v.set(0));
    FREES.with(|v| v.set(0));
    ACTIVE.with(|v| v.set(true));
}

pub fn stop() -> Vec<(&'static str, u64)> {
    ACTIVE.with(|v| v.set(false));
    vec![
        ("allocator_calls_thread", CALLS.with(Cell::get)),
        ("allocator_requested_bytes_thread", BYTES.with(Cell::get)),
        ("deallocator_calls_thread", FREES.with(Cell::get)),
    ]
}
