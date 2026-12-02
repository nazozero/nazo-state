use hashbrown::HashTable;
use parking_lot::RwLock;
use std::{
    hash::{BuildHasher, RandomState},
    hint::black_box,
    sync::Barrier,
    thread,
    time::Instant,
};
type Key = [u8; 16];
struct Row {
    hash: u64,
    key: Key,
    value: Vec<u8>,
    deadline: Option<Instant>,
}
#[repr(align(128))]
struct Shard(RwLock<HashTable<Row>>, #[allow(dead_code)] u64);
unsafe extern "C" {
    fn sched_setaffinity(pid: i32, bytes: usize, mask: *const u64) -> i32;
}
fn pin(cpu: usize) {
    let mut mask = [0u64; 16];
    mask[cpu / 64] = 1 << (cpu % 64);
    assert_eq!(
        unsafe { sched_setaffinity(0, size_of_val(&mask), mask.as_ptr()) },
        0
    );
}
fn arm<const LOCK: bool>(
    shards: &[Shard],
    tables: &[&HashTable<Row>],
    state: &RandomState,
    keys: &[Key],
    r: usize,
    ops: usize,
) -> u128 {
    let barrier = Barrier::new(5);
    let gate = &barrier;
    thread::scope(|scope| {
        // Both arms borrow the same immutable row from the same table, protected for the entire block.
        // LOCK adds an ordinary shared guard on that shard for this single callback.
        let workers: Vec<_> = (0..4)
            .map(|t| {
                scope.spawn(move || {
                    pin([48, 49, 50, 379][t]);
                    let mut rng = (r + 1 + t * 17387) as u64;
                    let mut sum = 0u64;
                    let mut expected = 0u64;
                    gate.wait();
                    for _ in 0..ops {
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        let id = t * 2048 + (rng as usize & 2047);
                        let k = &keys[id];
                        let hash = state.hash_one(k);
                        let i = (hash >> 32) as usize & 255;
                        let guard = LOCK.then(|| shards[i].0.read());
                        let row = tables[i]
                            .find(hash, |e| e.key == *k)
                            .filter(|e| e.deadline.is_none_or(|d| Instant::now() < d))
                            .unwrap();
                        sum += black_box(row.value[0]) as u64;
                        drop(guard);
                        expected += id as u8 as u64;
                    }
                    assert_eq!(sum, expected);
                })
            })
            .collect();
        let at = Instant::now();
        gate.wait();
        for w in workers {
            w.join().unwrap();
        }
        at.elapsed().as_nanos()
    })
}
fn main() {
    let round: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let state = RandomState::new();
    let keys: Vec<_> = (0u64..8192)
        .map(|i| {
            let mut k = *b"typed20!00000000";
            k[8..].copy_from_slice(&i.to_be_bytes());
            k
        })
        .collect();
    let shards: Vec<_> = (0..256)
        .map(|_| Shard(RwLock::new(HashTable::with_capacity(32)), u64::MAX))
        .collect();
    for (i, k) in keys.iter().enumerate() {
        let hash = state.hash_one(k);
        shards[(hash >> 32) as usize & 255].0.write().insert_unique(
            hash,
            Row {
                hash,
                key: *k,
                value: vec![i as u8; 64],
                deadline: None,
            },
            |r| r.hash,
        );
    }
    let guards: Vec<_> = shards.iter().map(|s| s.0.read()).collect();
    let tables: Vec<_> = guards.iter().map(|g| &**g).collect();
    arm::<true>(&shards, &tables, &state, &keys, round, 32768);
    arm::<false>(&shards, &tables, &state, &keys, round, 32768);
    for lock in if round % 2 == 0 {
        [true, false]
    } else {
        [false, true]
    } {
        let ns = if lock {
            arm::<true>(&shards, &tables, &state, &keys, round, 1048576)
        } else {
            arm::<false>(&shards, &tables, &state, &keys, round, 1048576)
        };
        println!("{round},{lock},4194304,{ns}");
    }
}
