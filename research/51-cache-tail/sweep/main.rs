use nazo_state::Store;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::time::{Duration, Instant};

const SHARDS: usize = 256;
const MODES: [&str; 4] = ["future", "cancel", "renew", "expire"];

fn thread_ns() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) }, 0);
    (t.tv_sec as u64) * 1_000_000_000 + (t.tv_nsec as u64)
}

fn value(key: usize) -> [u8; 64] {
    let mut bytes = [0x56; 64];
    bytes[..8].copy_from_slice(&(key as u64).to_le_bytes());
    bytes
}

fn main() {
    println!("rep,keys,chosen,mode,shards_due,predicted_examined,examined,removed,wall_ns,thread_cpu_ns,next_examined,next_wall_ns,live_verified");
    for rep in 0..6 {
        let hash = RandomState::new();
        for keys in [8_192, 131_072] {
            for chosen in [1, keys / 100] {
                let shard = |i: usize| (hash.hash_one(i) >> 32) as usize & (SHARDS - 1);
                let mut touched = [false; SHARDS];
                for i in 0..chosen { touched[shard(i)] = true; }
                let due_shards = touched.iter().filter(|x| **x).count();
                let occupied = (0..keys).filter(|&i| touched[shard(i)]).count();
                for slot in 0..MODES.len() {
                    let mode = MODES[(slot + rep) % MODES.len()];
                    let store = Store::with_hasher_and_shards(keys, SHARDS, hash.clone());
                    for i in 0..keys { store.insert(i, value(i).to_vec()); }
                    let now = Instant::now();
                    let near = now + Duration::from_millis(25);
                    let far = now + Duration::from_secs(600);
                    for i in 0..chosen {
                        let deadline = if mode == "future" { far } else { near };
                        assert!(store.set_expiration(&i, Some(deadline)));
                    }
                    if matches!(mode, "cancel" | "renew") {
                        for i in 0..chosen {
                            assert!(store.set_expiration(&i, (mode == "renew").then_some(far)));
                        }
                    }
                    assert!(Instant::now() < near, "deadline expired during setup");
                    std::thread::sleep(near.saturating_duration_since(Instant::now()));
                    let cpu = thread_ns();
                    let start = Instant::now();
                    let stats = store.sweep(SHARDS);
                    let wall = start.elapsed().as_nanos();
                    let cpu = thread_ns() - cpu;
                    let start = Instant::now();
                    let next = store.sweep(SHARDS);
                    let next_wall = start.elapsed().as_nanos();
                    assert_eq!(stats.examined, if mode == "future" { 0 } else { occupied });
                    assert_eq!(stats.removed, if mode == "expire" { chosen } else { 0 });
                    assert_eq!((next.examined, next.removed), (0, 0));
                    for i in 0..keys {
                        store.read(&i, |entry| {
                            let bytes = value(i);
                            let expected = (!(mode == "expire" && i < chosen)).then_some(bytes.as_slice());
                            assert_eq!(entry.map(Vec::as_slice), expected);
                        });
                    }
                    println!("{rep},{keys},{chosen},{mode},{},{},{},{},{wall},{cpu},{},{next_wall},{}",
                        if mode == "future" { 0 } else { due_shards },
                        if mode == "future" { 0 } else { occupied }, stats.examined, stats.removed,
                        next.examined, keys - stats.removed);
                }
            }
        }
    }
}
