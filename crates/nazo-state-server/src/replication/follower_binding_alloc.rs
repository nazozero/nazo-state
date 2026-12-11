//! Test-binary-only requested-layout accounting. No production allocator changes.
//!
//! A measured region is local to its calling thread. Accounting uses fixed TLS
//! storage and cannot allocate, lock, format, or panic inside GlobalAlloc.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::{Cell, RefCell},
};

const BINS: usize = 128;

#[derive(Clone, Copy)]
struct Bin {
    size: usize,
    align: usize,
    allocations: u64,
    deallocations: u64,
    reallocations_from: u64,
    reallocations_to: u64,
}

impl Bin {
    const EMPTY: Self = Self {
        size: 0,
        align: 0,
        allocations: 0,
        deallocations: 0,
        reallocations_from: 0,
        reallocations_to: 0,
    };
}

#[derive(Clone, Copy)]
pub(super) struct Stats {
    allocations: u64,
    deallocations: u64,
    reallocations: u64,
    requested_bytes: u64,
    released_bytes: u64,
    peak_live_bytes: u64,
    dropped_events: u64,
    layouts: [Bin; BINS],
}

impl Stats {
    const fn new() -> Self {
        Self {
            allocations: 0,
            deallocations: 0,
            reallocations: 0,
            requested_bytes: 0,
            released_bytes: 0,
            peak_live_bytes: 0,
            dropped_events: 0,
            layouts: [Bin::EMPTY; BINS],
        }
    }

    fn bin(&mut self, size: usize, align: usize) -> Option<&mut Bin> {
        for bin in &mut self.layouts {
            if bin.align == 0 {
                bin.size = size;
                bin.align = align;
            }
            if bin.size == size && bin.align == align {
                return Some(bin);
            }
        }
        self.dropped_events = self.dropped_events.saturating_add(1);
        None
    }

    fn peak(&mut self) {
        self.peak_live_bytes = self
            .peak_live_bytes
            .max(self.requested_bytes.saturating_sub(self.released_bytes));
    }

    fn allocate(&mut self, layout: Layout) {
        self.allocations = self.allocations.saturating_add(1);
        self.requested_bytes = self.requested_bytes.saturating_add(layout.size() as u64);
        if let Some(bin) = self.bin(layout.size(), layout.align()) {
            bin.allocations = bin.allocations.saturating_add(1);
        }
        self.peak();
    }

    fn deallocate(&mut self, layout: Layout) {
        self.deallocations = self.deallocations.saturating_add(1);
        self.released_bytes = self.released_bytes.saturating_add(layout.size() as u64);
        if let Some(bin) = self.bin(layout.size(), layout.align()) {
            bin.deallocations = bin.deallocations.saturating_add(1);
        }
    }

    fn reallocate(&mut self, previous: Layout, size: usize) {
        self.reallocations = self.reallocations.saturating_add(1);
        self.requested_bytes = self.requested_bytes.saturating_add(size as u64);
        self.released_bytes = self.released_bytes.saturating_add(previous.size() as u64);
        if let Some(bin) = self.bin(previous.size(), previous.align()) {
            bin.reallocations_from = bin.reallocations_from.saturating_add(1);
        }
        if let Some(bin) = self.bin(size, previous.align()) {
            bin.reallocations_to = bin.reallocations_to.saturating_add(1);
        }
        self.peak();
    }

    pub(super) fn json(self) -> serde_json::Value {
        let layouts: Vec<_> = self
            .layouts
            .into_iter()
            .filter(|bin| bin.align != 0)
            .map(|bin| {
                serde_json::json!({
                    "size": bin.size,
                    "align": bin.align,
                    "allocations": bin.allocations,
                    "deallocations": bin.deallocations,
                    "reallocations_from": bin.reallocations_from,
                    "reallocations_to": bin.reallocations_to,
                })
            })
            .collect();
        let live_bytes = i128::from(self.requested_bytes) - i128::from(self.released_bytes);
        let live_allocations = i128::from(self.allocations) - i128::from(self.deallocations);
        serde_json::json!({
            "allocations": self.allocations,
            "deallocations": self.deallocations,
            "reallocations": self.reallocations,
            "requested_bytes": self.requested_bytes,
            "released_bytes": self.released_bytes,
            "live_bytes": i64::try_from(live_bytes).unwrap(),
            "live_allocations": i64::try_from(live_allocations).unwrap(),
            "peak_live_bytes": self.peak_live_bytes,
            "layouts": layouts,
            "metrics_complete": self.dropped_events == 0,
            "dropped_events": self.dropped_events,
        })
    }
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static COUNTS: RefCell<Stats> = const { RefCell::new(Stats::new()) };
    static MISSED: Cell<u64> = const { Cell::new(0) };
}

fn record(run: impl FnOnce(&mut Stats)) {
    if !ACTIVE.try_with(Cell::get).unwrap_or(false) {
        return;
    }
    let complete = COUNTS
        .try_with(|counts| {
            if let Ok(mut counts) = counts.try_borrow_mut() {
                run(&mut counts);
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    if !complete {
        let _ = MISSED.try_with(|missed| missed.set(missed.get().saturating_add(1)));
    }
}

struct RequestedLayouts;

#[global_allocator]
static ALLOCATOR: RequestedLayouts = RequestedLayouts;

// SAFETY: Every operation delegates the unchanged pointer and valid Layout to
// System, including unsuccessful allocations/reallocations. The observer never
// dereferences a pointer or changes allocation behavior. This module is loaded
// exclusively from follower's cfg(test) module, not any production binary.
unsafe impl GlobalAlloc for RequestedLayouts {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Forwarding the caller's GlobalAlloc contract to System.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record(|counts| counts.allocate(layout));
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Forwarding the caller's GlobalAlloc contract to System.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record(|counts| counts.allocate(layout));
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(|counts| counts.deallocate(layout));
        // SAFETY: The original pointer/Layout are passed through unchanged.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: All three arguments preserve the caller's System contract.
        let replacement = unsafe { System.realloc(pointer, layout, size) };
        if !replacement.is_null() {
            record(|counts| counts.reallocate(layout, size));
        }
        replacement
    }
}

pub(super) fn measure<R>(run: impl FnOnce() -> R) -> (R, Stats) {
    assert!(!ACTIVE.get(), "nested allocation measurement");
    COUNTS.with(|counts| *counts.borrow_mut() = Stats::new());
    MISSED.set(0);
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(false);
        }
    }
    let reset = Reset;
    ACTIVE.set(true);
    let result = run();
    drop(reset);
    let mut stats = COUNTS.with(|counts| *counts.borrow());
    stats.dropped_events = stats.dropped_events.saturating_add(MISSED.get());
    (result, stats)
}
