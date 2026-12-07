//! Standalone consumer. Compile with --cfg count_alloc for a separate allocation census.
use nazo_state::NazoState;
use std::hint::black_box;
use std::time::Instant;

#[cfg(count_alloc)]
mod census {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering};
    pub static CALLS: AtomicU64 = AtomicU64::new(0);
    pub struct Alloc;
    unsafe impl GlobalAlloc for Alloc {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            CALLS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            CALLS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.realloc(p, l, n) }
        }
    }
    #[global_allocator]
    static ALLOC: Alloc = Alloc;
}
fn calls() -> u64 {
    #[cfg(count_alloc)]
    {
        census::CALLS.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(count_alloc))]
    {
        0
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let count: usize = args[1].parse().unwrap();
    let reps: usize = args[2].parse().unwrap();
    let db = NazoState::new();
    let store = db.collection::<u64, u64>("numbers");
    let keys: Vec<_> = (0..count as u64).collect();
    let refs: Vec<_> = keys.iter().collect();
    for &k in &keys {
        store.set(&k, &(k + 1)).unwrap();
    }
    let batch = || {
        store
            .read_many(black_box(&refs), |snapshot| {
                let mut sum = 0u64;
                for i in 0..snapshot.len() {
                    sum += snapshot.get(i)?.unwrap();
                }
                Ok(sum)
            })
            .unwrap()
    };
    let expected = keys.iter().map(|k| k + 1).sum::<u64>();
    for _ in 0..2000 {
        assert_eq!(batch(), expected);
    }
    let before = calls();
    let t = Instant::now();
    let mut checksum = 0;
    let mut samples = Vec::with_capacity(reps.div_ceil(128));
    for i in 0..reps {
        if i % 128 == 0 {
            let t = Instant::now();
            checksum += batch();
            samples.push(t.elapsed().as_nanos() as u64);
        } else {
            checksum += batch();
        }
    }
    let ns = t.elapsed().as_nanos() as u64;
    let allocations = calls() - before - u64::from(cfg!(count_alloc)); // sample vector
    assert_eq!(checksum, expected * reps as u64);
    samples.sort_unstable();
    println!(
        "{} {} {} {} {} {}",
        count,
        reps,
        ns,
        samples[(samples.len() - 1) * 99 / 100],
        samples[(samples.len() - 1) * 999 / 1000],
        allocations
    );
}
