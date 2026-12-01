// Standalone diagnostic outside the measured engine. A single thread enables its
// allocator only during the public API call; prefill, reset and I/O are excluded.
use nazo_state::{Change, Store};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

struct Counter;
#[global_allocator]
static ALLOC: Counter = Counter;
static ON: AtomicBool = AtomicBool::new(false);
static N_ALLOC: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
static N_32: AtomicUsize = AtomicUsize::new(0);
static N_FREE: AtomicUsize = AtomicUsize::new(0);
static N_REALLOC: AtomicUsize = AtomicUsize::new(0);

fn add(size: usize) {
    if ON.load(Relaxed) {
        N_ALLOC.fetch_add(1, Relaxed);
        BYTES.fetch_add(size, Relaxed);
        if size == 32 {
            N_32.fetch_add(1, Relaxed);
        }
    }
}
// SAFETY: all four operations forward pointers, layout and sizes unmodified to
// System. The counter uses fixed static atomics and performs no allocation.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        add(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if ON.load(Relaxed) {
            N_FREE.fetch_add(1, Relaxed);
        }
        unsafe { System.dealloc(p, layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if ON.load(Relaxed) {
            N_REALLOC.fetch_add(1, Relaxed);
        }
        unsafe { System.realloc(p, layout, size) }
    }
}
const REP: usize = 1024;

fn measure(name: &str, mut call: impl FnMut(), mut reset: impl FnMut()) {
    let fields = [&N_ALLOC, &BYTES, &N_32, &N_FREE, &N_REALLOC];
    for v in fields {
        v.store(0, Relaxed);
    }
    for _ in 0..REP {
        ON.store(true, Relaxed);
        call();
        ON.store(false, Relaxed);
        reset();
    }
    let [alloc, bytes, size32, free, grow] = fields.map(|v| v.load(Relaxed));
    println!("{name},{REP},{alloc},{bytes},{size32},{free},{grow}");
}
fn put<const N: usize>(name: &str, store: &Store<u64, i64>, keys: [u64; N]) {
    measure(
        name,
        || {
            store
                .transaction(black_box(keys), |seen| {
                    (seen.map(|v| Change::set(*v.unwrap().value + 1)), ())
                })
                .unwrap()
        },
        || {},
    );
    for k in keys {
        store.read(&k, |v| assert_eq!(v, Some(&(REP as i64))));
        store.insert(k, 0);
    }
}
fn main() {
    println!("cell,calls,allocations,bytes,alloc32,frees,reallocations");
    let hasher = RandomState::new();
    let s = Store::with_hasher_and_shards(8192, 64, hasher.clone());
    let shard = |k: u64| ((hasher.hash_one(k) >> 32) & 63) as usize;
    let mut buckets = vec![Vec::new(); 64];
    for k in 0.. {
        let b = &mut buckets[shard(k)];
        if b.len() < 3 {
            b.push(k);
        }
        if buckets.iter().all(|v| v.len() == 3) {
            break;
        }
    }
    for k in buckets.iter().flatten() {
        s.insert(*k, 0);
    }
    let same = [buckets[0][0], buckets[0][1]];
    let diff = [buckets[0][0], buckets[1][0]];
    put("put0", &s, []);
    put("put1", &s, [same[0]]);
    put("put2_same", &s, same);
    put("put2_distinct", &s, diff);
    put("put3_same", &s, [same[0], same[1], buckets[0][2]]);
    put("put3_distinct", &s, [diff[0], diff[1], buckets[2][0]]);
    put::<64>("put64_distinct", &s, std::array::from_fn(|i| buckets[i][0]));
    measure(
        "duplicate2",
        || {
            assert!(
                s.transaction(black_box([same[0]; 2]), |_| -> ([Change<i64>; 2], ()) {
                    panic!("duplicate callback")
                })
                .is_err()
            );
        },
        || {},
    );
    measure(
        "keep2",
        || {
            s.transaction(black_box(diff), |v| {
                assert!(v.iter().all(Option::is_some));
                ([Change::Keep, Change::Keep], ())
            })
            .unwrap()
        },
        || {},
    );
    measure(
        "delete2",
        || {
            s.transaction(black_box(diff), |v| {
                assert!(v.iter().all(Option::is_some));
                ([Change::Delete, Change::Delete], ())
            })
            .unwrap()
        },
        || {
            for k in diff {
                assert!(s.insert(k, 0).is_none());
            }
        },
    );
    measure(
        "read",
        || {
            s.read(black_box(&diff[0]), |v| assert!(v.is_some()));
        },
        || {},
    );
    measure(
        "existing_insert",
        || {
            assert!(s.insert(black_box(diff[0]), 0).is_some());
        },
        || {},
    );
}
