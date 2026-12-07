//! Create WAL fixtures with the old public writer. Measure open in a fresh
//! process, then verify each recovered key and every byte outside the timer.
use std::{env, fs, path::Path, time::Instant};

#[cfg(baseline)]
type Db<const SYNC: bool> = nazo_state::PersistentStore<Vec<u8>, Vec<u8>, SYNC>;
#[cfg(not(baseline))]
type Db<const SYNC: bool> = nazo_state::PersistentStore<SYNC>;

fn bytes(id: usize, width: usize) -> Vec<u8> {
    let mut value = vec![(id % 251) as u8; width];
    value[..8].copy_from_slice(&(id as u64).to_le_bytes());
    value
}

fn cpu_ns() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn kib(path: &str, key: &str) -> u64 {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn measure<const SYNC: bool>(path: &Path, n: usize, keys: usize, width: usize) {
    // The earlier explicit byte reader needs the fixed clock entry point.
    // Use the same entry point for all arms; fixtures contain permanent rows.
    let clock = nazo_state::FixedClock::new();
    let cpu = cpu_ns();
    let start = Instant::now();
    let store = Db::<SYNC>::open_bytes_with_shards_and_clock(path, 64, clock).unwrap();
    let wall = start.elapsed().as_nanos();
    let cpu = cpu_ns() - cpu;
    let rss = kib("/proc/self/status", "VmHWM:");
    let pss = kib("/proc/self/smaps_rollup", "Pss:");
    assert_eq!(store.resident_len().unwrap(), keys);
    for k in 0..keys {
        let id = k + (n - 1 - k) / keys * keys;
        store
            .read(&(k as u64).to_le_bytes()[..], |v| {
                assert_eq!(&v.unwrap()[..], bytes(id, width).as_slice())
            })
            .unwrap();
    }
    println!("{wall},{cpu},{rss},{pss}");
}

fn main() {
    let args = env::args().collect::<Vec<_>>();
    let path = Path::new(&args[2]);
    let n = args[3].parse::<usize>().unwrap();
    let keys = args[4].parse::<usize>().unwrap();
    let width = args[5].parse::<usize>().unwrap();
    let batch = args[6].parse::<usize>().unwrap();
    match args[1].as_str() {
        "seed" => {
            let store = Db::<false>::open_with_shards(path, 64).unwrap();
            for base in (0..n).step_by(batch) {
                let mut entries = (base..n.min(base + batch)).map(|i| {
                    (((i % keys) as u64).to_le_bytes().to_vec(), bytes(i, width))
                });
                if batch == 1 {
                    let (k, v) = entries.next().unwrap();
                    store.insert_bytes(k, v).unwrap();
                } else {
                    store.replace_many_owned(entries.collect()).unwrap();
                }
            }
            store.sync().unwrap();
        }
        "write" => measure::<false>(path, n, keys, width),
        "sync" => measure::<true>(path, n, keys, width),
        other => panic!("unknown action {other}"),
    }
}
