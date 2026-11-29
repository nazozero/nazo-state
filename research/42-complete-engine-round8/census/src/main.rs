use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

#[allow(dead_code)]
#[path = "../../audit/control_store.rs"]
mod control;

use control::{Change as BeforeChange, Store as BeforeStore};
use nazo_state::{Change as AfterChange, Store as AfterStore};

#[derive(Clone, Copy, Default)]
struct Counts {
    allocations: u64,
    deallocations: u64,
    reallocations: u64,
    allocated_bytes: u64,
    deallocated_bytes: u64,
    realloc_old_bytes: u64,
    realloc_new_bytes: u64,
}

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Counts> = const { Cell::new(Counts {
        allocations: 0, deallocations: 0, reallocations: 0,
        allocated_bytes: 0, deallocated_bytes: 0,
        realloc_old_bytes: 0, realloc_new_bytes: 0,
    }) };
}

struct Counter;

fn record(f: impl FnOnce(&mut Counts)) {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        COUNTS.with(|counts| {
            let mut value = counts.get();
            f(&mut value);
            counts.set(value);
        });
    }
}

// Safety: every request is forwarded unchanged to System; accounting never
// allocates, accesses the allocation, or changes allocator ownership.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record(|c| {
                c.allocations += 1;
                c.allocated_bytes += layout.size() as u64;
            });
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            record(|c| {
                c.allocations += 1;
                c.allocated_bytes += layout.size() as u64;
            });
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(|c| {
            c.deallocations += 1;
            c.deallocated_bytes += layout.size() as u64;
        });
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, old: Layout, new_size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(pointer, old, new_size) };
        if !result.is_null() {
            record(|c| {
                c.reallocations += 1;
                c.realloc_old_bytes += old.size() as u64;
                c.realloc_new_bytes += new_size as u64;
            });
        }
        result
    }
}

#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn begin() {
    COUNTING.with(|enabled| assert!(!enabled.get()));
    COUNTS.with(|counts| counts.set(Counts::default()));
    COUNTING.with(|enabled| enabled.set(true));
}

fn end() -> Counts {
    COUNTING.with(|enabled| enabled.set(false));
    COUNTS.with(Cell::get)
}

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(*byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value | (value << 32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

static VALUE_DROPS: AtomicUsize = AtomicUsize::new(0);

struct Value(u64);

impl Drop for Value {
    fn drop(&mut self) {
        VALUE_DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
enum Case {
    Replace,
    New,
    Delete,
    Mixed,
    Keep,
    DeleteMiss,
}

impl Case {
    fn name(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::New => "new",
            Self::Delete => "delete",
            Self::Mixed => "mixed_replace_delete",
            Self::Keep => "keep",
            Self::DeleteMiss => "delete_absent",
        }
    }
}

fn print_counts(engine: &str, case: Case, count: usize, c: Counts, drops: usize, total: usize) {
    println!(
        "{{\"kind\":\"allocation_census\",\"engine\":\"{engine}\",\"case\":\"{}\",\"transactions\":{count},\"allocations\":{},\"deallocations\":{},\"reallocations\":{},\"allocated_bytes\":{},\"deallocated_bytes\":{},\"realloc_old_bytes\":{},\"realloc_new_bytes\":{},\"drops_during\":{drops},\"drops_total\":{total},\"exact_state_and_lifetime_verified\":true}}",
        case.name(),
        c.allocations,
        c.deallocations,
        c.reallocations,
        c.allocated_bytes,
        c.deallocated_bytes,
        c.realloc_old_bytes,
        c.realloc_new_bytes,
    );
}

macro_rules! define_census {
    ($function:ident, $label:literal, $store:ident, $change:ident) => {
        fn $function(iterations: usize) {
            for case in [
                Case::Replace,
                Case::New,
                Case::Delete,
                Case::Mixed,
                Case::Keep,
                Case::DeleteMiss,
            ] {
                let lifetime_start = VALUE_DROPS.load(Ordering::Relaxed);
                let store =
                    $store::<u64, Value, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
                        iterations * 4 + 16,
                        4,
                        BuildHasherDefault::default(),
                    );
                let initial = match case {
                    Case::Replace | Case::Keep => 2,
                    Case::Delete | Case::Mixed => iterations * 2,
                    Case::New | Case::DeleteMiss => 0,
                };
                for key in 0..initial {
                    assert!(store.insert(key as u64, Value(key as u64)).is_none());
                }
                let drop_start = VALUE_DROPS.load(Ordering::Relaxed);
                begin();
                for i in 0..iterations {
                    let keys = if matches!(case, Case::Replace | Case::Keep) {
                        [0, 1]
                    } else {
                        [(i * 2) as u64, (i * 2 + 1) as u64]
                    };
                    let observed = store
                        .transaction(keys, |entries| {
                            let observed = entries.map(|entry| entry.map(|e| e.value.0));
                            let changes = match case {
                                Case::Replace => [
                                    $change::set(Value((2 * (i + 1)) as u64)),
                                    $change::set(Value((2 * (i + 1) + 1) as u64)),
                                ],
                                Case::New => [
                                    $change::set(Value(keys[0] + 10_000)),
                                    $change::set(Value(keys[1] + 10_000)),
                                ],
                                Case::Delete | Case::DeleteMiss => {
                                    [$change::Delete, $change::Delete]
                                }
                                Case::Mixed => {
                                    [$change::set(Value(keys[0] + 10_000)), $change::Delete]
                                }
                                Case::Keep => [$change::Keep, $change::Keep],
                            };
                            (changes, observed)
                        })
                        .unwrap();
                    let expected = match case {
                        Case::Replace => [Some((2 * i) as u64), Some((2 * i + 1) as u64)],
                        Case::Keep => [Some(0), Some(1)],
                        Case::Delete | Case::Mixed => keys.map(Some),
                        Case::New | Case::DeleteMiss => [None, None],
                    };
                    assert_eq!(observed, expected);
                }
                let counts = end();
                let drops = VALUE_DROPS.load(Ordering::Relaxed) - drop_start;
                let (resident, created, expected_drops) = match case {
                    Case::Replace => (2, initial + iterations * 2, iterations * 2),
                    Case::New => (iterations * 2, iterations * 2, 0),
                    Case::Delete => (0, initial, initial),
                    Case::Mixed => (iterations, initial + iterations, initial),
                    Case::Keep => (2, initial, 0),
                    Case::DeleteMiss => (0, 0, 0),
                };
                assert_eq!(drops, expected_drops);
                assert_eq!(store.resident_len(), resident);
                let final_keys = if matches!(case, Case::Replace | Case::Keep) {
                    2
                } else {
                    iterations * 2
                };
                for key in 0..final_keys {
                    let expected = match case {
                        Case::Replace => Some((iterations * 2 + key) as u64),
                        Case::New => Some(key as u64 + 10_000),
                        Case::Delete | Case::DeleteMiss => None,
                        Case::Mixed => (key % 2 == 0).then_some(key as u64 + 10_000),
                        Case::Keep => Some(key as u64),
                    };
                    assert_eq!(store.read(&(key as u64), |v| v.map(|v| v.0)), expected);
                }
                drop(store);
                let total = VALUE_DROPS.load(Ordering::Relaxed) - lifetime_start;
                assert_eq!(total, created);
                assert_eq!(counts.allocations, counts.deallocations);
                assert_eq!(counts.allocated_bytes, counts.deallocated_bytes);
                print_counts($label, case, iterations, counts, drops, total);
            }
        }
    };
}

define_census!(before_census, "f7", BeforeStore, BeforeChange);
define_census!(after_census, "current", AfterStore, AfterChange);

struct Gate {
    entered: mpsc::SyncSender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

struct ReleaseOnDrop(Option<mpsc::SyncSender<()>>);

impl ReleaseOnDrop {
    fn release(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.release();
    }
}

struct Owned {
    id: usize,
    gate: Option<Arc<Gate>>,
    counts: Arc<[AtomicUsize; 4]>,
}

impl Drop for Owned {
    fn drop(&mut self) {
        if let Some(gate) = &self.gate {
            gate.entered.send(()).unwrap();
            gate.release.lock().unwrap().recv().unwrap();
        }
        self.counts[self.id].fetch_add(1, Ordering::Relaxed);
    }
}

macro_rules! define_lifetime {
    ($function:ident, $label:literal, $store:ident, $change:ident) => {
        fn $function() {
            for same_shard in [false, true] {
                for mode in ["replace", "delete", "mixed"] {
                    let keys = if same_shard { [1, 5] } else { [1, 2] };
                    let counts = Arc::new(std::array::from_fn(|_| AtomicUsize::new(0)));
                    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
                    let (release_tx, release_rx) = mpsc::sync_channel(1);
                    let gate = Arc::new(Gate { entered: entered_tx, release: Mutex::new(release_rx) });
                    let store = Arc::new($store::<u64, Owned, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
                        16, 4, BuildHasherDefault::default(),
                    ));
                    for (i, key) in keys.into_iter().enumerate() {
                        store.insert(key, Owned { id: i, gate: (i == 0).then(|| gate.clone()), counts: counts.clone() });
                    }
                    let (done_tx, done_rx) = mpsc::sync_channel(1);
                    let worker_store = store.clone();
                    let worker_counts = counts.clone();
                    let worker = std::thread::spawn(move || {
                        worker_store.transaction(keys, |entries| {
                            assert_eq!(entries.map(|e| e.map(|e| e.value.id)), [Some(0), Some(1)]);
                            let owned = |id| Owned { id, gate: None, counts: worker_counts.clone() };
                            let changes = match mode {
                                "replace" => [$change::set(owned(2)), $change::set(owned(3))],
                                "delete" => [$change::Delete, $change::Delete],
                                "mixed" => [$change::set(owned(2)), $change::Delete],
                                _ => unreachable!(),
                            };
                            (changes, ())
                        }).unwrap();
                        done_tx.send(()).unwrap();
                    });
                    // The guard always unblocks the destructor before unwinding.
                    let mut release = ReleaseOnDrop(Some(release_tx));
                    entered_rx.recv_timeout(Duration::from_secs(10)).expect("retired Drop did not begin");
                    assert!(matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty)), "transaction returned before synchronous Drop");
                    let observer_store = store.clone();
                    let (observed_tx, observed_rx) = mpsc::sync_channel(1);
                    let observer = std::thread::spawn(move || {
                        let observed = observer_store.transaction(keys, |entries| {
                            let observed = entries.map(|entry| entry.map(|e| e.value.id));
                            ([$change::Keep, $change::Keep], observed)
                        }).unwrap();
                        observed_tx.send(observed).unwrap();
                    });
                    let observed = observed_rx.recv_timeout(Duration::from_secs(10))
                        .expect("the complete declared lock set was not released before Drop");
                    let expected = match mode {
                        "replace" => [Some(2), Some(3)],
                        "delete" => [None, None],
                        "mixed" => [Some(2), None],
                        _ => unreachable!(),
                    };
                    assert_eq!(observed, expected);
                    assert!(matches!(done_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
                    release.release();
                    worker.join().unwrap();
                    observer.join().unwrap();
                    done_rx.recv().unwrap();
                    assert_eq!(counts[0].load(Ordering::Relaxed), 1);
                    assert_eq!(counts[1].load(Ordering::Relaxed), 1);
                    assert_eq!(counts[2].load(Ordering::Relaxed), 0);
                    assert_eq!(counts[3].load(Ordering::Relaxed), 0);
                    drop(store);
                    let expected_drops = match mode {
                        "replace" => [1, 1, 1, 1],
                        "delete" => [1, 1, 0, 0],
                        "mixed" => [1, 1, 1, 0],
                        _ => unreachable!(),
                    };
                    assert_eq!(std::array::from_fn::<_, 4, _>(|i| counts[i].load(Ordering::Relaxed)), expected_drops);
                    println!(
                        "{{\"kind\":\"drop_progress\",\"engine\":\"{}\",\"mode\":\"{mode}\",\"same_shard\":{same_shard},\"complete_lock_set_released\":true,\"publication_complete\":true,\"drop_synchronous\":true,\"exactly_once_destruction\":true}}",
                        $label,
                    );
                }
            }
        }
    };
}

define_lifetime!(before_lifetime, "f7", BeforeStore, BeforeChange);
define_lifetime!(after_lifetime, "current", AfterStore, AfterChange);

fn main() {
    let mut args = std::env::args().skip(1);
    let iterations = match args.next().as_deref() {
        None => 256,
        Some("--iterations") => args
            .next()
            .expect("missing iterations")
            .parse::<usize>()
            .expect("invalid iterations"),
        _ => panic!("usage: round8-retirement-census [--iterations N]"),
    };
    assert!(iterations > 0 && iterations <= 65_536);
    assert!(args.next().is_none());
    before_census(iterations);
    after_census(iterations);
    before_lifetime();
    after_lifetime();
}
