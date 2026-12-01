use nazo_state::{Change, DurableStore, Store};
use std::{
    env, fs,
    hint::black_box,
    path::Path,
    time::{Duration, Instant},
};

fn cpu() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn memory() -> (u64, u64) {
    let s = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |key: &str| {
        s.lines()
            .find(|l| l.starts_with(key))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    (field("Rss:"), field("Pss:"))
}
fn measure(name: &str, n: usize, timed: bool, mut f: impl FnMut(usize)) {
    let mut durations = Vec::with_capacity(if timed { n } else { 0 });
    let first = cpu();
    let start = Instant::now();
    for i in 0..n {
        if timed {
            let mark = Instant::now();
            f(i);
            durations.push(mark.elapsed().as_nanos() as u64);
        } else {
            f(i);
        }
    }
    let wall = start.elapsed().as_nanos();
    let used = cpu() - first;
    let (rss, pss) = memory();
    durations.sort_unstable();
    let p = |k: usize| {
        if timed {
            durations[(n * k).div_ceil(1000) - 1]
        } else {
            0
        }
    };
    println!(
        "{name},{n},{timed},{wall},{used},{rss},{pss},{},{},{}",
        p(950),
        p(990),
        p(999)
    );
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let mode = &args[1];
    let root = Path::new(&args[2]);
    let size: usize = args[3].parse().unwrap();
    let timed = args[4] == "tail";
    const KEYS: usize = 64;
    if mode == "memory" {
        let db = Store::<usize, u64>::with_shards(KEYS, 16);
        for k in 0..KEYS {
            db.insert(k, k as u64);
        }
        measure("memory-get", 1_000_000, timed, |i| {
            db.read(&(i % KEYS), |v| {
                black_box(v.unwrap());
            });
        });
        measure("memory-update", 1_000_000, timed, |i| {
            db.update(i % KEYS, |v| (Change::set(v.unwrap().value + 1), ()));
        });
        measure("memory-tx2", 200_000, timed, |i| {
            db.transaction([i % 32, 32 + i % 32], |[a, b]| {
                (
                    [
                        Change::set(a.unwrap().value + 1),
                        Change::set(b.unwrap().value + 1),
                    ],
                    (),
                )
            })
            .unwrap();
        });
        assert_eq!(
            (0..KEYS).map(|k| db.read(&k, |v| *v.unwrap())).sum::<u64>(),
            2016 + 1_000_000 + 400_000
        );
        return;
    }
    let db = DurableStore::<usize, Vec<u8>>::open_with_shards(root, 16).unwrap();
    for k in 0..KEYS {
        db.insert(k, vec![k as u8; size]).unwrap();
    }
    let until = Instant::now() + Duration::from_secs(86400);
    measure("sync-renew", 512, timed, |i| {
        assert!(db.set_expiration(&(i % KEYS), Some(until)).unwrap());
    });
    measure("sync-update", 128, timed, |i| {
        db.update(i % KEYS, |_| {
            (Change::set(vec![(i % KEYS) as u8; size]), ())
        })
        .unwrap();
    });
    drop(db);
    let wal = fs::metadata(root.join("state.wal")).unwrap().len();
    let cpu0 = cpu();
    let start = Instant::now();
    let db = DurableStore::<usize, Vec<u8>>::open_with_shards(root, 16).unwrap();
    let elapsed = start.elapsed().as_nanos();
    let used = cpu() - cpu0;
    let (rss, pss) = memory();
    for k in 0..KEYS {
        assert!(
            db.read(&k, |v| v.unwrap().len() == size
                && v.unwrap().iter().all(|x| *x == k as u8))
                .unwrap()
        );
    }
    let start = Instant::now();
    db.checkpoint().unwrap();
    let checkpoint = start.elapsed().as_nanos();
    drop(db);
    let start = Instant::now();
    let db = DurableStore::<usize, Vec<u8>>::open_with_shards(root, 16).unwrap();
    assert_eq!(db.resident_len().unwrap(), KEYS);
    let checkpoint_open = start.elapsed().as_nanos();
    drop(db);
    println!("lifecycle,{wal},{elapsed},{used},{rss},{pss},{checkpoint},{checkpoint_open}");
}
