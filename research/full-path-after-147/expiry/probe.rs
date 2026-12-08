use nazo_state::ByteStore;
use std::time::{Duration, Instant};

fn cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn pss_kib() -> u64 {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    text.lines()
        .find_map(|line| line.strip_prefix("Pss:"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mode = args[1].as_str();
    let rows: usize = args[2].parse().unwrap();
    let rounds: usize = args[3].parse().unwrap();
    let shards: usize = args[4].parse().unwrap();
    let db = ByteStore::new(shards);
    let far = Instant::now() + Duration::from_secs(3600);
    let future = match mode {
        "directory" => 256,
        "dense" | "read-ttl" | "renew-future" => rows,
        _ => 0,
    };
    for i in 0..rows {
        let key = (i as u64).to_le_bytes();
        db.put(&key, b"abcdefgh", (i < future).then_some(far)).unwrap();
    }
    let mut samples = Vec::with_capacity(rounds);
    let mut checked = 0;
    let mut removed = 0;
    let mut x = 128903u64;
    let cpu = cpu_ns();
    let start = Instant::now();
    for i in 0..rounds {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        let pick = ((x >> 32) as usize % (rows - 512)) + 512;
        let key = (pick as u64).to_le_bytes();
        let t = Instant::now();
        match mode {
            "read-ttl" | "read" => {
                assert!(db.read(&key, |value| value == Some(b"abcdefgh".as_slice())));
            }
            "renew-future" => {
                assert!(db.expire(&key, Some(far + Duration::from_nanos(i as u64))).unwrap());
            }
            _ => {
                let n = if mode == "burst" { 8 } else { 1 };
                for j in 0..n {
                    let row = (((pick - 512 + j * 31) % (rows - 512) + 512) as u64).to_le_bytes();
                    if mode == "renew" {
                        db.set(&row, b"abcdefgh");
                        assert!(db.expire(&row, Some(t)).unwrap());
                    } else {
                        db.put(&row, b"abcdefgh", Some(t)).unwrap();
                    }
                }
                if mode == "stale" {
                    db.put(b"future", b"live", Some(far)).unwrap();
                }
                let z = db.sweep_budget(shards);
                assert_eq!(z.removed, n, "{mode} {i}");
                checked += z.examined;
                removed += z.removed;
            }
        }
        samples.push(t.elapsed().as_nanos());
    }
    let wall = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu;
    samples.sort_unstable();
    for i in 0..future.min(256) {
        assert_eq!(db.expiration(&(i as u64).to_le_bytes()), Some(Some(far)));
    }
    if mode == "stale" {
        assert_eq!(db.expiration(b"future"), Some(Some(far)));
    }
    println!("{mode},{rows},{rounds},{shards},{wall},{cpu},{},{checked},{removed},{}",
        samples[(rounds * 99).div_ceil(100)-1], pss_kib());
}
