//! One transfer and one durable ACK per call. Compiles against both frozen APIs.
use std::{env, fs, path::Path, sync::Barrier, thread, time::Instant};

#[cfg(baseline)]
type Db<const SYNC: bool> = nazo_state::PersistentStore<Vec<u8>, Vec<u8>, SYNC>;
#[cfg(not(baseline))]
type Db<const SYNC: bool> = nazo_state::PersistentStore<SYNC>;

fn cpu_ns() -> u64 {
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn kib(path: &str, field: &str) -> usize {
    fs::read_to_string(path)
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
fn value(seq: u64) -> Vec<u8> {
    let mut v = vec![seq as u8; 16384];
    v[..8].copy_from_slice(&seq.to_le_bytes());
    v
}
fn id(v: &[u8]) -> u64 {
    u64::from_le_bytes(v[..8].try_into().unwrap())
}

fn run<const SYNC: bool>(op: &str, dir: &Path, explicit: bool, shared: bool, changing: bool) {
    let started = Instant::now();
    let cpu = cpu_ns();
    let db = if op == "open" && explicit {
        Db::<SYNC>::open_bytes_with_shards_and_clock(dir, 256, nazo_state::FixedClock::new())
            .unwrap()
    } else {
        Db::<SYNC>::open_with_shards(dir, 256).unwrap()
    };
    if op == "open" {
        let elapsed = started.elapsed().as_nanos();
        let cpu = cpu_ns() - cpu;
        for i in 0u64..4096 {
            db.read(&i.to_le_bytes()[..], |v| {
                assert_eq!(v.unwrap(), value(i).as_slice())
            })
            .unwrap();
        }
        println!(
            "open,4096,{elapsed},{cpu},0,0,0,{},{}",
            kib("/proc/self/smaps_rollup", "Pss:"),
            kib("/proc/self/status", "VmHWM:")
        );
        return;
    }
    if op == "seed" {
        for i in 0u64..4096 {
            db.insert_bytes(i.to_le_bytes().to_vec(), value(i)).unwrap();
        }
        db.durability_barrier().unwrap();
        return;
    }
    let keys = if shared { 1 } else { 4 };
    for k in 0..keys {
        db.insert_bytes(vec![k], value(0)).unwrap();
    }
    let barrier = Barrier::new(4);
    let samples = thread::scope(|sc| {
        let mut threads = Vec::new();
        for worker in 0..4 {
            let (db, barrier) = (&db, &barrier);
            threads.push(sc.spawn(move || {
                let mut calls = Vec::with_capacity(256);
                let k = if shared { 0 } else { worker };
                barrier.wait();
                let start = Instant::now();
                let cpu = cpu_ns();
                for i in 0..256 {
                    let seq = if changing {
                        1 + worker as u64 * 256 + i
                    } else {
                        0
                    };
                    let began = Instant::now();
                    let old = if explicit {
                        db.insert_bytes(vec![k], value(seq))
                    } else {
                        db.insert(vec![k], value(seq))
                    }
                    .unwrap()
                    .unwrap();
                    let ns = began.elapsed().as_nanos();
                    let prev = id(&old);
                    assert_eq!(old.len(), 16384);
                    assert_eq!(old[16383], prev as u8);
                    calls.push((k, seq, prev, ns));
                }
                (start, Instant::now(), cpu_ns() - cpu, calls)
            }));
        }
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    let start = samples.iter().map(|s| s.0).min().unwrap();
    let stop = samples.iter().map(|s| s.1).max().unwrap();
    let cpu: u64 = samples.iter().map(|s| s.2).sum();
    let mut latency = Vec::with_capacity(1024);
    let mut successful = vec![std::collections::HashSet::new(); keys as usize];
    let mut returned = successful.clone();
    for (_, _, _, calls) in samples {
        for (k, seq, prev, ns) in calls {
            latency.push(ns);
            if changing {
                assert!(successful[k as usize].insert(seq));
                assert!(returned[k as usize].insert(prev));
            } else {
                assert_eq!(prev, 0);
            }
        }
    }
    latency.sort_unstable();
    let pss = kib("/proc/self/smaps_rollup", "Pss:");
    let hwm = kib("/proc/self/status", "VmHWM:");
    drop(db);
    let reopened = Db::<SYNC>::open_with_shards(dir, 256).unwrap();
    for k in 0..keys {
        let expected = if changing {
            let s = &successful[k as usize];
            let old = &returned[k as usize];
            assert!(old.contains(&0));
            let terminal: Vec<_> = s.difference(old).collect();
            assert_eq!(terminal.len(), 1);
            *terminal[0]
        } else {
            0
        };
        reopened
            .read(&[k][..], |v| {
                assert_eq!(v.unwrap(), value(expected).as_slice())
            })
            .unwrap();
    }
    println!(
        "puts,1024,{},{cpu},{},{},{},{pss},{hwm}",
        stop.duration_since(start).as_nanos(),
        latency[511],
        latency[1013],
        latency[1022]
    );
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let p = Path::new(&args[2]);
    if args[3] == "sync" {
        run::<true>(
            &args[1],
            p,
            args[4] == "explicit",
            args[5] == "shared",
            args[6] == "changing",
        )
    } else {
        run::<false>(
            &args[1],
            p,
            args[4] == "explicit",
            args[5] == "shared",
            args[6] == "changing",
        )
    }
}
