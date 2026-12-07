use nazo_state::ByteStore;
use std::hint::black_box;
use std::time::{Duration, Instant};

fn pss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find(|line| line.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

// A permutation modulo 2^60 yields distinct nanosecond deadlines in mixed order.
fn deadline(at: Instant, index: usize) -> Instant {
    const MASK: u64 = (1 << 60) - 1;
    let mut x = index as u64;
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9) & MASK;
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb) & MASK;
    at + Duration::from_nanos(x ^ (x >> 31))
}

fn main() {
    let mut args = std::env::args().skip(1);
    let scenario = args.next().unwrap();
    let n: usize = args.next().unwrap().parse().unwrap();
    assert!(n.is_power_of_two() && (n as u64) < (1 << 60));
    let store = ByteStore::new(1);
    let at = Instant::now() + Duration::from_secs(3600);
    if scenario != "fresh" {
        store.set(b"old", &[31; 100]);
        assert!(store.expire(b"old", Some(at)).unwrap());
        if scenario != "one-survivor" {
            assert!(store.delete(b"old").unwrap());
        }
    }
    let start = Instant::now();
    if scenario != "no-shrink" {
        store.shrink_to_fit();
    }
    let shrink_ns = start.elapsed().as_nanos();
    let base_pss = pss_kib();
    let value_len = |i: usize| {
        if scenario == "wide" || (scenario == "alternating" && i % 2 == 1) {
            100
        } else {
            8
        }
    };
    let start = Instant::now();
    for i in 0..n {
        let key = (i as u64).to_le_bytes();
        let mut value = [0x71; 100];
        value[..8].copy_from_slice(&key);
        let deadline = (scenario == "ttl").then(|| deadline(at, i));
        store.put(&key, &value[..value_len(i)], deadline).unwrap();
    }
    let put_ns = start.elapsed().as_nanos();
    let filled_pss = pss_kib();
    let start = Instant::now();
    for i in 0..(2 * n) {
        let index = i.wrapping_mul(2654435761) & (n - 1);
        let key = (index as u64).to_le_bytes();
        store.read(&key, |v| {
            let value = v.unwrap();
            assert_eq!(&value[..8], &key);
            assert_eq!(value.len(), value_len(index));
            black_box(value.last());
        });
    }
    let hit_ns = start.elapsed().as_nanos();
    // Full content and independent exact deadlines are checked outside the timed read phase.
    if scenario == "ttl" {
        for i in 0..n {
            let key = (i as u64).to_le_bytes();
            assert_eq!(
                store.expiration(&key),
                Some(Some(deadline(at, i)))
            );
        }
    }
    let start = Instant::now();
    let mut returned_capacity = 0_u64;
    for i in 0..n {
        let key = (i as u64).to_le_bytes();
        let value = store.take(&key).unwrap();
        assert_eq!(value.len(), value_len(i));
        assert_eq!(&value[..8], &key);
        assert!(value[8..].iter().all(|b| *b == 0x71));
        returned_capacity += value.capacity() as u64;
    }
    let take_ns = start.elapsed().as_nanos();
    if scenario == "one-survivor" {
        assert_eq!(store.expiration(b"old"), Some(Some(at)));
        assert_eq!(store.take(b"old"), Some(vec![31; 100]));
    }
    println!("{shrink_ns},{put_ns},{hit_ns},{take_ns},{base_pss},{filled_pss},{returned_capacity}");
}
