//! Standalone, single-threaded allocation/layout observation, not a benchmark.
//! Compile with the pinned rustc directly; no Nazo-State or external dependency.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    collections::BTreeMap,
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
};

struct Observer;
#[global_allocator]
static ALLOCATOR: Observer = Observer;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static REALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn add(bytes: usize) {
    REQUESTED.fetch_add(bytes, Relaxed);
    let live = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(live, Relaxed);
}
fn remove(bytes: usize) {
    FREED.fetch_add(bytes, Relaxed);
    LIVE.fetch_sub(bytes, Relaxed);
}

unsafe impl GlobalAlloc for Observer {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() && ACTIVE.load(Relaxed) {
            ALLOCATIONS.fetch_add(1, Relaxed);
            add(layout.size());
        }
        result
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() && ACTIVE.load(Relaxed) {
            ALLOCATIONS.fetch_add(1, Relaxed);
            add(layout.size());
        }
        result
    }
    unsafe fn realloc(&self, pointer: *mut u8, old: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(pointer, old, size) };
        if !result.is_null() && ACTIVE.load(Relaxed) {
            REALLOCATIONS.fetch_add(1, Relaxed);
            // This is net requested live storage, not the allocator's internal
            // transient peak while implementing realloc.
            remove(old.size());
            add(size);
        }
        result
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if ACTIVE.load(Relaxed) {
            DEALLOCATIONS.fetch_add(1, Relaxed);
            remove(layout.size());
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[derive(Clone, Copy)]
struct Counters {
    allocations: usize,
    reallocations: usize,
    deallocations: usize,
    requested: usize,
    freed: usize,
    live: usize,
    peak: usize,
}
fn counters() -> Counters {
    Counters {
        allocations: ALLOCATIONS.load(Relaxed),
        reallocations: REALLOCATIONS.load(Relaxed),
        deallocations: DEALLOCATIONS.load(Relaxed),
        requested: REQUESTED.load(Relaxed),
        freed: FREED.load(Relaxed),
        live: LIVE.load(Relaxed),
        peak: PEAK.load(Relaxed),
    }
}
fn reset() {
    for counter in [
        &ALLOCATIONS,
        &REALLOCATIONS,
        &DEALLOCATIONS,
        &REQUESTED,
        &FREED,
        &LIVE,
        &PEAK,
    ] {
        counter.store(0, Relaxed);
    }
}
fn json(c: Counters) -> String {
    format!(
        "{{\"allocations\":{},\"reallocations\":{},\"deallocations\":{},\"requested_bytes\":{},\"freed_bytes\":{},\"live_requested_bytes\":{},\"peak_net_requested_bytes\":{}}}",
        c.allocations, c.reallocations, c.deallocations, c.requested, c.freed, c.live, c.peak
    )
}

fn observe<T>(
    build: impl FnOnce() -> T,
    retain: impl FnOnce(&mut T),
    count: impl Fn(&T) -> usize,
    capacity: impl Fn(&T) -> usize,
) -> (Counters, Counters, Counters, usize, usize) {
    reset();
    ACTIVE.store(true, Relaxed);
    let mut values = build();
    let before = counters();
    retain(&mut values);
    let after = counters();
    let len = count(&values);
    let cap = capacity(&values);
    drop(values);
    let dropped = counters();
    ACTIVE.store(false, Relaxed);
    assert_eq!(dropped.live, 0);
    (before, after, dropped, len, cap)
}

fn main() {
    type Old = BTreeMap<usize, Arc<[f64]>>;
    type New = Vec<(usize, Arc<[f64]>)>;
    assert!(size_of::<New>() <= size_of::<Old>());
    println!(
        "{{\"event\":\"layout\",\"pointer_bytes\":{},\"old_header_bytes\":{},\"new_header_bytes\":{},\"entry_bytes\":{},\"scope\":\"container allocations only; shared coordinate Arc allocated before observation; no timing or RSS claim\"}}",
        size_of::<usize>(),
        size_of::<Old>(),
        size_of::<New>(),
        size_of::<(usize, Arc<[f64]>)>()
    );
    let coordinates = Arc::<[f64]>::from([1., -1.]);
    for count in [0, 1, 2, 8, 9, 11, 12, 17, 64, 1024] {
        for prefix in [0, count / 2, count] {
            let old = observe(
                || {
                    let mut values = Old::new();
                    for i in 0..count {
                        values.insert(2 * i + 1, Arc::clone(&coordinates));
                    }
                    values
                },
                |values| values.retain(|&field, _| field < 2 * prefix),
                Old::len,
                |_| 0,
            );
            let new = observe(
                || {
                    let mut values = New::new();
                    for i in 0..count {
                        values.push((2 * i + 1, Arc::clone(&coordinates)));
                    }
                    values
                },
                |values| values.retain(|(field, _)| *field < 2 * prefix),
                New::len,
                New::capacity,
            );
            assert_eq!(old.3, prefix);
            assert_eq!(new.3, prefix);
            println!(
                "{{\"event\":\"allocation\",\"fields\":{count},\"retained_fields\":{prefix},\"old\":{{\"build\":{},\"retained\":{},\"dropped\":{}}},\"new\":{{\"build\":{},\"retained\":{},\"dropped\":{},\"capacity\":{}}}}}",
                json(old.0),
                json(old.1),
                json(old.2),
                json(new.0),
                json(new.1),
                json(new.2),
                new.4
            );
        }
    }
}
