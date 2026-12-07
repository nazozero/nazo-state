use nazo_state::{ByteStore, TypedStore};
use std::{hint::black_box, sync::Arc, time::Instant};
fn time(count: usize, mut get: impl FnMut(u64) -> Option<u64>) -> u128 {
    let start = Instant::now();
    for i in 0..count.max(262_144) * 4 {
        let key = (i.wrapping_mul(2654435761) & (count - 1)) as u64;
        assert_eq!(black_box(get(key)), Some(key));
    }
    start.elapsed().as_nanos()
}
fn main() {
    let n = std::env::args().nth(1).unwrap().parse::<usize>().unwrap();
    let typed = TypedStore::<u64, u64>::from_bytes(Arc::new(ByteStore::new(256)));
    for i in 0..n as u64 {
        typed.set(&i, &i).unwrap();
    }
    let raw = |k: u64| {
        typed.raw().read(&k.to_le_bytes(), |v| {
            v.map(|v| u64::from_le_bytes(v.try_into().unwrap()))
        })
    };
    let forward = |k: u64| typed.read(&k, |v| v).unwrap();
    // Both paths run on the same pages, keys, values, table and hash seed.
    time(n, raw);
    time(n, forward);
    for r in 0..6 {
        let (a, b) = if r % 2 == 0 {
            (time(n, raw), time(n, forward))
        } else {
            let b = time(n, forward);
            (time(n, raw), b)
        };
        println!("{},{},{a},{b}", r + 1, n);
    }
}
