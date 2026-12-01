use nazo_state::{Change, DurableStore};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

struct Count;
static ALLOC: AtomicU64 = AtomicU64::new(0);
static REALLOC: AtomicU64 = AtomicU64::new(0);
#[global_allocator]
static COUNT: Count = Count;
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        REALLOC.fetch_add(1, Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
#[repr(C)]
#[derive(Default)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
}
fn cpu_ns() -> u64 {
    let mut t = Timespec::default();
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.sec * 1_000_000_000 + t.nsec) as u64
}
fn rss() -> (u64, u64) {
    let m = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |key: &str| {
        m.lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    (field("Rss:"), field("Pss:"))
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let n: u64 = a[2].parse().unwrap();
    let workload = a[3].as_str();
    let mode = a[4].as_str();
    let db = DurableStore::<u64, u64>::open_with_shards(dir, 16)?;
    if workload == "seed" {
        for i in 0..n {
            let k = i * 2;
            db.transaction([k, k + 1], |_| ([Change::set(k), Change::set(k + 1)], ()))?;
        }
        return db.checkpoint();
    }
    let mut times = Vec::with_capacity(n as usize);
    let alloc0 = ALLOC.load(Relaxed);
    let realloc0 = REALLOC.load(Relaxed);
    let cpu0 = cpu_ns();
    let start = Instant::now();
    for i in 0..n {
        let k = i * 2;
        let t = Instant::now();
        match (workload, mode) {
            ("replace", "static") => db.transaction([k, k + 1], |_| {
                ([Change::set(k + 1), Change::set(k + 2)], ())
            })?,
            ("replace", "dynamic") => db.replace_many_owned(vec![(k, k + 1), (k + 1, k + 2)])?,
            ("remove", "static") => {
                let live = db.transaction([k, k + 1], |old| {
                    let count = old.iter().filter(|v| v.is_some()).count();
                    ([Change::Delete, Change::Delete], count)
                })?;
                assert_eq!(black_box(live), 2);
            }
            ("remove", "dynamic") => {
                assert_eq!(black_box(db.remove_many_owned(vec![k, k + 1])?), 2)
            }
            _ => panic!("invalid workload or API"),
        }
        times.push(t.elapsed().as_nanos() as u64);
    }
    let wall = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu0;
    let alloc = ALLOC.load(Relaxed) - alloc0;
    let realloc = REALLOC.load(Relaxed) - realloc0;
    let (rss, pss) = rss();
    for key in 0..(n * 2) {
        let want = (workload == "replace").then_some(key + 1);
        assert_eq!(db.read(&key, |v| v.copied())?, want);
    }
    drop(db);
    let db = DurableStore::<u64, u64>::open_with_shards(dir, 16)?;
    for key in 0..(n * 2) {
        let want = (workload == "replace").then_some(key + 1);
        assert_eq!(db.read(&key, |v| v.copied())?, want);
    }
    for t in &times {
        println!("{t}");
    }
    println!("RESULT {wall} {cpu} {alloc} {realloc} {rss} {pss}");
    Ok(())
}
