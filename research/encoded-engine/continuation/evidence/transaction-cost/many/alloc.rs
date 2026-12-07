// External allocation diagnostic for a single-threaded consumer.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering::Relaxed};
struct Counters;
#[global_allocator]
static ALLOC: Counters = Counters;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);
static LIVE_DELTA: AtomicIsize = AtomicIsize::new(0);
static PEAK_DELTA: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counters {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if ACTIVE.load(Relaxed) && !ptr.is_null() {
            COUNT.fetch_add(1, Relaxed);
            REQUESTED.fetch_add(layout.size(), Relaxed);
            let size = layout.size() as isize;
            let live = LIVE_DELTA.fetch_add(size, Relaxed) + size;
            PEAK_DELTA.fetch_max(live, Relaxed);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ACTIVE.load(Relaxed) {
            LIVE_DELTA.fetch_sub(layout.size() as isize, Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}
fn allocation_sample(mut repeat: impl FnMut()) {
    ACTIVE.store(true, Relaxed);
    repeat();
    ACTIVE.store(false, Relaxed);
    println!(
        "{},{},{},{}",
        COUNT.load(Relaxed),
        REQUESTED.load(Relaxed),
        PEAK_DELTA.load(Relaxed),
        LIVE_DELTA.load(Relaxed)
    );
}
use nazo_state::{ByteStore, Change, TypedStore};
use std::{
    hint::black_box,
    sync::Arc,
    time::{Duration, Instant},
};

fn measured(count: usize, mut repeat: impl FnMut(usize)) {
    // Bring the hot group to its steady physical shape, then count one call.
    let halfway = count / 2;
    for i in 0..halfway {
        repeat(i);
    }
    allocation_sample(|| repeat(halfway));
    for i in halfway + 1..count {
        repeat(i);
    }
}
fn run<const N: usize>(scenario: &str, shards: usize, count: usize) {
    let raw = Arc::new(ByteStore::new(shards));
    let groups = 8usize;
    let keys = |i: usize| std::array::from_fn::<_, N, _>(|j| ((i % groups) * N + j) as u64);
    let finish = count / groups;
    assert!(count.is_multiple_of(groups));
    let origin = Instant::now() + Duration::from_secs(3600);
    if scenario == "resize" {
        let store = TypedStore::<u64, Vec<u8>>::from_bytes(Arc::clone(&raw));
        for k in 0..groups * N {
            store.set_owned(&(k as u64), vec![0; 8]).unwrap();
        }
        measured(count, |i| {
            let keys = keys(i);
            let expected = (i / groups) as u64;
            store
                .transaction(keys.each_ref(), |entries| {
                    let mut slot = 0;
                    Ok((
                        entries.map(|entry| {
                            let old = entry.unwrap().value;
                            let n = u64::from_le_bytes(*old.first_chunk::<8>().unwrap());
                            assert_eq!(n, expected);
                            let mut v = vec![keys[slot] as u8; if n % 2 == 0 { 128 } else { 8 }];
                            v[..8].copy_from_slice(&(n + 1).to_le_bytes());
                            slot += 1;
                            Change::set(v)
                        }),
                        (),
                    ))
                })
                .unwrap();
        });
        for k in 0..groups * N {
            store
                .read(&(k as u64), |v| {
                    let v = v.unwrap();
                    assert_eq!(u64::from_le_bytes(*v.first_chunk().unwrap()), finish as u64);
                    assert_eq!(v.len(), if finish % 2 == 1 { 128 } else { 8 });
                    assert!(v[8..].iter().all(|&b| b == k as u8));
                })
                .unwrap();
        }
    } else {
        let store = TypedStore::<u64, u64>::from_bytes(Arc::clone(&raw));
        let keep = scenario == "keep";
        for k in 0..groups * N {
            let key = k as u64;
            store.set(&key, &0).unwrap();
            if scenario == "ttl" {
                store
                    .expire(&key, Some(origin + Duration::from_nanos(key)))
                    .unwrap();
            }
        }
        measured(count, |i| {
            let keys = keys(i);
            let expected = if keep { 0 } else { (i / groups) as u64 };
            store
                .transaction(keys.each_ref(), |entries| {
                    Ok((
                        entries.map(|v| {
                            let e = v.unwrap();
                            assert_eq!(e.value, expected);
                            if keep {
                                Change::Keep
                            } else {
                                Change::Put {
                                    value: e.value + 1,
                                    expires_at: e.expires_at,
                                }
                            }
                        }),
                        (),
                    ))
                })
                .unwrap();
        });
        for k in 0..groups * N {
            let key = k as u64;
            assert_eq!(
                store.read(&key, |v| v).unwrap(),
                Some(if keep { 0 } else { finish as u64 })
            );
            let expected = (scenario == "ttl").then_some(origin + Duration::from_nanos(key));
            assert_eq!(raw.expiration(&key.to_le_bytes()), Some(expected));
        }
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let sh = a[2].parse().unwrap();
    match a[1].as_str() {
        "3" => run::<3>(&a[3], sh, 65536),
        "8" => run::<8>(&a[3], sh, 32768),
        "64" => run::<64>(&a[3], sh, 8192),
        _ => unreachable!(),
    }
}
