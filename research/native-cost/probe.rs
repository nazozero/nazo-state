use hashbrown::HashTable;
use nazo_state::Store;
use parking_lot::RwLock;
use std::{
    cell::Cell,
    collections::BTreeMap,
    hash::{BuildHasher, Hash, Hasher, RandomState},
    hint::black_box,
    sync::{Barrier, atomic::AtomicU64},
    thread,
    time::Instant,
};

type Key = [u8; 16];
fn key(i: usize) -> Key {
    let mut k = *b"typed20!00000000";
    k[8..].copy_from_slice(&(i as u64).to_be_bytes());
    k
}
thread_local! {static COUNTS:Cell<(usize,usize,usize)>=const {Cell::new((0,0,0))};}
struct CountKey(Key);
impl Hash for CountKey {
    fn hash<H: Hasher>(&self, h: &mut H) {
        COUNTS.with(|c| {
            let (a, b, d) = c.get();
            c.set((a + 1, b, d))
        });
        self.0.hash(h)
    }
}
impl PartialEq for CountKey {
    fn eq(&self, r: &Self) -> bool {
        let same = self.0 == r.0;
        COUNTS.with(|c| {
            let (a, b, d) = c.get();
            c.set((a, b + usize::from(same), d + usize::from(!same)))
        });
        same
    }
}
impl Eq for CountKey {}
fn counts() {
    let s = Store::with_shards(8192, 256);
    for i in 0..8192 {
        s.insert(CountKey(key(i)), vec![i as u8; 64]);
    }
    for offset in [0, 8192] {
        COUNTS.with(|c| c.set((0, 0, 0)));
        for i in 0..8192 {
            assert_eq!(
                s.read(&CountKey(key(i + offset)), |v| v.map(|x| x[0])),
                (offset == 0).then_some(i as u8)
            );
        }
        let (h, y, n) = COUNTS.with(Cell::get);
        println!("count,{offset},{h},{y},{n}");
    }
}
struct Row {
    hash: u64,
    key: Key,
    value: Vec<u8>,
    deadline: Option<Instant>,
}
#[repr(align(128))]
struct Shard(RwLock<HashTable<Row>>, #[allow(dead_code)] AtomicU64);
fn read<const FILTER: bool>(
    shards: &[Shard],
    state: &RandomState,
    keys: &[Key],
    round: usize,
) -> u128 {
    let start = Barrier::new(5);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|t| {
                let start = &start;
                scope.spawn(move || {
                    let mut rng = 1 + round as u64 * 13 + t as u64;
                    let mut sum = 0u64;
                    let mut expected = 0u64;
                    start.wait();
                    for _ in 0..524288 {
                        rng ^= rng << 13;
                        rng ^= rng >> 7;
                        rng ^= rng << 17;
                        let id = t * 2048 + (rng as usize & 2047);
                        let k = &keys[id];
                        let hash = state.hash_one(k);
                        let table = shards[(hash >> 32) as usize & 255].0.read();
                        let row = table
                            .find(hash, |e| (!FILTER || e.hash == hash) && e.key == *k)
                            .filter(|e| e.deadline.is_none_or(|d| Instant::now() < d))
                            .unwrap();
                        sum += u64::from(black_box(row.value[0]));
                        expected += u64::from(id as u8);
                    }
                    assert_eq!(sum, expected);
                })
            })
            .collect();
        let at = Instant::now();
        start.wait();
        for w in workers {
            w.join().unwrap();
        }
        at.elapsed().as_nanos()
    })
}
fn model(round: usize) {
    let state = RandomState::new();
    let keys: Vec<_> = (0..8192).map(key).collect();
    let shards: Vec<_> = (0..256)
        .map(|_| {
            Shard(
                RwLock::new(HashTable::with_capacity(32)),
                AtomicU64::new(u64::MAX),
            )
        })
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
            |e| e.hash,
        );
    }
    println!(
        "layout,{},{},{}",
        size_of::<Row>(),
        size_of::<Shard>(),
        size_of::<Option<Instant>>()
    );
    for filtered in if round % 2 == 0 {
        [false, true]
    } else {
        [true, false]
    } {
        let ns = if filtered {
            read::<true>(&shards, &state, &keys, round)
        } else {
            read::<false>(&shards, &state, &keys, round)
        };
        println!("model,{round},{filtered},2097152,{ns}");
    }
}
#[derive(Clone)]
struct Record {
    revision: u64,
    user: String,
    consent: bool,
    labels: Vec<String>,
    counts: BTreeMap<String, i64>,
}
fn record(i: u8) -> Record {
    Record {
        revision: 100 + i as u64,
        user: format!("访客-{i}"),
        consent: i == 0,
        labels: vec!["汉字".into(), "profile".into()],
        counts: BTreeMap::from([("views".into(), i as i64), ("edits".into(), 18)]),
    }
}
impl Record {
    fn marker(&self) -> u64 {
        let b = self.user.as_bytes();
        self.revision
            ^ b.len() as u64
            ^ ((b[0] as u64) << 20)
            ^ ((b[b.len() - 1] as u64) << 28)
            ^ self.counts["views"] as u64
            ^ self.labels.len() as u64
    }
}
fn take(round: usize) {
    const N: usize = 131072;
    let s = Store::with_shards(N, 256);
    let records = [record(0), record(1)];
    for i in 0..N {
        s.insert(key(i), records[i % 2].clone());
    }
    assert!(records[0].consent);
    let gate = Barrier::new(4);
    thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|t| {
                let (s, gate, refs) = (&s, &gate, &records);
                scope.spawn(move || {
                    let mut split = [0u128; 4];
                    let mut cnt = 0;
                    gate.wait();
                    for j in 0..N / 4 {
                        let id = t * N / 4 + j;
                        let k = key(id);
                        let expected = &refs[id % 2];
                        if (j + round * 17 + t * 11) % 64 == 0 {
                            let a = Instant::now();
                            let v = s.remove(&k).unwrap();
                            let b = Instant::now();
                            let observed = black_box(v.marker());
                            let c = Instant::now();
                            drop(v);
                            let d = Instant::now();
                            assert_eq!(observed, expected.marker());
                            let e = Instant::now();
                            for (i, v) in [b - a, c - b, d - c, e - d].iter().enumerate() {
                                split[i] += v.as_nanos();
                            }
                            cnt += 1;
                        } else {
                            assert_eq!(
                                s.remove(&k).map(|v| black_box(v.marker())),
                                Some(expected.marker())
                            );
                        }
                    }
                    (cnt, split)
                })
            })
            .collect();
        let mut totals = [0; 4];
        let mut n = 0;
        for w in workers {
            let (c, a) = w.join().unwrap();
            n += c;
            for i in 0..4 {
                totals[i] += a[i];
            }
        }
        println!(
            "take,{round},{n},{},{},{},{}",
            totals[0], totals[1], totals[2], totals[3]
        );
    });
    assert_eq!(s.resident_len(), 0);
}
fn main() {
    let r = std::env::args().nth(1).unwrap().parse().unwrap();
    counts();
    model(r);
    take(r);
}
