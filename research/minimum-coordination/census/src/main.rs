//! Allocation-call census, not a timing benchmark. This binary starts no threads.
use nazo_state::Change;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hash::{BuildHasherDefault, Hasher};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

const REPEATS: usize = 64;
const PAYLOAD_BYTES: usize = 4096;
const LABEL_BYTES: usize = 37;
static ENABLED: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static ZEROED: AtomicUsize = AtomicUsize::new(0);
static REALLOCS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOC_NEW_BYTES: AtomicUsize = AtomicUsize::new(0);
static REALLOC_OLD_BYTES: AtomicUsize = AtomicUsize::new(0);
static DEALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);
static CREATED: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);
static EXACT_DROPS: [AtomicUsize; 1024] = [const { AtomicUsize::new(0) }; 1024];

struct Counting;

// SAFETY: Every request is forwarded unchanged to System; the counters neither
// dereference caller storage nor allocate. ENABLED marks single-thread windows.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Relaxed) {
            ALLOCS.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
        }
        // SAFETY: The caller supplied a valid allocation layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if ENABLED.load(Relaxed) {
            ZEROED.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
        }
        // SAFETY: The caller supplied a valid allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if ENABLED.load(Relaxed) {
            REALLOCS.fetch_add(1, Relaxed);
            REALLOC_OLD_BYTES.fetch_add(layout.size(), Relaxed);
            REALLOC_NEW_BYTES.fetch_add(new_size, Relaxed);
        }
        // SAFETY: The caller supplied a live allocation and valid new size.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ENABLED.load(Relaxed) {
            DEALLOCS.fetch_add(1, Relaxed);
            DEALLOC_BYTES.fetch_add(layout.size(), Relaxed);
        }
        // SAFETY: The caller supplied a live allocation with its original layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[derive(Clone, Copy, Default)]
struct Counts {
    alloc: usize,
    zeroed: usize,
    realloc: usize,
    dealloc: usize,
    alloc_bytes: usize,
    realloc_new_bytes: usize,
    realloc_old_bytes: usize,
    dealloc_bytes: usize,
}

impl Counts {
    fn add(&mut self, other: Self) {
        self.alloc += other.alloc;
        self.zeroed += other.zeroed;
        self.realloc += other.realloc;
        self.dealloc += other.dealloc;
        self.alloc_bytes += other.alloc_bytes;
        self.realloc_new_bytes += other.realloc_new_bytes;
        self.realloc_old_bytes += other.realloc_old_bytes;
        self.dealloc_bytes += other.dealloc_bytes;
    }
    fn row(self, backend: &str, operation: &str, completed: usize) {
        assert!(!ENABLED.load(Relaxed));
        println!(
            "{{\"kind\":\"allocation\",\"backend\":\"{backend}\",\"operation\":\"{operation}\",\"completed\":{completed},\"alloc\":{},\"alloc_zeroed\":{},\"realloc\":{},\"dealloc\":{},\"alloc_requested_bytes\":{},\"realloc_new_requested_bytes\":{},\"realloc_old_requested_bytes\":{},\"dealloc_requested_bytes\":{}}}",
            self.alloc,
            self.zeroed,
            self.realloc,
            self.dealloc,
            self.alloc_bytes,
            self.realloc_new_bytes,
            self.realloc_old_bytes,
            self.dealloc_bytes
        );
    }
}

struct Window;
impl Drop for Window {
    fn drop(&mut self) {
        ENABLED.store(false, Relaxed);
    }
}

#[inline(never)]
fn count<R>(f: impl FnOnce() -> R) -> (R, Counts) {
    assert!(!ENABLED.load(Relaxed));
    for counter in [
        &ALLOCS,
        &ZEROED,
        &REALLOCS,
        &DEALLOCS,
        &ALLOC_BYTES,
        &REALLOC_NEW_BYTES,
        &REALLOC_OLD_BYTES,
        &DEALLOC_BYTES,
    ] {
        counter.store(0, Relaxed);
    }
    ENABLED.store(true, Relaxed);
    let window = Window;
    let result = black_box(f());
    drop(window);
    (
        result,
        Counts {
            alloc: ALLOCS.load(Relaxed),
            zeroed: ZEROED.load(Relaxed),
            realloc: REALLOCS.load(Relaxed),
            dealloc: DEALLOCS.load(Relaxed),
            alloc_bytes: ALLOC_BYTES.load(Relaxed),
            realloc_new_bytes: REALLOC_NEW_BYTES.load(Relaxed),
            realloc_old_bytes: REALLOC_OLD_BYTES.load(Relaxed),
            dealloc_bytes: DEALLOC_BYTES.load(Relaxed),
        },
    )
}

#[derive(Default)]
struct Identity(u64);
impl Hasher for Identity {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(b));
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn finish(&self) -> u64 {
        self.0 | (self.0 << 32)
    }
}
type HashBuilder = BuildHasherDefault<Identity>;

// Deliberately not Clone. Native allocation ownership enters and leaves Store.
struct Native {
    id: usize,
    bytes: Vec<u8>,
    label: String,
}
impl Native {
    #[inline(never)]
    fn new() -> Self {
        let id = CREATED.fetch_add(1, Relaxed);
        assert!(id < EXACT_DROPS.len());
        let bytes = vec![(id % 251 + 1) as u8; PAYLOAD_BYTES];
        let mut label = String::with_capacity(LABEL_BYTES);
        for _ in 0..LABEL_BYTES {
            label.push((b'A' + (id % 26) as u8) as char);
        }
        black_box(Self { id, bytes, label })
    }
    fn inspect(&self) -> usize {
        assert_eq!(self.bytes.len(), PAYLOAD_BYTES);
        assert_eq!(self.label.len(), LABEL_BYTES);
        assert!(self.bytes.iter().all(|&b| b == (self.id % 251 + 1) as u8));
        assert!(self.label.bytes().all(|b| b == b'A' + (self.id % 26) as u8));
        black_box(self.id)
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.inspect();
        assert_eq!(EXACT_DROPS[self.id].fetch_add(1, Relaxed), 0);
        DROPPED.fetch_add(1, Relaxed);
    }
}

macro_rules! keep_row {
    ($store:expr, $backend:expr, $n:expr) => {{
        let callbacks = Cell::new(0);
        let (_, counts) = count(|| {
            for _ in 0..REPEATS {
                let keys: [u64; $n] = std::array::from_fn(|i| i as u64);
                black_box(
                    $store
                        .transaction(keys, |entries| {
                            callbacks.set(callbacks.get() + 1);
                            let sum = entries
                                .iter()
                                .map(|entry| entry.unwrap().value.inspect())
                                .sum::<usize>();
                            (std::array::from_fn(|_| Change::Keep), sum)
                        })
                        .unwrap(),
                );
            }
        });
        assert_eq!(callbacks.get(), REPEATS);
        let expected = if $backend == "baseline" && $n != 0 {
            REPEATS
        } else {
            0
        };
        assert_eq!(counts.alloc + counts.zeroed, expected);
        assert_eq!(counts.dealloc, expected);
        assert_eq!(counts.realloc, 0);
        counts.row($backend, concat!("tx_keep_", stringify!($n)), REPEATS);
    }};
}

macro_rules! exercise {
    ($ty:ty, $backend:expr) => {{
        let before_created = CREATED.load(Relaxed);
        let before_dropped = DROPPED.load(Relaxed);
        let store = <$ty>::with_hasher_and_shards(128, 16, HashBuilder::default());
        for key in 0..8 {
            assert!(store.insert(key, Native::new()).is_none());
        }
        let (_, reads) = count(|| {
            for _ in 0..REPEATS {
                black_box(store.read(&0, |value| value.unwrap().inspect()));
            }
        });
        assert_eq!(
            reads.alloc + reads.zeroed + reads.realloc + reads.dealloc,
            0
        );
        reads.row($backend, "read", REPEATS);
        let (_, updates) = count(|| {
            for _ in 0..REPEATS {
                black_box(store.update(0, |value| (Change::Keep, value.unwrap().value.inspect())));
            }
        });
        assert_eq!(
            updates.alloc + updates.zeroed + updates.realloc + updates.dealloc,
            0
        );
        updates.row($backend, "update_keep", REPEATS);
        keep_row!(store, $backend, 0);
        keep_row!(store, $backend, 1);
        keep_row!(store, $backend, 2);
        keep_row!(store, $backend, 8);

        let mut construction = Counts::default();
        let mut replacement = Counts::default();
        for _ in 0..REPEATS {
            // Incoming values are materialized before enabling the Store window.
            let (incoming, prepared) = count(|| [Native::new(), Native::new()]);
            construction.add(prepared);
            let ids = incoming.each_ref().map(|value| value.id);
            let before = DROPPED.load(Relaxed);
            let ((), operation) = count(|| {
                store
                    .transaction([0, 1], |old| {
                        for entry in old {
                            entry.unwrap().value.inspect();
                        }
                        (incoming.map(Change::set), ())
                    })
                    .unwrap();
            });
            replacement.add(operation);
            assert_eq!(DROPPED.load(Relaxed) - before, 2);
            for (key, expected) in ids.into_iter().enumerate() {
                assert_eq!(
                    store.read(&(key as u64), |v| v.unwrap().inspect()),
                    expected
                );
            }
        }
        construction.row($backend, "replace_pair_construct_outside_store", REPEATS);
        replacement.row($backend, "tx_replace_pair", REPEATS);

        drop(store.remove(&0));
        drop(store.remove(&1));
        let mut construction = Counts::default();
        let mut deletion = Counts::default();
        for _ in 0..REPEATS {
            let (incoming, prepared) = count(|| [Native::new(), Native::new()]);
            construction.add(prepared);
            for (key, value) in incoming.into_iter().enumerate() {
                assert!(store.insert(key as u64, value).is_none());
            }
            let before = DROPPED.load(Relaxed);
            let ((), operation) = count(|| {
                store
                    .transaction([0, 1], |old| {
                        for entry in old {
                            entry.unwrap().value.inspect();
                        }
                        ([Change::Delete, Change::Delete], ())
                    })
                    .unwrap();
            });
            deletion.add(operation);
            assert_eq!(DROPPED.load(Relaxed) - before, 2);
            for key in [0, 1] {
                assert!(store.read(&key, |value| value.is_none()));
            }
        }
        construction.row($backend, "delete_pair_construct_outside_store", REPEATS);
        deletion.row($backend, "tx_delete_pair", REPEATS);
        let ((), final_drop) = count(|| drop(store));
        final_drop.row($backend, "store_final_drop", 1);
        let created = CREATED.load(Relaxed) - before_created;
        let dropped = DROPPED.load(Relaxed) - before_dropped;
        assert_eq!(created, dropped);
        println!(
            "{{\"kind\":\"lifetime\",\"backend\":\"{}\",\"created\":{},\"dropped\":{},\"live\":0}}",
            $backend, created, dropped
        );
    }};
}

fn main() {
    println!(
        "{{\"kind\":\"metadata\",\"threads\":1,\"repeats\":{REPEATS},\"vec_len\":{PAYLOAD_BYTES},\"string_len\":{LABEL_BYTES},\"timing\":false}}"
    );
    exercise!(nazo_state::Store<u64, Native, HashBuilder>, "baseline");
    exercise!(
        minimum_coordination_controls::stack::Store<u64, Native, HashBuilder>,
        "stack"
    );
    let created = CREATED.load(Relaxed);
    for drops in &EXACT_DROPS[..created] {
        assert_eq!(drops.load(Relaxed), 1);
    }
    assert_eq!(created, DROPPED.load(Relaxed));
    println!("{{\"kind\":\"exact_drop\",\"objects\":{created},\"exactly_once\":true}}");
}
