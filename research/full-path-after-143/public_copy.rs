use nazo_state::ByteStore;
use std::{env, fs, hint::black_box, time::Instant};

fn usage() -> (u64, i64) {
    let mut t = std::mem::MaybeUninit::uninit();
    let mut r = std::mem::MaybeUninit::uninit();
    unsafe {
        assert_eq!(libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, t.as_mut_ptr()), 0);
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, r.as_mut_ptr()), 0);
        let t = t.assume_init();
        (t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64, r.assume_init().ru_minflt)
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let size: usize = args[1].parse().unwrap();
    let width: usize = args[2].parse().unwrap();
    let count: usize = args[3].parse().unwrap();
    let owned = &args[4] == "owned";
    let store = ByteStore::new(64);
    let values: Vec<Vec<_>> = (0..width)
        .map(|k| (0..size).map(|i| (k ^ i ^ (i >> 8)) as u8).collect()).collect();
    for (k, v) in values.iter().enumerate() {
        store.set(&k.to_le_bytes(), v);
    }

    let mut wall = Vec::with_capacity(count);
    let repeats = (65536 / (size * width).max(1)).clamp(1, 256);
    let mut start_usage = None;
    for round in 0..count + 8 {
        if round == 8 {
            start_usage = Some(usage());
        }
        let start = Instant::now();
        for _ in 0..repeats {
            let copies: Vec<_> = (0..width).map(|k| {
                if owned {
                    store.get_owned(&k.to_le_bytes()).unwrap()
                } else {
                    store.read(&k.to_le_bytes(), |v| v.unwrap().to_vec())
                }
            }).collect();
            assert_eq!(black_box(&copies), &values);
            drop(copies);
        }
        let ns = start.elapsed().as_nanos() as u64;
        if round >= 8 {
            wall.push(ns);
        }
    }
    let (t0, f0) = start_usage.unwrap();
    let (t1, f1) = usage();
    let cpu = t1 - t0;
    let faults = f1 - f0;
    let ops = (width * count * repeats) as f64;
    let rate = ops * 1e9 / wall.iter().sum::<u64>() as f64;
    wall.sort_unstable();
    let pss = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let pss = pss.lines().find(|line| line.starts_with("Pss:")).unwrap()
        .split_whitespace().nth(1).unwrap();
    println!("{rate},{},{},{},{}", cpu as f64 / ops,
        wall[(count * 99).div_ceil(100) - 1] as f64 / 1000.0, faults as f64 / ops, pss);
}
