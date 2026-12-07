//! Linux x86-64. Arguments: rows, key bytes, value bytes, mode.
//! Modes are take, seeded (pre-fill), conditional, exchange, drop and cycle.
//! Output: inputs, operation wall/CPU ns, operation P99 ns, held Vec capacity
//! in bytes, held PSS delta KiB, and final destruction wall/CPU ns.
use nazo_state::ByteStore;
use std::{hint::black_box, time::Instant};
fn pss() -> usize {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
fn cpu() -> u64 {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, val: *mut Timespec) -> i32;
    }
    let mut t = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut t) }, 0);
    (t.sec as u64) * 1_000_000_000 + (t.nsec as u64)
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let rows = a[1].parse::<u32>().unwrap();
    let k = a[2].parse().unwrap();
    let n = a[3].parse().unwrap();
    let mode = &a[4];
    assert!(k >= 4 && rows > 0);
    assert!(matches!(
        mode.as_str(),
        "take" | "seeded" | "conditional" | "exchange" | "drop" | "cycle"
    ));
    let mut key = vec![0x9e; k];
    let value = vec![0xaf; n];
    let db = ByteStore::new(32);
    let mut held = Vec::with_capacity(rows as usize);
    let mut tails = Vec::with_capacity(rows as usize);
    let before = pss();
    if mode == "seeded" {
        for i in 0..rows {
            key[..4].copy_from_slice(&i.to_le_bytes());
            db.set(&key, &value);
        }
    }
    let c = cpu();
    let start = Instant::now();
    for i in 0..rows {
        key[..4].copy_from_slice(&i.to_le_bytes());
        let t = Instant::now();
        if mode != "seeded" {
            db.set(&key, &value);
        }
        let v = match mode.as_str() {
            "conditional" => db
                .try_take(&key, |v| if v == value { Ok(()) } else { Err(()) })
                .unwrap(),
            "exchange" => db.insert(&key, &[0x4b]),
            _ => db.take(&key),
        }
        .unwrap();
        assert_eq!(v, value);
        if mode == "exchange" {
            assert_eq!(db.read(&key, |x| x.map(|x| x[0])), Some(0x4b));
            assert!(db.delete(&key).unwrap());
        }
        if mode == "drop" {
            drop(black_box(v));
        } else if mode == "cycle" {
            assert!(db.insert_bytes(&key, v).is_none());
            assert!(db.read(&key, |v| v == Some(value.as_slice())));
            assert!(db.delete(&key).unwrap());
        } else {
            held.push(v);
        }
        tails.push(t.elapsed().as_nanos());
    }
    let wall = start.elapsed().as_nanos();
    let first_cpu = cpu() - c;
    let live = pss();
    tails.sort_unstable();
    let cap: usize = held.iter().map(Vec::capacity).sum();
    assert_eq!(db.resident_len(), 0);
    for v in &held {
        assert_eq!(v.as_slice(), value.as_slice());
    }
    let release_start = Instant::now();
    let rc = cpu();
    drop(held);
    let release = release_start.elapsed().as_nanos();
    let release_cpu = cpu() - rc;
    println!(
        "{rows},{k},{n},{mode},{wall},{first_cpu},{},{cap},{},{release},{release_cpu}",
        tails[(rows as usize * 99).div_ceil(100) - 1],
        live as i64 - before as i64
    );
}
