use nazo_state::{
    FixedClock, PersistentStore,
    sharded_bytes::{Config, Engine, Mode},
};
use std::{
    hint::black_box,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
const KEYS: usize = 257;
fn value(i: usize) -> Vec<u8> {
    let lengths = [0, 8, 32, 64, 128, 129, 512, 4096, 16384];
    let mut v = vec![(i % 251) as u8; lengths[i % lengths.len()]];
    if v.len() >= 8 {
        v[..8].copy_from_slice(&(i as u64).to_le_bytes());
    }
    v
}
fn key(i: usize) -> Vec<u8> {
    ((i.wrapping_mul(193) % KEYS) as u64).to_le_bytes().to_vec()
}
fn state(n: usize) -> Vec<Option<Vec<u8>>> {
    let mut oracle = vec![None; KEYS];
    for i in 0..n {
        let pos = i * 193 % KEYS;
        oracle[pos] = if i % 13 == 0 { None } else { Some(value(i)) };
    }
    oracle
}
fn elapsed(t: Instant) -> u128 {
    t.elapsed().as_nanos()
}
fn audit(expected: &[Option<Vec<u8>>], mut read: impl FnMut(&[u8]) -> Option<Vec<u8>>) {
    for (i, want) in expected.iter().enumerate() {
        assert_eq!(read(&(i as u64).to_le_bytes()), *want, "key {i}");
    }
}
fn event(phase: &str, ns: u128) {
    println!("{phase} {ns}");
}
fn ack_and_wait() {
    println!("ACK");
    io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}
fn durable<const SYNC: bool>(mode: &str, phase: &str, dir: &Path, n: usize) {
    let path = dir.join("db");
    let expected = state(n);
    let start = Instant::now();
    let db: PersistentStore<Vec<u8>, Vec<u8>, SYNC> =
        if matches!(mode, "parallel" | "parallel-write") && phase == "write" {
            // Establish the parallel format; ordinary readers must identify it.
            drop(
                nazo_state::DurableStore::<Vec<u8>, Vec<u8>>::open_parallel_with_shards(&path, 8)
                    .unwrap(),
            );
            PersistentStore::open_with_shards(&path, 8).unwrap()
        } else if phase == "stream" {
            PersistentStore::open_bytes_with_shards_and_clock(&path, 8, FixedClock::new()).unwrap()
        } else {
            PersistentStore::open_with_shards(&path, 8).unwrap()
        };
    event("open", elapsed(start));
    if phase == "write" {
        let t = Instant::now();
        for i in 0..n {
            let k = key(i);
            if i % 13 == 0 {
                drop(db.remove(k).unwrap());
            } else {
                drop(db.insert(k, value(i)).unwrap());
            }
            if i % 5 == 0 {
                db.read(key(i).as_slice(), |v| {
                    black_box(v.map(|b| b.len()));
                })
                .unwrap();
            }
            if i == n / 2 {
                let c = Instant::now();
                db.checkpoint().unwrap();
                event("checkpoint", elapsed(c));
            }
        }
        db.durability_barrier().unwrap();
        event("work_including_checkpoint_and_barrier", elapsed(t));
    }
    audit(&expected, |k| db.read(k, |v| v.cloned()).unwrap());
    if phase == "write" {
        ack_and_wait();
    }
}
fn sharded(mode: &str, phase: &str, dir: &Path, n: usize) {
    let expected = state(n);
    let kind = match mode {
        "async" => Mode::AsyncWalAndSnapshot,
        "snapshot" => Mode::SnapshotOnly,
        "disabled" => Mode::Disabled,
        _ => panic!("unknown sharded mode {mode}"),
    };
    let config = Config {
        shards: 4,
        mode: kind,
        queue_capacity: 32,
        queue_bytes: 131072,
        snapshot_wal_bytes: 131072,
        snapshot_chunk_slots: 17,
        snapshot_interval: Duration::from_secs(120),
        ..Default::default()
    };
    let t = Instant::now();
    let db = if phase == "restore" {
        Engine::restore_checkpoint(dir.join("archive"), dir.join("restored"), config).unwrap()
    } else {
        Engine::open(dir.join("db"), config).unwrap()
    };
    event("open", elapsed(t));
    if phase == "write" {
        let t = Instant::now();
        for i in 0..n {
            let k = key(i);
            if i % 13 == 0 {
                loop {
                    match db.try_delete(k.clone()) {
                        Ok(()) => break,
                        Err(nazo_state::sharded_bytes::WriteError::Full) => {
                            std::thread::yield_now()
                        }
                        Err(e) => panic!("{e:?}"),
                    }
                }
            } else if i % 7 == 0 {
                let sk: Arc<[u8]> = k.clone().into();
                let sv = Arc::new(value(i));
                loop {
                    match db.try_put_shared(&sk, &sv) {
                        Ok(()) => break,
                        Err(nazo_state::sharded_bytes::WriteError::Full) => {
                            std::thread::yield_now()
                        }
                        Err(e) => panic!("{e:?}"),
                    }
                }
            } else {
                db.put(k.clone(), value(i)).unwrap();
            }
            if i % 5 == 0 {
                db.read(&k, |v| {
                    black_box(v.map(|b| b.len()));
                });
            }
        }
        if kind != Mode::Disabled {
            for id in 0..4 {
                db.flush_shard(id).unwrap();
            }
        }
        if kind == Mode::AsyncWalAndSnapshot {
            let c = Instant::now();
            assert_eq!(db.save_checkpoint(dir.join("archive")).unwrap().len(), 4);
            event("checkpoint", elapsed(c));
        }
        event("work_including_checkpoint_and_barrier", elapsed(t));
    }
    if kind == Mode::Disabled && phase != "write" {
        audit(&vec![None; KEYS], |k| db.read(k, |v| v.map(<[u8]>::to_vec)));
    } else {
        audit(&expected, |k| db.read(k, |v| v.map(<[u8]>::to_vec)));
    }
    for i in 0..4 {
        let st = db.stats(i);
        assert!(st.error.is_none());
        assert!(st.peak_pending <= 32);
        assert!(st.peak_pending_bytes <= 131072);
    }
    if phase == "write" {
        ack_and_wait();
    }
    db.close().unwrap();
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let mode = a[1].as_str();
    let phase = a[2].as_str();
    let dir = PathBuf::from(&a[3]);
    let n = a[4].parse().unwrap();
    match mode {
        "write" | "parallel-write" => durable::<false>(mode, phase, &dir, n),
        "sync" | "parallel" => durable::<true>(mode, phase, &dir, n),
        "async" | "snapshot" | "disabled" => sharded(mode, phase, &dir, n),
        _ => panic!("unknown mode {mode}"),
    }
}
