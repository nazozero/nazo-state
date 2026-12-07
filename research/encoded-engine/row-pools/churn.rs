//! Counts top-level allocator calls for the measured, single-threaded loop.
use nazo_state::ByteStore;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Instant,
};
struct Meter;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static GROWS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
// SAFETY: each operation delegates the identical pointer, size and layout to
// the system allocator. The counters have no dynamic allocation or callbacks.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        FREES.fetch_add(1, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, old: Layout, n: usize) -> *mut u8 {
        GROWS.fetch_add(1, Relaxed);
        unsafe { System.realloc(p, old, n) }
    }
}
#[global_allocator]
static METER: Meter = Meter;
fn counts() -> [u64; 3] {
    [&ALLOCS, &GROWS, &FREES].map(|v| v.load(Relaxed))
}
fn main() {
    let case = std::env::args().nth(1).unwrap();
    let db = ByteStore::new(1);
    if case == "take" {
        db.set(&[1; 8], &[1; 64]);
        db.set(&[2; 8], &[2; 28]);
        let old = db.read(&[2; 8], |v| v.unwrap().as_ptr());
        let before = counts();
        let start = Instant::now();
        let owned = db.take(&[2; 8]).unwrap();
        let ns = start.elapsed().as_nanos();
        let [a, r, f] = counts();
        assert_eq!(owned.as_slice(), &[2; 28]);
        println!(
            "{case},{ns},{},{},{},{}",
            a - before[0],
            r - before[1],
            f - before[2],
            old == owned.as_ptr()
        );
        return;
    }
    if case == "anchored" {
        db.set(&[1; 8], &[1; 16]);
        db.set(&[2; 8], &[2; 17]);
    }
    db.set(&[3; 8], &[3; 16]);
    let before = counts();
    let start = Instant::now();
    for i in 0..524288 {
        let value = &[3; 17][..if i % 2 == 0 { 17 } else { 16 }];
        db.set(&[3; 8], value);
    }
    let ns = start.elapsed().as_nanos();
    let [a, r, f] = counts();
    assert_eq!(db.get_owned(&[3; 8]).unwrap(), [3; 16]);
    println!(
        "{case},{ns},{},{},{},",
        a - before[0],
        r - before[1],
        f - before[2]
    );
}
