//! Measure an eight-byte revision update and verify every byte after the timed phase.
use nazo_state::Change;
use std::{env, hint::black_box, io, sync::Arc, time::Instant};

fn cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn measure(count: usize, stride: usize, mut update: impl FnMut(usize)) {
    let mut samples = Vec::with_capacity(count.div_ceil(stride));
    let cpu = cpu_ns();
    let start = Instant::now();
    for i in 0..count {
        if i % stride == 0 {
            let t = Instant::now();
            update(i);
            samples.push(t.elapsed().as_nanos());
        } else {
            update(i);
        }
    }
    let wall = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu;
    samples.sort_unstable();
    let q = |rank: usize| {
        if samples.len() >= 1000 / (1000 - rank) {
            samples[(samples.len() * rank).div_ceil(1000) - 1].to_string()
        } else {
            String::new()
        }
    };
    print!("{count},{wall},{cpu},{},{},{},{}", samples.len(), q(950), q(990), q(999));
}

#[cfg(not(baseline))]
fn step(field: &mut [u8; 8]) -> io::Result<()> {
    *field = (u64::from_le_bytes(*field) + 1).to_le_bytes();
    Ok(())
}

#[cfg(not(baseline))]
fn check(bytes: &[u8], k: u64, size: usize, expected: u64) {
    assert_eq!(bytes.len(), size);
    let (prefix, tail) = bytes.split_at(8);
    assert_eq!(u64::from_le_bytes(prefix.try_into().unwrap()), expected);
    assert!(tail.iter().all(|&b| b == k as u8));
}

// Expansion preserves static dispatch for both the Memory and durable views.
#[cfg(not(baseline))]
macro_rules! update {
    ($store:expr, $key:expr, $mode:expr) => {
        match $mode {
            "field" => assert!($store.update_field(&$key, 0, step).unwrap()),
            "whole" => $store.update(&$key, |old| {
                let mut value = old.unwrap().value.to_vec();
                step(value.first_chunk_mut().unwrap())?;
                Ok((Change::set(value), ()))
            }).unwrap(),
            _ => unreachable!(),
        }
    };
}

fn memory(mode: &str, size: usize, count: usize) {
    let keys = 64u64;
    assert!(size >= 8 && (count as u64).is_multiple_of(keys));
    #[cfg(baseline)]
    let store = nazo_state::Store::<u64, (u64, Arc<[u8]>)>::with_shards(0, 16);
    #[cfg(not(baseline))]
    let store = nazo_state::TypedStore::<u64, Vec<u8>>::from_bytes(Arc::new(nazo_state::ByteStore::new(16)));
    for k in 0..keys {
        #[cfg(baseline)]
        store.insert(k, (0, vec![k as u8; size - 8].into()));
        #[cfg(not(baseline))]
        {
            let mut value = vec![k as u8; size];
            value[..8].fill(0);
            store.set_owned(&k, value).unwrap();
        }
    }
    measure(count, 16, |i| {
        let k = black_box((i as u64).wrapping_mul(17) % keys);
        #[cfg(baseline)]
        store.update(k, |e| {
            let (n, tail) = e.unwrap().value;
            (Change::set((n + 1, Arc::clone(tail))), ())
        });
        #[cfg(not(baseline))]
        update!(store, k, mode);
    });
    for k in 0..keys {
        let expected = count as u64 / keys;
        #[cfg(baseline)]
        store.read(&k, |e| {
            let (n, tail) = e.unwrap();
            assert_eq!(*n, expected);
            assert_eq!(tail.len(), size - 8);
            assert!(tail.iter().all(|&b| b == k as u8));
        });
        #[cfg(not(baseline))]
        store.read(&k, |e| check(e.unwrap(), k, size, expected)).unwrap();
    }
    println!(",,");
}

#[cfg(not(baseline))]
fn persistent<const SYNC: bool>(mode: &str, size: usize, count: usize, dir: &str) {
    let db = Arc::new(nazo_state::PersistentStore::<SYNC>::open_with_shards(dir, 16).unwrap());
    let store = db.typed::<u64, Vec<u8>>();
    let k = 17u64;
    let mut value = vec![k as u8; size];
    value[..8].fill(0);
    store.set_owned(&k, value).unwrap();
    measure(count, 1, |_| update!(store, k, mode));
    drop(store);
    drop(db);
    let bytes: u64 = std::fs::read_dir(dir).unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len()).sum();
    let start = Instant::now();
    let reopened = nazo_state::PersistentStore::<SYNC>::open_with_shards(dir,16).unwrap();
    let elapsed = start.elapsed().as_nanos();
    reopened.read(&k.to_le_bytes(), |v| check(v.unwrap(), k, size, count as u64)).unwrap();
    println!(",{bytes},{elapsed}");
}

fn main() {
    let a: Vec<_> = env::args().collect();
    let size = a[3].parse().unwrap();
    let count = a[4].parse().unwrap();
    match a[1].as_str() {
        "memory" => memory(&a[2], size, count),
        #[cfg(not(baseline))]
        "write" => persistent::<false>(&a[2], size, count, &a[5]),
        #[cfg(not(baseline))]
        "sync" => persistent::<true>(&a[2], size, count, &a[5]),
        _ => unreachable!(),
    }
}
