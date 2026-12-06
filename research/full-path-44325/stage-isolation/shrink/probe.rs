use nazo_state::ByteStore;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    env, fs,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Instant,
};

struct Probe;
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LARGE_CALLS: AtomicU64 = AtomicU64::new(0);
static LARGE_BYTES: AtomicU64 = AtomicU64::new(0);
fn note(p: *mut u8, size: usize) {
    if size >= 4096 && !p.is_null() && ACTIVE.load(Relaxed) {
        LARGE_CALLS.fetch_add(1, Relaxed);
        LARGE_BYTES.fetch_add(size as u64, Relaxed);
    }
}
unsafe impl GlobalAlloc for Probe {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        note(p, l.size());
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        note(p, l.size());
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let p = unsafe { System.realloc(p, l, n) };
        note(p, n);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static GLOBAL: Probe = Probe;

fn key(i: u64) -> [u8; 8] {
    i.wrapping_mul(0x9e3779b185ebca87).to_be_bytes()
}
fn value(i: u64) -> [u8; 64] {
    let mut v = [17; 64];
    v[..8].copy_from_slice(&key(i));
    v
}
fn pss() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|s| s.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn main() {
    let mut a = env::args().skip(1);
    let trim = match a.next().as_deref() {
        Some("trim") => true,
        Some("hold") => false,
        _ => panic!("expected trim or hold"),
    };
    let target: u64 = a.next().unwrap().parse().unwrap();
    let count = a.next().as_deref() == Some("count");
    let (n, keep) = (1_048_576, 1024);
    assert!((keep..=n).contains(&target));
    let db = ByteStore::new(64);
    for i in 0..n {
        db.set(&key(i), &value(i));
    }
    for i in keep..n {
        assert!(db.delete(&key(i)).unwrap());
    }
    let before = pss();
    let start = Instant::now();
    if trim {
        db.shrink_to_fit();
    }
    let maintenance = start.elapsed().as_nanos();
    let after = pss();
    ACTIVE.store(count, Relaxed);
    let begin = Instant::now();
    for i in keep..target {
        db.set(&key(i), &value(i));
    }
    let refill = begin.elapsed().as_nanos();
    ACTIVE.store(false, Relaxed);
    let calls = LARGE_CALLS.load(Relaxed);
    let bytes = LARGE_BYTES.load(Relaxed);
    let refill_pss = pss();
    for i in 0..n {
        assert_eq!(
            db.read(&key(i), |v| v.map(|v| v == value(i))),
            (i < target).then_some(true)
        );
    }
    println!("{before} {after} {refill_pss} {maintenance} {refill} {calls} {bytes}");
}
