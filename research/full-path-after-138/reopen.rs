use nazo_state::{DurableStore, PersistentStore, WriteStore};
use std::{fs, path::Path, time::Instant};
#[repr(C)]
struct Timespec(i64, i64);
unsafe extern "C" {
    fn clock_gettime(clk: i32, t: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec(0, 0);
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.0 * 1_000_000_000 + t.1) as u64
}
fn key(i: usize, k: usize) -> Vec<u8> {
    let mut v = vec![0xc7; k];
    v[..8].copy_from_slice(&i.to_le_bytes());
    v
}
fn execute<const SYNC: bool>(p: &Path, mode: &str, n: usize, k: usize, v: usize) {
    let c = cpu();
    let s = Instant::now();
    let db = PersistentStore::<SYNC>::open_with_shards(p, 4).unwrap();
    let ns = s.elapsed().as_nanos();
    let cycles = cpu() - c;
    if mode == "make" {
        for i in 0..n {
            db.put(&key(i, k), &vec![i as u8; v], None).unwrap();
        }
        db.checkpoint().unwrap();
        return;
    }
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let peak = status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    for i in 0..n {
        db.read(&key(i, k), |bytes| {
            let val = bytes.unwrap();
            assert_eq!(val.len(), v);
            assert!(val.iter().all(|&b| b == i as u8));
        })
        .unwrap();
    }
    println!("{ns},{cycles},{peak}");
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let p = Path::new(&a[1]);
    let ext = a[2] == "extent";
    if a[3] == "make" {
        fs::create_dir(p).expect("create a fresh fixture directory");
        if ext {
            drop(DurableStore::open(p).unwrap());
        } else {
            drop(WriteStore::open(p).unwrap());
        }
    }
    let n = a[4].parse().unwrap();
    let k = a[5].parse().unwrap();
    let v = a[6].parse().unwrap();
    execute::<false>(p, &a[3], n, k, v);
}
