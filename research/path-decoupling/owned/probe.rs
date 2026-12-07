use nazo_state::ByteStore;
use std::{env, fs, hint::black_box, time::Instant};

fn cpu_ns() -> u64 {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, out: *mut Timespec) -> i32;
    }
    let mut time = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut time) }, 0);
    time.sec as u64 * 1_000_000_000 + time.nsec as u64
}

fn pss_kib() -> u64 {
    let data = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    data.lines()
        .find(|line| line.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn fresh(size: usize, extra: usize, fill: u8) -> Vec<u8> {
    let mut v = Vec::with_capacity(size + extra);
    v.resize(size, fill);
    v
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let mode = &args[0];
    let key_len: usize = args[1].parse().unwrap();
    let size: usize = args[2].parse().unwrap();
    let iters: usize = args[3].parse().unwrap();
    let keys: Vec<_> = (0..16u8)
        .map(|i| {
            let mut k = vec![b'K'; key_len];
            k[0] = i;
            k
        })
        .collect();
    let db = ByteStore::new(16);
    let extra = match mode.as_str() {
        "tail" => key_len,
        "excess" => size.max(4096),
        _ => 0,
    };
    let sample = fresh(size, extra, 1);
    let addr = sample.as_ptr() as usize;
    assert!(db.insert_bytes(&keys[0], sample).is_none());
    let address_kept = db.read(&keys[0], |v| v.unwrap().as_ptr() as usize == addr);
    for (i, key) in keys.iter().enumerate() {
        db.set(key, &vec![i as u8; size]);
    }
    let mut expected: Vec<_> = (0..16u8).collect();
    let mut latencies = Vec::with_capacity(iters / 31 + 1);
    let mut run = |i: usize| {
        let slot = i & 15;
        let key = black_box(keys[slot].as_slice());
        match mode.as_str() {
            "cycle" | "borrow" => {
                let mut value = db.take(key).unwrap();
                assert_eq!(value[0], expected[slot]);
                value[0] = value[0].wrapping_add(1);
                expected[slot] = value[0];
                let removed = if mode == "cycle" {
                    db.insert_bytes(key, value)
                } else {
                    db.insert(key, &value)
                };
                assert!(removed.is_none());
            }
            "fresh" | "excess" | "tail" => {
                let next = expected[slot].wrapping_add(1);
                let value = fresh(size, extra, next);
                let old = db.insert_bytes(key, value).unwrap();
                assert_eq!(old[0], expected[slot]);
                expected[slot] = next;
            }
            _ => panic!("unknown mode"),
        }
    };
    for i in 0..(iters / 10).max(64) {
        run(i);
    }
    let before = cpu_ns();
    let start = Instant::now();
    for i in 0..iters {
        if i % 31 == 0 {
            let stamp = Instant::now();
            run(i);
            latencies.push(stamp.elapsed().as_nanos() as u64);
        } else {
            run(i);
        }
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    let cpu = cpu_ns() - before;
    let pss = pss_kib();
    for (i, key) in keys.iter().enumerate() {
        let got = db.take(key).unwrap();
        assert_eq!(got.len(), size);
        assert_eq!(got[0], expected[i]);
        let rest = if mode == "cycle" || mode == "borrow" {
            i as u8
        } else {
            expected[i]
        };
        assert!(got[1..].iter().all(|&v| v == rest));
    }
    latencies.sort_unstable();
    let q = |q: usize| latencies[((latencies.len() * q).div_ceil(1000)).max(1) - 1];
    println!(
        "{mode},{key_len},{size},{iters},{elapsed},{cpu},{},{},{},{},{pss},{address_kept}",
        latencies.len(),
        q(500),
        q(990),
        q(999)
    );
}
