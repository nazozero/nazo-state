use nazo_state::ByteStore;
use std::{hint::black_box, time::Instant};
fn main() {
    let db = ByteStore::new(256);
    let n = 1_048_576usize;
    let mut data = [0; 12];
    let clock = Instant::now();
    for i in 0..n {
        let k = (i as u64).to_le_bytes();
        data[0..8].copy_from_slice(&k);
        db.set(&k, if i < n / 16 { &data[..8] } else { &data });
    }
    let put = clock.elapsed();
    let mem = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let pss = mem
        .lines()
        .find(|s| s.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let clock = Instant::now();
    for i in 0..n * 4 {
        let k = (i.wrapping_mul(2654435761) & (n - 1)) as u64;
        db.read(&k.to_le_bytes(), |v| {
            let v = v.unwrap();
            assert_eq!(&v[..8], &k.to_le_bytes());
            black_box(v.len());
        });
    }
    println!("{},{},{}", put.as_nanos(), clock.elapsed().as_nanos(), pss);
}
