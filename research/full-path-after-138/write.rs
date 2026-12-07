use nazo_state::{PersistentStore, WriteStore};
use std::path::Path;
use std::{fs, time::Instant};
#[repr(C)]
struct Timespec(i64, i64);
unsafe extern "C" {
    fn clock_gettime(clk: i32, time: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec(0, 0);
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.0 * 1_000_000_000 + t.1) as u64
}
fn verify<const S: bool>(p: &Path, n: usize, size: usize) {
    let db = PersistentStore::<S>::open_with_shards(p, 4).unwrap();
    for i in 0..n {
        db.read(&i.to_le_bytes(), |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), size);
            assert_eq!(&v[..8], &i.to_le_bytes());
            assert!(v[8..].iter().all(|&v| v == 0xc5));
        })
        .unwrap();
    }
}
fn run<const S: bool>(p: &Path, mode: &str, n: usize, size: usize, chunks: usize) {
    if mode == "read" {
        verify::<S>(p, n, size);
        return;
    }
    let mut times = Vec::with_capacity(n * chunks);
    let mut nanos = 0u64;
    let mut cycles = 0u64;
    for _ in 0..chunks {
        fs::create_dir(p).expect("create a fresh benchmark directory");
        drop(WriteStore::open_with_shards(p, 4).unwrap());
        let db = PersistentStore::<S>::open_with_shards(p, 4).unwrap();
        let mut v = vec![0xc5; size];
        let start = Instant::now();
        let c = cpu();
        for i in 0..n {
            v[..8].copy_from_slice(&i.to_le_bytes());
            let t = Instant::now();
            db.put(&i.to_le_bytes(), &v, None).unwrap();
            times.push(t.elapsed().as_nanos() as u64);
        }
        cycles += cpu() - c;
        nanos += start.elapsed().as_nanos() as u64;
        if mode == "exit" {
            std::process::exit(0);
        }
        drop(db);
        verify::<S>(p, n, size);
        fs::remove_dir_all(p).unwrap();
    }
    times.sort_unstable();
    let p99 = times[(times.len() * 99).div_ceil(100) - 1];
    println!("{},{},{},{}", times.len(), nanos, cycles, p99);
}
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let p = Path::new(&a[1]);
    let (n, size, chunks) = (
        a[4].parse().unwrap(),
        a[5].parse().unwrap(),
        a[6].parse().unwrap(),
    );
    if a[2] == "sync" {
        run::<true>(p, &a[3], n, size, chunks)
    } else {
        run::<false>(p, &a[3], n, size, chunks)
    }
}
