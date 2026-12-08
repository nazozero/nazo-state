use nazo_state::{DurableStore, WriteStore};
use std::{env, time::Instant};
fn main() {
    let a: Vec<_> = env::args().collect();
    let size: usize = a[2].parse().unwrap();
    let n: usize = a[3].parse().unwrap();
    let keys: Vec<_> = (0..64u64).map(u64::to_le_bytes).collect();
    drop(WriteStore::open(&a[1]).unwrap());
    let db = DurableStore::open_with_shards(&a[1], 16).unwrap();
    let callers: usize = env::var("CALLERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let worker = |c: usize| {
        let mut value = vec![7; size];
        let mut record = Vec::with_capacity(n / callers);
        for i in (c..n).step_by(callers) {
            value[..8].copy_from_slice(&(i as u64).to_le_bytes());
            let t = Instant::now();
            db.put(&keys[i % 64], &value, None).unwrap();
            record.push(t.elapsed().as_nanos() as u64);
        }
        record
    };
    let inline = env::var_os("SINGLE_INLINE").is_some();
    let start = Instant::now();
    let mut sample = if inline {
        assert_eq!(callers, 1);
        worker(0)
    } else {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..callers)
                .map(|c| scope.spawn(move || worker(c)))
                .collect();
            jobs.into_iter()
                .flat_map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        })
    };
    let elapsed = start.elapsed().as_secs_f64();
    drop(db);
    let db = WriteStore::open(&a[1]).unwrap();
    for (k, key) in keys.iter().enumerate().take(n) {
        let last = (n - 1 - k) / 64 * 64 + k;
        db.read(key, |slot| {
            assert_eq!(&slot.unwrap()[..8], &(last as u64).to_le_bytes())
        })
        .unwrap();
    }
    sample.sort_unstable();
    println!(
        "{:.1},{}",
        n as f64 / elapsed,
        sample[(99 * n).div_ceil(100) - 1]
    );
}
