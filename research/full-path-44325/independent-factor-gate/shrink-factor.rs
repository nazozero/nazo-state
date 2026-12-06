use nazo_state::ByteStore;
use std::{env, fs, time::Instant};

fn key(i: u64) -> [u8; 8] {
    i.wrapping_mul(0x9e3779b185ebca87).to_be_bytes()
}

fn value(i: u64) -> [u8; 64] {
    let mut value = [17; 64];
    value[..8].copy_from_slice(&key(i));
    value
}

fn pss_kib() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn main() {
    let trim = match env::args().nth(1).as_deref() {
        Some("trim") => true,
        Some("hold") => false,
        _ => panic!("expected trim or hold"),
    };
    let n = 1_048_576;
    let keep = 1024;
    let db = ByteStore::new(64);
    for i in 0..n {
        db.set(&key(i), &value(i));
    }
    for i in keep..n {
        assert!(db.delete(&key(i)).unwrap());
    }
    let before = pss_kib();
    let start = Instant::now();
    if trim {
        db.shrink_to_fit();
    }
    let maintenance_ns = start.elapsed().as_nanos();
    let after = pss_kib();
    for i in 0..n {
        assert_eq!(
            db.read(&key(i), |v| v.map(|v| v == value(i))),
            (i < keep).then_some(true)
        );
    }
    let start = Instant::now();
    for i in keep..n {
        db.set(&key(i), &value(i));
    }
    let refill_ns = start.elapsed().as_nanos();
    for i in 0..n {
        assert!(db.read(&key(i), |v| v.is_some_and(|v| v == value(i))));
    }
    println!("{before} {after} {maintenance_ns} {refill_ns} {}", pss_kib());
}
