//! Candidate screening. These are maps, NOT complete state engines.
use std::collections::{HashMap, hash_map::RandomState};
use std::hash::BuildHasher;
use std::hint::black_box;
use std::sync::{Barrier, Mutex, RwLock};
use std::time::{Duration, Instant};

const KEYS: u64 = 65_536;
const DEFAULT_SHARDS: usize = 64;
const SAMPLE_EVERY: u64 = 512;

#[repr(align(128))]
struct Padded<T>(T);

trait Map {
    fn read(&self, key: u64) -> u64;
    fn write(&self, key: u64, value: u64);
    fn block(
        &self,
        rng: &mut Rng,
        reads: u64,
        hot: bool,
        operations: &mut u64,
        latencies: &mut Vec<u64>,
        checksum: &mut u64,
    ) {
        do_block(self, rng, reads, hot, operations, latencies, checksum);
    }
}

struct StdMutex {
    shards: Vec<Padded<Mutex<HashMap<u64, u64, RandomState>>>>,
    hash: RandomState,
}
struct StdRw {
    shards: Vec<Padded<RwLock<HashMap<u64, u64, RandomState>>>>,
    hash: RandomState,
}
struct ParkingMutex {
    shards: Vec<Padded<parking_lot::Mutex<HashMap<u64, u64, RandomState>>>>,
    hash: RandomState,
}
struct ParkingRw {
    shards: Vec<Padded<parking_lot::RwLock<HashMap<u64, u64, RandomState>>>>,
    hash: RandomState,
}

fn shard(hash: u64, shards: usize) -> usize {
    // SwissTable consumes low bits for the bucket and top 7 bits for its tag.
    // Keep the shard independent of both for the tested table sizes.
    ((hash >> 32) as usize) & (shards - 1)
}

macro_rules! map_impl {
    ($t:ty, $read:ident, $write:ident, $($unwrap:tt)*) => {
        impl Map for $t {
            #[inline]
            fn read(&self, key: u64) -> u64 {
                let guard = self.shards[shard(self.hash.hash_one(key), self.shards.len())].0.$read() $($unwrap)*;
                *guard.get(&key).unwrap()
            }
            #[inline]
            fn write(&self, key: u64, value: u64) {
                let mut guard = self.shards[shard(self.hash.hash_one(key), self.shards.len())].0.$write() $($unwrap)*;
                guard.insert(key, value);
            }
        }
    };
}
map_impl!(StdMutex, lock, lock, .unwrap());
map_impl!(StdRw, read, write, .unwrap());
map_impl!(ParkingMutex, lock, lock,);
map_impl!(ParkingRw, read, write,);

struct Entry {
    hash: u64,
    key: u64,
    value: u64,
}
struct BrownMutex {
    shards: Vec<Padded<parking_lot::Mutex<hashbrown::HashTable<Entry>>>>,
    hash: RandomState,
}
struct BrownRw {
    shards: Vec<Padded<parking_lot::RwLock<hashbrown::HashTable<Entry>>>>,
    hash: RandomState,
}
macro_rules! brown_impl {
    ($t:ty, $read:ident, $write:ident) => {
        impl Map for $t {
            #[inline]
            fn read(&self, key: u64) -> u64 {
                let hash = self.hash.hash_one(key);
                self.shards[shard(hash, self.shards.len())]
                    .0
                    .$read()
                    .find(hash, |e| e.key == key)
                    .unwrap()
                    .value
            }
            #[inline]
            fn write(&self, key: u64, value: u64) {
                let hash = self.hash.hash_one(key);
                let mut table = self.shards[shard(hash, self.shards.len())].0.$write();
                if let Some(entry) = table.find_mut(hash, |e| e.key == key) {
                    entry.value = value;
                } else {
                    table.insert_unique(hash, Entry { hash, key, value }, |e| e.hash);
                }
            }
        }
    };
}
brown_impl!(BrownMutex, lock, lock);
brown_impl!(BrownRw, read, write);

struct Papaya(papaya::HashMap<u64, u64, RandomState>);
impl Map for Papaya {
    #[inline]
    fn read(&self, key: u64) -> u64 {
        *self.0.pin().get(&key).unwrap()
    }
    #[inline]
    fn write(&self, key: u64, value: u64) {
        self.0.pin().insert(key, value);
    }
}
struct PapayaBatch(papaya::HashMap<u64, u64, RandomState>);
impl Map for PapayaBatch {
    fn read(&self, key: u64) -> u64 {
        *self.0.pin().get(&key).unwrap()
    }
    fn write(&self, key: u64, value: u64) {
        self.0.pin().insert(key, value);
    }
    fn block(
        &self,
        rng: &mut Rng,
        reads: u64,
        hot: bool,
        operations: &mut u64,
        latencies: &mut Vec<u64>,
        checksum: &mut u64,
    ) {
        do_block(
            &self.0.pin(),
            rng,
            reads,
            hot,
            operations,
            latencies,
            checksum,
        );
    }
}
impl<G: papaya::Guard> Map for papaya::HashMapRef<'_, u64, u64, RandomState, G> {
    #[inline]
    fn read(&self, key: u64) -> u64 {
        *self.get(&key).unwrap()
    }
    #[inline]
    fn write(&self, key: u64, value: u64) {
        self.insert(key, value);
    }
}
struct Scc(scc::HashMap<u64, u64, RandomState>);
impl Map for Scc {
    #[inline]
    fn read(&self, key: u64) -> u64 {
        self.0.read_sync(&key, |_, v| *v).unwrap()
    }
    #[inline]
    fn write(&self, key: u64, value: u64) {
        self.0.upsert_sync(key, value);
    }
}

struct Rng(u64);
impl Rng {
    #[inline]
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[inline]
fn op<M: Map + ?Sized>(map: &M, rng: &mut Rng, reads: u64, hot: bool) -> u64 {
    let random = rng.next();
    let key = if hot && random % 10 < 9 {
        (random >> 8) % 64
    } else {
        (random >> 8) % KEYS
    };
    if rng.next() % 100 < reads {
        black_box(map.read(black_box(key)))
    } else {
        map.write(black_box(key), black_box(random));
        0
    }
}

#[inline]
fn do_block<M: Map + ?Sized>(
    map: &M,
    rng: &mut Rng,
    reads: u64,
    hot: bool,
    operations: &mut u64,
    latencies: &mut Vec<u64>,
    checksum: &mut u64,
) {
    for _ in 0..256 {
        if operations.is_multiple_of(SAMPLE_EVERY) {
            let t = Instant::now();
            *checksum ^= op(map, rng, reads, hot);
            latencies.push(t.elapsed().as_nanos() as u64);
        } else {
            *checksum ^= op(map, rng, reads, hot);
        }
        *operations += 1;
    }
}

fn cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let suffix = stat.rsplit_once(')')?.1;
    let fields: Vec<_> = suffix.split_whitespace().collect();
    Some(fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?)
}

struct ResultRow {
    ops: u64,
    seconds: f64,
    cpu_seconds: f64,
    latencies: Vec<u64>,
    checksum: u64,
}

fn bench<M: Map + Sync>(map: &M, threads: usize, reads: u64, hot: bool, millis: u64) -> ResultRow {
    let ready = Barrier::new(threads + 1);
    let barrier = Barrier::new(threads + 1);
    let duration = Duration::from_millis(millis);
    let warm = Duration::from_millis(30);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|i| {
                let b = &barrier;
                let ready = &ready;
                scope.spawn(move || {
                    let mut rng = Rng(0x9e3779b97f4a7c15 ^ (i as u64 + 1) * 0x100000001b3);
                    let start = Instant::now();
                    while start.elapsed() < warm {
                        for _ in 0..128 {
                            black_box(op(map, &mut rng, reads, hot));
                        }
                    }
                    let mut latencies = Vec::with_capacity(100_000);
                    let mut operations = 0u64;
                    let mut checksum = 0u64;
                    ready.wait();
                    b.wait();
                    let start = Instant::now();
                    loop {
                        map.block(
                            &mut rng,
                            reads,
                            hot,
                            &mut operations,
                            &mut latencies,
                            &mut checksum,
                        );
                        if start.elapsed() >= duration {
                            break;
                        }
                    }
                    (operations, latencies, checksum)
                })
            })
            .collect();
        ready.wait();
        let cpu = cpu_ticks();
        let start = Instant::now();
        barrier.wait();
        let mut ops = 0;
        let mut latencies = Vec::new();
        let mut checksum = 0;
        for handle in handles {
            let (n, l, c) = handle.join().unwrap();
            ops += n;
            latencies.extend(l);
            checksum ^= c;
        }
        let seconds = start.elapsed().as_secs_f64();
        let cpu_seconds = cpu
            .zip(cpu_ticks())
            .map(|(a, b)| (b - a) as f64 / 100.0)
            .unwrap_or(f64::NAN);
        latencies.sort_unstable();
        ResultRow {
            ops,
            seconds,
            cpu_seconds,
            latencies,
            checksum,
        }
    })
}

fn quantile(values: &[u64], q: f64) -> u64 {
    values[((values.len() - 1) as f64 * q).ceil() as usize]
}

fn emit<M: Map + Sync>(
    name: &str,
    map: M,
    rounds: usize,
    millis: u64,
    shards: usize,
    thread_counts: &[usize],
) {
    for key in 0..KEYS {
        map.write(key, key);
    }
    for round in 1..=rounds {
        for hot in [false, true] {
            for reads in [99, 50, 0] {
                for &threads in thread_counts {
                    let r = bench(&map, threads, reads, hot, millis);
                    println!(
                        "{name},{shards},{round},{threads},{reads},{},{},{:.6},{:.3},{:.3},{},{},{},{},{:.3},{}",
                        if hot { "hot90" } else { "uniform" },
                        r.ops,
                        r.seconds,
                        r.ops as f64 / r.seconds,
                        r.cpu_seconds,
                        quantile(&r.latencies, 0.5),
                        quantile(&r.latencies, 0.95),
                        quantile(&r.latencies, 0.99),
                        quantile(&r.latencies, 0.999),
                        r.cpu_seconds / r.seconds,
                        r.checksum
                    );
                }
            }
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let selection = args.get(1).map(String::as_str).unwrap_or("all");
    let rounds = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(3);
    let millis = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(300);
    let shards = args
        .get(4)
        .and_then(|a| a.parse().ok())
        .unwrap_or(DEFAULT_SHARDS);
    assert!(shards.is_power_of_two());
    let thread_counts: Vec<usize> = args
        .get(5)
        .map(String::as_str)
        .unwrap_or("1,2,4,8")
        .split(',')
        .map(|a| a.parse().unwrap())
        .collect();
    let hash = RandomState::new();
    println!(
        "backend,shards,round,threads,read_percent,distribution,operations,seconds,ops_per_sec,cpu_seconds,p50_sample_ns,p95_sample_ns,p99_sample_ns,p999_sample_ns,cpu_cores,checksum"
    );
    macro_rules! run {
        ($name:literal, $map:expr) => {
            if selection == "all" || selection.split(',').any(|n| n == $name) {
                emit($name, $map, rounds, millis, shards, &thread_counts);
            }
        };
    }
    run!(
        "std_mutex",
        StdMutex {
            shards: (0..shards)
                .map(|_| Padded(Mutex::new(HashMap::with_capacity_and_hasher(
                    KEYS as usize / shards,
                    hash.clone()
                ))))
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "std_rwlock",
        StdRw {
            shards: (0..shards)
                .map(|_| Padded(RwLock::new(HashMap::with_capacity_and_hasher(
                    KEYS as usize / shards,
                    hash.clone()
                ))))
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "parking_mutex",
        ParkingMutex {
            shards: (0..shards)
                .map(
                    |_| Padded(parking_lot::Mutex::new(HashMap::with_capacity_and_hasher(
                        KEYS as usize / shards,
                        hash.clone()
                    )))
                )
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "parking_rwlock",
        ParkingRw {
            shards: (0..shards)
                .map(
                    |_| Padded(parking_lot::RwLock::new(HashMap::with_capacity_and_hasher(
                        KEYS as usize / shards,
                        hash.clone()
                    )))
                )
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "hashbrown_mutex",
        BrownMutex {
            shards: (0..shards)
                .map(|_| Padded(parking_lot::Mutex::new(
                    hashbrown::HashTable::with_capacity(KEYS as usize / shards)
                )))
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "hashbrown_rwlock",
        BrownRw {
            shards: (0..shards)
                .map(|_| Padded(parking_lot::RwLock::new(
                    hashbrown::HashTable::with_capacity(KEYS as usize / shards)
                )))
                .collect(),
            hash: hash.clone()
        }
    );
    run!(
        "papaya",
        Papaya(
            papaya::HashMap::builder()
                .capacity(KEYS as usize)
                .hasher(hash.clone())
                .build()
        )
    );
    run!(
        "papaya_batch256",
        PapayaBatch(
            papaya::HashMap::builder()
                .capacity(KEYS as usize)
                .hasher(hash.clone())
                .build()
        )
    );
    run!(
        "scc",
        Scc(scc::HashMap::with_capacity_and_hasher(
            KEYS as usize,
            hash.clone()
        ))
    );
}
