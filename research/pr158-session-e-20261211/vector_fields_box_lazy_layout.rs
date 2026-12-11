//! Five-container finalization observation, not a benchmark.
//! BTreeMap / Vec / compacted Vec / boxed slice / lazy-first boxed slice.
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
struct Observation {
    build: Counters,
    retained: Counters,
    finalized: Counters,
    dropped: Counters,
    len: usize,
    slots: Option<usize>,
}
fn observe<T, U>(
    build: impl FnOnce() -> T,
    retain: impl FnOnce(&mut T),
    finalize: impl FnOnce(T) -> U,
    count: impl Fn(&U) -> usize,
    slots: impl Fn(&U) -> Option<usize>,
) -> Observation {
    reset();
    ACTIVE.store(true, Relaxed);
    let mut values = build();
    let build = counters();
    retain(&mut values);
    let retained = counters();
    let values = finalize(values);
    let finalized = counters();
    let len = count(&values);
    let slots = slots(&values);
    drop(values);
    let dropped = counters();
    ACTIVE.store(false, Relaxed);
    assert_eq!(dropped.live, 0);
    Observation {
        build,
        retained,
        finalized,
        dropped,
        len,
        slots,
    }
}
fn observation_json(row: &Observation) -> String {
    format!(
        "{{\"build\":{},\"retained\":{},\"finalized\":{},\"dropped\":{},\"array_slots\":{}}}",
        json(row.build),
        json(row.retained),
        json(row.finalized),
        json(row.dropped),
        row.slots
            .map_or_else(|| "null".to_owned(), |value| value.to_string())
    )
}
type Entry = (usize, Arc<[f64]>);
type FieldVec = Vec<Entry>;
fn build_vec(count: usize, coordinates: &Arc<[f64]>) -> FieldVec {
    let mut values = FieldVec::new();
    for i in 0..count {
        values.push((2 * i + 1, Arc::clone(coordinates)));
    }
    values
}
fn retain_vec(values: &mut FieldVec, prefix: usize) {
    values.retain(|(field, _)| *field < 2 * prefix);
}
fn build_lazy_vec(count: usize, coordinates: &Arc<[f64]>) -> FieldVec {
    let mut values = FieldVec::new();
    for i in 0..count {
        if values.is_empty() {
            values.reserve_exact(1);
        }
        values.push((2 * i + 1, Arc::clone(coordinates)));
    }
    values
}
fn main() {
    type Old = BTreeMap<usize, Arc<[f64]>>;
    type Boxed = Box<[Entry]>;
    println!(
        "{{\"event\":\"layout\",\"pointer_bytes\":{},\"btree_header_bytes\":{},\"vec_header_bytes\":{},\"shrink_vec_header_bytes\":{},\"boxed_header_bytes\":{},\"lazy_boxed_header_bytes\":{},\"entry_bytes\":{},\"scope\":\"container requests only; preallocated shared Arc; realloc internal transient memory and constructor CPU not measured\"}}",
        size_of::<usize>(),
        size_of::<Old>(),
        size_of::<FieldVec>(),
        size_of::<FieldVec>(),
        size_of::<Boxed>(),
        size_of::<Boxed>(),
        size_of::<Entry>()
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
                |values| values,
                Old::len,
                |_| None,
            );
            let vector = observe(
                || build_vec(count, &coordinates),
                |values| retain_vec(values, prefix),
                |values| values,
                FieldVec::len,
                |values| Some(values.capacity()),
            );
            let compact = observe(
                || build_vec(count, &coordinates),
                |values| retain_vec(values, prefix),
                |mut values| {
                    values.shrink_to_fit();
                    values
                },
                FieldVec::len,
                |values| Some(values.capacity()),
            );
            let boxed = observe(
                || build_vec(count, &coordinates),
                |values| retain_vec(values, prefix),
                FieldVec::into_boxed_slice,
                |values| values.len(),
                |values| Some(values.len()),
            );
            let lazy_boxed = observe(
                || build_lazy_vec(count, &coordinates),
                |values| retain_vec(values, prefix),
                FieldVec::into_boxed_slice,
                |values| values.len(),
                |values| Some(values.len()),
            );
            for row in [&old, &vector, &compact, &boxed, &lazy_boxed] {
                assert_eq!(row.len, prefix);
            }
            println!(
                "{{\"event\":\"allocation\",\"fields\":{count},\"retained_fields\":{prefix},\"btree\":{},\"vec\":{},\"shrink_vec\":{},\"boxed\":{},\"lazy_boxed\":{}}}",
                observation_json(&old),
                observation_json(&vector),
                observation_json(&compact),
                observation_json(&boxed),
                observation_json(&lazy_boxed)
            );
        }
    }
}
