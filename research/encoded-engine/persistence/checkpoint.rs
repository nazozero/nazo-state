//! Measure the full checkpoint under the original synchronous replacement contract.
use std::{env, fs, path::Path, time::Instant};
#[cfg(baseline)]
type Db = nazo_state::WriteStore<Vec<u8>, Vec<u8>>;
#[cfg(not(baseline))]
type Db = nazo_state::WriteStore;
fn kib(file: &str, field: &str) -> usize {
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(field))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn cpu() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn main() {
    let arg: Vec<_> = env::args().collect();
    let dir = Path::new(&arg[2]);
    let n: usize = arg[3].parse().unwrap();
    let width: usize = arg[4].parse().unwrap();
    let db = Db::open_with_shards(dir, 256).unwrap();
    if arg[1] == "seed" {
        for begin in (0..n).step_by(64) {
            let entries = (begin..(begin + 64).min(n))
                .map(|k| {
                    (
                        (k as u64).to_le_bytes().to_vec(),
                        vec![(k % 251) as u8; width],
                    )
                })
                .collect();
            db.replace_many_owned(entries).unwrap();
        }
        db.sync().unwrap();
        return;
    }
    // Linux clears the process high-water mark to the current RSS without changing pages.
    fs::write("/proc/self/clear_refs", "5").unwrap();
    let before = kib("/proc/self/status", "VmRSS:");
    let pss = kib("/proc/self/smaps_rollup", "Pss:");
    let start = Instant::now();
    let c = cpu();
    db.checkpoint().unwrap();
    let elapsed = start.elapsed().as_nanos();
    let c = cpu() - c;
    let high = kib("/proc/self/status", "VmHWM:");
    let after = kib("/proc/self/smaps_rollup", "Pss:");
    drop(db);
    let db = Db::open_with_shards(dir, 256).unwrap();
    for k in 0..n {
        db.read(&(k as u64).to_le_bytes()[..], |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), width);
            assert!(v.iter().all(|&b| b == (k % 251) as u8));
        })
        .unwrap();
    }
    println!(
        "{elapsed},{c},{before},{pss},{high},{after},{}",
        std::fs::metadata(dir.join("state.wal")).unwrap().len()
    );
}
