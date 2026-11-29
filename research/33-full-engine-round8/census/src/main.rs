//! Allocation census only: the counters and exact-Drop assertions are not a benchmark.
#[allow(dead_code)]
#[path = "../../harness/src/baseline.rs"]
mod baseline;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::hint::black_box;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

type Hash = BuildHasherDefault<DefaultHasher>;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Counts {
    allocations: u64,
    allocated_bytes: u64,
    zeroed_allocations: u64,
    deallocations: u64,
    deallocated_bytes: u64,
    reallocations: u64,
    realloc_old_bytes: u64,
    realloc_requested_bytes: u64,
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Counts> = const { Cell::new(Counts {
        allocations: 0, allocated_bytes: 0, zeroed_allocations: 0,
        deallocations: 0, deallocated_bytes: 0, reallocations: 0,
        realloc_old_bytes: 0, realloc_requested_bytes: 0,
    }) };
}

fn account(f: impl FnOnce(&mut Counts)) {
    if ENABLED.try_with(Cell::get).unwrap_or(false) {
        let _ = COUNTS.try_with(|slot| {
            let mut counts = slot.get();
            f(&mut counts);
            slot.set(counts);
        });
    }
}

struct CountedSystem;

// SAFETY: Every operation forwards its unchanged allocation contract to System;
// accounting uses non-allocating thread-local Cells and retains no pointers.
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller supplies the GlobalAlloc allocation contract.
        let pointer = unsafe { System.alloc(layout) };
        account(|c| {
            c.allocations += 1;
            c.allocated_bytes += layout.size() as u64;
        });
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller supplies the GlobalAlloc allocation contract.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        account(|c| {
            c.allocations += 1;
            c.zeroed_allocations += 1;
            c.allocated_bytes += layout.size() as u64;
        });
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        account(|c| {
            c.deallocations += 1;
            c.deallocated_bytes += layout.size() as u64;
        });
        // SAFETY: The caller supplies a System-allocated pointer and its layout.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        account(|c| {
            c.reallocations += 1;
            c.realloc_old_bytes += layout.size() as u64;
            c.realloc_requested_bytes += new_size as u64;
        });
        // SAFETY: The caller supplies the GlobalAlloc reallocation contract.
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem;

fn measure(f: impl FnOnce()) -> Counts {
    COUNTS.with(|c| c.set(Counts::default()));
    ENABLED.with(|enabled| {
        assert!(!enabled.get());
        enabled.set(true);
    });
    f();
    ENABLED.with(|enabled| enabled.set(false));
    COUNTS.with(Cell::get)
}

const MAX_VALUES: usize = 16;
static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static DROP_COUNTS: [AtomicU8; MAX_VALUES] = [const { AtomicU8::new(0) }; MAX_VALUES];

fn reset_lifecycle() {
    assert_eq!(LIVE.load(Ordering::Relaxed), 0);
    NEXT_ID.store(0, Ordering::Relaxed);
    DROPPED.store(0, Ordering::Relaxed);
    for count in &DROP_COUNTS {
        count.store(0, Ordering::Relaxed);
    }
}

fn birth() -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    assert!(id < MAX_VALUES);
    LIVE.fetch_add(1, Ordering::Relaxed);
    id as u64
}

fn death(id: u64) {
    assert_eq!(DROP_COUNTS[id as usize].swap(1, Ordering::Relaxed), 0);
    assert!(LIVE.fetch_sub(1, Ordering::Relaxed) > 0);
    DROPPED.fetch_add(1, Ordering::Relaxed);
}

fn verify_lifecycle() -> usize {
    let created = NEXT_ID.load(Ordering::Relaxed);
    assert_eq!(DROPPED.load(Ordering::Relaxed), created);
    assert_eq!(LIVE.load(Ordering::Relaxed), 0);
    for count in &DROP_COUNTS[..created] {
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
    created
}

trait Payload {
    const NAME: &'static str;
    fn new() -> Self;
    fn id(&self) -> u64;
    fn check(&self);
}

struct Scalar {
    id: u64,
}
impl Payload for Scalar {
    const NAME: &'static str = "scalar";
    fn new() -> Self {
        Self { id: birth() }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        assert_eq!(DROP_COUNTS[self.id as usize].load(Ordering::Relaxed), 0);
    }
}
impl Drop for Scalar {
    fn drop(&mut self) {
        self.check();
        death(self.id);
    }
}

struct Heap64 {
    id: u64,
    bytes: Vec<u8>,
}
impl Payload for Heap64 {
    const NAME: &'static str = "vec64";
    fn new() -> Self {
        let id = birth();
        Self {
            id,
            bytes: vec![(id as u8) | 1; 64],
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        assert_eq!(self.bytes.len(), 64);
        assert!(self.bytes.iter().all(|b| *b == (self.id as u8) | 1));
        assert_eq!(DROP_COUNTS[self.id as usize].load(Ordering::Relaxed), 0);
    }
}
impl Drop for Heap64 {
    fn drop(&mut self) {
        self.check();
        death(self.id);
    }
}

struct Inline4096 {
    id: u64,
    bytes: [u8; 4096],
}
impl Payload for Inline4096 {
    const NAME: &'static str = "inline4096";
    fn new() -> Self {
        let id = birth();
        Self {
            id,
            bytes: [(id as u8) | 1; 4096],
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        assert!(self.bytes.iter().all(|b| *b == (self.id as u8) | 1));
        assert_eq!(DROP_COUNTS[self.id as usize].load(Ordering::Relaxed), 0);
    }
}
impl Drop for Inline4096 {
    fn drop(&mut self) {
        self.check();
        death(self.id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    OverwritePair,
    InsertPair,
    DeletePair,
    ReplaceDelete,
    DeleteInsert,
    ReadPair,
    ReadPoint,
    UpdateKeep,
}
const SCENARIOS: [Scenario; 8] = [
    Scenario::OverwritePair,
    Scenario::InsertPair,
    Scenario::DeletePair,
    Scenario::ReplaceDelete,
    Scenario::DeleteInsert,
    Scenario::ReadPair,
    Scenario::ReadPoint,
    Scenario::UpdateKeep,
];
impl Scenario {
    fn name(self) -> &'static str {
        match self {
            Self::OverwritePair => "overwrite_pair",
            Self::InsertPair => "all_new_pair_without_growth",
            Self::DeletePair => "all_delete_pair",
            Self::ReplaceDelete => "mixed_replace_delete",
            Self::DeleteInsert => "mixed_delete_insert",
            Self::ReadPair => "read_pair_keep",
            Self::ReadPoint => "read_point",
            Self::UpdateKeep => "update_keep",
        }
    }
    fn initial(self) -> [bool; 2] {
        match self {
            Self::InsertPair => [false, false],
            Self::DeleteInsert => [true, false],
            _ => [true, true],
        }
    }
    fn expected(self) -> [Option<u64>; 2] {
        match self {
            Self::OverwritePair => [Some(2), Some(3)],
            Self::InsertPair => [Some(0), Some(1)],
            Self::DeletePair => [None, None],
            Self::ReplaceDelete => [Some(2), None],
            Self::DeleteInsert => [None, Some(1)],
            Self::ReadPair | Self::ReadPoint | Self::UpdateKeep => [Some(0), Some(1)],
        }
    }
}

trait Engine<V: Payload>: Sized {
    const NAME: &'static str;
    fn new() -> Self;
    fn insert(&self, key: u64, value: V);
    fn operate(&self, keys: [u64; 2], scenario: Scenario);
    fn validate(&self, keys: [u64; 2], expected: [Option<u64>; 2]);
}
macro_rules! engine {
    ($module:ident, $name:literal) => {
        impl<V: Payload> Engine<V> for $module::Store<u64, V, Hash> {
            const NAME: &'static str = $name;
            fn new() -> Self {
                Self::with_hasher_and_shards(128, 16, Hash::default())
            }
            fn insert(&self, key: u64, value: V) {
                assert!(self.insert(key, value).is_none());
            }
            fn operate(&self, keys: [u64; 2], scenario: Scenario) {
                if scenario == Scenario::ReadPoint {
                    self.read(&keys[0], |value| {
                        let value = black_box(value.unwrap());
                        value.check();
                        assert_eq!(value.id(), 0);
                    });
                } else if scenario == Scenario::UpdateKeep {
                    self.update(keys[0], |entry| {
                        let value = black_box(entry.unwrap().value);
                        value.check();
                        assert_eq!(value.id(), 0);
                        ($module::Change::Keep, ())
                    });
                } else {
                    self.transaction(keys, |entries| {
                        let initial = scenario.initial();
                        for (i, entry) in entries.iter().enumerate() {
                            assert_eq!(entry.is_some(), initial[i]);
                            if let Some(entry) = entry {
                                entry.value.check();
                                assert_eq!(entry.value.id(), i as u64);
                            }
                        }
                        let changes = match scenario {
                            Scenario::OverwritePair | Scenario::InsertPair => [
                                $module::Change::set(V::new()),
                                $module::Change::set(V::new()),
                            ],
                            Scenario::DeletePair => {
                                [$module::Change::Delete, $module::Change::Delete]
                            }
                            Scenario::ReplaceDelete => {
                                [$module::Change::set(V::new()), $module::Change::Delete]
                            }
                            Scenario::DeleteInsert => {
                                [$module::Change::Delete, $module::Change::set(V::new())]
                            }
                            Scenario::ReadPair => [$module::Change::Keep, $module::Change::Keep],
                            Scenario::ReadPoint | Scenario::UpdateKeep => unreachable!(),
                        };
                        (changes, ())
                    })
                    .unwrap();
                }
            }
            fn validate(&self, keys: [u64; 2], expected: [Option<u64>; 2]) {
                for (key, expected) in keys.into_iter().zip(expected) {
                    self.read(&key, |value| match expected {
                        Some(id) => {
                            let value = value.expect("missing expected payload");
                            value.check();
                            assert_eq!(value.id(), id);
                        }
                        None => assert!(value.is_none()),
                    });
                }
                assert_eq!(self.resident_len(), expected.into_iter().flatten().count());
            }
        }
    };
}
engine!(baseline, "baseline");
engine!(nazo_state, "candidate");

fn keys() -> [u64; 2] {
    std::array::from_fn(|shard| {
        (0..u64::MAX)
            .find(|key| ((Hash::default().hash_one(key) >> 32) & 15) == shard as u64)
            .unwrap()
    })
}

#[derive(Clone, Debug)]
struct Row {
    backend: &'static str,
    payload: &'static str,
    scenario: Scenario,
    repeat: usize,
    value_size: usize,
    value_align: usize,
    counts: Counts,
    created: usize,
}

fn run<E: Engine<V>, V: Payload>(scenario: Scenario, repeat: usize) -> Row {
    reset_lifecycle();
    let keys = keys();
    let store = E::new();
    for (key, present) in keys.into_iter().zip(scenario.initial()) {
        if present {
            store.insert(key, V::new());
        }
    }
    let counts = measure(|| black_box(&store).operate(black_box(keys), black_box(scenario)));
    store.validate(keys, scenario.expected());
    drop(store);
    let created = verify_lifecycle();
    Row {
        backend: E::NAME,
        payload: V::NAME,
        scenario,
        repeat,
        value_size: std::mem::size_of::<V>(),
        value_align: std::mem::align_of::<V>(),
        counts,
        created,
    }
}

fn campaign<E: Engine<V>, V: Payload>(rows: &mut Vec<Row>) {
    for scenario in SCENARIOS {
        // Warm the same full operation and its thread-local allocation/lock
        // machinery in a separate, fully destroyed store. No warmup is reported.
        black_box(run::<E, V>(scenario, 0));
        let mut expected_counts = None;
        for repeat in 1..=3 {
            let row = run::<E, V>(scenario, repeat);
            if let Some(expected) = expected_counts {
                assert_eq!(
                    row.counts, expected,
                    "allocation counts changed across repeats"
                );
            }
            expected_counts = Some(row.counts);
            rows.push(row);
        }
    }
}

fn main() {
    // Initialize thread locals before enabling allocator recording.
    ENABLED.with(|slot| slot.set(false));
    COUNTS.with(|slot| slot.set(Counts::default()));
    let mut rows = Vec::new();
    macro_rules! both {
        ($value:ty) => {
            campaign::<baseline::Store<u64, $value, Hash>, $value>(&mut rows);
            campaign::<nazo_state::Store<u64, $value, Hash>, $value>(&mut rows);
        };
    }
    both!(Scalar);
    both!(Heap64);
    both!(Inline4096);
    for row in &rows {
        assert_eq!(
            row.counts.reallocations, 0,
            "unexpected growth/realloc in warmed operation"
        );
    }
    println!(
        "backend,payload,scenario,repeat,value_size,value_align,allocations,allocated_bytes,zeroed_allocations,deallocations,deallocated_bytes,reallocations,realloc_old_bytes,realloc_requested_bytes,payloads_created,payloads_dropped,live_final"
    );
    for r in rows {
        let c = r.counts;
        println!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},0",
            r.backend,
            r.payload,
            r.scenario.name(),
            r.repeat,
            r.value_size,
            r.value_align,
            c.allocations,
            c.allocated_bytes,
            c.zeroed_allocations,
            c.deallocations,
            c.deallocated_bytes,
            c.reallocations,
            c.realloc_old_bytes,
            c.realloc_requested_bytes,
            r.created,
            r.created
        );
    }
}
