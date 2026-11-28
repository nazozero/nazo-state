//! Read-path A/B with an exact snapshot of the measured production Store.
//! Maps other than `core` are single-key candidates, not equivalent engines.
//! `prehashed` and `compact` are explicitly incomplete diagnostics.
//! No weak hash function is used. All candidates share a cloned RandomState.
#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "../baselines/store_read_v1.rs"]
mod store;

use hashbrown::HashTable;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::hint::black_box;
use std::marker::PhantomData;
use std::mem::{offset_of, size_of};
use std::sync::{Barrier, OnceLock};
use std::time::{Duration, Instant};

pub(crate) type Key = [u8; 16];
type Full = store::Record<Key, Vec<u8>>;
pub(crate) const KEYS: usize = 65_536;
const SAMPLE_EVERY: u64 = 64;
pub(crate) const PAYLOAD: [u8; 64] = [b'x'; 64];

#[repr(align(128))]
struct Padded<T>(T);
#[repr(align(64))]
struct Aligned(Full);
struct Compact {
    hash: u64,
    key: Key,
    value: Vec<u8>,
}

trait Item: Send + Sync {
    fn new(hash: u64, key: Key) -> Self;
    fn hash(&self) -> u64;
    fn key(&self) -> &Key;
    fn value(&self) -> Option<&[u8]>;
    fn replace(&mut self, value: Vec<u8>) -> Vec<u8>;
}
impl Item for Full {
    fn new(hash: u64, key: Key) -> Self {
        Self {
            hash,
            key,
            value: PAYLOAD.to_vec(),
            expires_at: None,
        }
    }
    #[inline]
    fn hash(&self) -> u64 {
        self.hash
    }
    #[inline]
    fn key(&self) -> &Key {
        &self.key
    }
    #[inline]
    fn value(&self) -> Option<&[u8]> {
        self.expires_at
            .is_none_or(|d| Instant::now() < d)
            .then_some(&self.value)
    }
    #[inline]
    fn replace(&mut self, value: Vec<u8>) -> Vec<u8> {
        self.expires_at = None;
        std::mem::replace(&mut self.value, value)
    }
}
impl Item for Aligned {
    fn new(hash: u64, key: Key) -> Self {
        Self(Full::new(hash, key))
    }
    #[inline]
    fn hash(&self) -> u64 {
        self.0.hash()
    }
    #[inline]
    fn key(&self) -> &Key {
        self.0.key()
    }
    #[inline]
    fn value(&self) -> Option<&[u8]> {
        self.0.value()
    }
    #[inline]
    fn replace(&mut self, value: Vec<u8>) -> Vec<u8> {
        self.0.replace(value)
    }
}
impl Item for Compact {
    fn new(hash: u64, key: Key) -> Self {
        Self {
            hash,
            key,
            value: PAYLOAD.to_vec(),
        }
    }
    #[inline]
    fn hash(&self) -> u64 {
        self.hash
    }
    #[inline]
    fn key(&self) -> &Key {
        &self.key
    }
    #[inline]
    fn value(&self) -> Option<&[u8]> {
        Some(&self.value)
    }
    #[inline]
    fn replace(&mut self, value: Vec<u8>) -> Vec<u8> {
        std::mem::replace(&mut self.value, value)
    }
}

trait Lock<T>: Send + Sync {
    fn new(value: T) -> Self;
    fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R;
    fn write<R>(&self, f: impl FnOnce(&mut T) -> R) -> R;
}
impl<T: Send + Sync> Lock<T> for parking_lot::RwLock<T> {
    fn new(value: T) -> Self {
        Self::new(value)
    }
    #[inline]
    fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.read())
    }
    #[inline]
    fn write<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.write())
    }
}
impl<T: Send> Lock<T> for parking_lot::Mutex<T> {
    fn new(value: T) -> Self {
        Self::new(value)
    }
    #[inline]
    fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.lock())
    }
    #[inline]
    fn write<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.lock())
    }
}
impl<T: Send + Sync> Lock<T> for std::sync::RwLock<T> {
    fn new(value: T) -> Self {
        Self::new(value)
    }
    #[inline]
    fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.read().unwrap())
    }
    #[inline]
    fn write<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.write().unwrap())
    }
}

#[inline]
pub(crate) fn inspect(value: &[u8]) -> u64 {
    value.len() as u64 + u64::from(value[0]) + u64::from(value[value.len() - 1])
}
#[inline]
fn shard(hash: u64, shards: usize) -> usize {
    ((hash >> 32) as usize) & (shards - 1)
}

pub(crate) trait Map: Sync {
    fn read(&self, key: &Key, index: usize) -> u64;
    fn write(&self, key: &Key, index: usize);
    fn fixed_shard_bytes(&self) -> usize {
        0
    }
    fn record_size(&self) -> usize {
        0
    }
}

struct Core(store::Store<Key, Vec<u8>>);
impl Map for Core {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0.read(key, |v| inspect(v.expect("hit required")))
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        self.0.insert(*key, PAYLOAD.to_vec());
    }
    fn fixed_shard_bytes(&self) -> usize {
        self.0.shard_count() * size_of::<store::Shard<Key, Vec<u8>>>()
    }
    fn record_size(&self) -> usize {
        size_of::<Full>()
    }
}

struct Brown<L, E, const PREHASHED: bool> {
    shards: Vec<Padded<L>>,
    hasher: RandomState,
    hashes: Vec<u64>,
    entry: PhantomData<E>,
}
impl<L: Lock<HashTable<E>>, E: Item, const P: bool> Brown<L, E, P> {
    fn new(keys: &[Key], shards: usize, hasher: RandomState) -> Self {
        let map = Self {
            shards: (0..shards)
                .map(|_| Padded(L::new(HashTable::with_capacity(KEYS.div_ceil(shards)))))
                .collect(),
            hashes: if P {
                keys.iter().map(|k| hasher.hash_one(k)).collect()
            } else {
                Vec::new()
            },
            hasher,
            entry: PhantomData,
        };
        for key in keys {
            let hash = map.hasher.hash_one(key);
            map.shards[shard(hash, shards)].0.write(|t| {
                t.insert_unique(hash, E::new(hash, *key), Item::hash);
            });
        }
        map
    }
    #[inline]
    fn hash(&self, key: &Key, index: usize) -> u64 {
        if P {
            self.hashes[index]
        } else {
            self.hasher.hash_one(key)
        }
    }
}
impl<L: Lock<HashTable<E>>, E: Item, const P: bool> Map for Brown<L, E, P> {
    #[inline]
    fn read(&self, key: &Key, index: usize) -> u64 {
        let hash = self.hash(key, index);
        self.shards[shard(hash, self.shards.len())].0.read(|table| {
            inspect(
                table
                    .find(hash, |e| e.key() == key)
                    .and_then(Item::value)
                    .expect("hit required"),
            )
        })
    }
    #[inline]
    fn write(&self, key: &Key, index: usize) {
        let hash = self.hash(key, index);
        // The payload is copied before entering protection, as in the engine API.
        let value = PAYLOAD.to_vec();
        let old = self.shards[shard(hash, self.shards.len())]
            .0
            .write(|table| {
                table
                    .find_mut(hash, |e| e.key() == key)
                    .expect("prefilled key")
                    .replace(value)
            });
        drop(old);
    }
    fn fixed_shard_bytes(&self) -> usize {
        self.shards.len() * size_of::<Padded<L>>()
    }
    fn record_size(&self) -> usize {
        size_of::<E>()
    }
}

struct Value {
    bytes: Vec<u8>,
    deadline: Option<Instant>,
}
impl Value {
    fn new() -> Self {
        Self {
            bytes: PAYLOAD.to_vec(),
            deadline: None,
        }
    }
    #[inline]
    fn read(&self) -> u64 {
        assert!(self.deadline.is_none_or(|d| Instant::now() < d));
        inspect(&self.bytes)
    }
}
struct Papaya(papaya::HashMap<Key, Value, RandomState>);
impl Map for Papaya {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0.pin().get(key).expect("hit required").read()
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        self.0.pin().insert(*key, Value::new());
    }
    fn record_size(&self) -> usize {
        size_of::<(Key, Value)>()
    }
}
struct PapayaEntry(papaya::HashMap<Key, parking_lot::RwLock<Value>, RandomState>);
impl Map for PapayaEntry {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0.pin().get(key).expect("hit required").read().read()
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        let replacement = Value::new();
        let pin = self.0.pin();
        let mut entry = pin.get(key).expect("prefilled key").write();
        let old = std::mem::replace(&mut *entry, replacement);
        drop(entry);
        drop(old);
    }
    fn record_size(&self) -> usize {
        size_of::<(Key, parking_lot::RwLock<Value>)>()
    }
}
struct HashOnly(RandomState);
impl Map for HashOnly {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0.hash_one(key)
    }
    fn write(&self, _: &Key, _: usize) {
        unreachable!("hash-only is a read diagnostic")
    }
}

struct Rng(u64);
impl Rng {
    #[inline]
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}
struct ThreadResult {
    ops: u64,
    samples: Vec<u64>,
    checksum: u64,
    finish: Instant,
}
struct Work {
    key_rng: Rng,
    choice_rng: Rng,
    sample_rng: Rng,
    result: ThreadResult,
}
impl Work {
    fn new(thread: usize, round: usize) -> Self {
        let seed = 0x4e415a4f53544154u64
            .wrapping_add(thread as u64 * 0x100000001b3)
            .wrapping_add((round as u64) << 32);
        Self {
            key_rng: Rng(seed),
            choice_rng: Rng(seed ^ 0x7265616477726974),
            sample_rng: Rng(seed ^ 0x73616d706c657200),
            result: ThreadResult {
                ops: 0,
                samples: Vec::with_capacity(100_000),
                checksum: 0,
                finish: Instant::now(),
            },
        }
    }
    #[inline]
    fn block<M: Map>(
        &mut self,
        map: &M,
        keys: &[Key],
        read_percent: u64,
        hot: bool,
        measured: bool,
    ) {
        for _ in 0..64 {
            let in_hot = hot && !self.key_rng.next().is_multiple_of(10);
            let index = (self.key_rng.next() % if in_hot { 64 } else { KEYS as u64 }) as usize;
            let key = black_box(&keys[index]);
            let read = self.choice_rng.next() % 100 < read_percent;
            let sample = measured && self.sample_rng.next().is_multiple_of(SAMPLE_EVERY);
            let entered = sample.then(Instant::now);
            if read {
                self.result.checksum = self
                    .result
                    .checksum
                    .wrapping_add(black_box(map.read(key, index)));
            } else {
                map.write(key, index);
            }
            if let Some(entered) = entered {
                self.result
                    .samples
                    .push(entered.elapsed().as_nanos() as u64);
            }
            self.result.ops += 1;
        }
    }
}

fn cpu_ticks() -> u64 {
    let text = std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<_> = text
        .rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .collect();
    fields[11].parse::<u64>().unwrap() + fields[12].parse::<u64>().unwrap()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn bench<M: Map>(
    map: M,
    name: &str,
    keys: &[Key],
    shards: usize,
    threads: usize,
    reads: u64,
    hot: bool,
    round: usize,
    millis: u64,
    ticks_per_second: f64,
) {
    let ready = Barrier::new(threads + 1);
    let go = Barrier::new(threads + 1);
    let begin = OnceLock::new();
    let (ops, seconds, cpu, mut samples, checksum) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|thread| {
                let (map, ready, go, begin) = (&map, &ready, &go, &begin);
                scope.spawn(move || {
                    let mut work = Work::new(thread, round);
                    let warm_end = Instant::now() + Duration::from_millis(60);
                    while Instant::now() < warm_end {
                        work.block(map, keys, reads, hot, false);
                    }
                    // Every candidate starts the timed phase at the same stream
                    // position; warm-up speed must not choose its first keys.
                    work = Work::new(thread, round);
                    ready.wait();
                    go.wait();
                    let end = *begin.get().unwrap() + Duration::from_millis(millis);
                    while Instant::now() < end {
                        work.block(map, keys, reads, hot, true);
                    }
                    work.result.finish = Instant::now();
                    work.result
                })
            })
            .collect();
        ready.wait();
        let before_cpu = cpu_ticks();
        let started = Instant::now();
        begin.set(started).unwrap();
        go.wait();
        let results: Vec<_> = handles.into_iter().map(|t| t.join().unwrap()).collect();
        let cpu = (cpu_ticks() - before_cpu) as f64 / ticks_per_second;
        let ended = results.iter().map(|r| r.finish).max().unwrap();
        let ops = results.iter().map(|r| r.ops).sum::<u64>();
        let checksum = results.iter().fold(0u64, |s, r| s.wrapping_add(r.checksum));
        let samples = results
            .into_iter()
            .flat_map(|r| r.samples)
            .collect::<Vec<_>>();
        (
            ops,
            ended.duration_since(started).as_secs_f64(),
            cpu,
            samples,
            checksum,
        )
    });
    if reads == 100 && name != "hash_only" {
        assert_eq!(checksum, ops * inspect(&PAYLOAD));
    }
    samples.sort_unstable();
    let quantile = |q: f64| {
        samples[((samples.len() as f64 * q).ceil() as usize)
            .saturating_sub(1)
            .min(samples.len() - 1)]
    };
    println!("{name},{round},{shards},{threads},{reads},{},{ops},{seconds:.9},{:.3},{cpu:.6},{:.6},{},{},{},{},{},{},{checksum},{}",
             if hot { "hot90" } else { "uniform" }, ops as f64 / seconds, cpu / seconds,
             samples.len(), quantile(0.95), quantile(0.99), quantile(0.999), map.fixed_shard_bytes(), map.record_size(),
             cfg!(feature = "papaya-fast-barrier"));
}

#[allow(clippy::too_many_arguments)]
fn dispatch(
    name: &str,
    keys: &[Key],
    hasher: RandomState,
    shards: usize,
    threads: usize,
    reads: u64,
    hot: bool,
    round: usize,
    millis: u64,
    ticks: f64,
) {
    macro_rules! run {
        ($map:expr) => {
            bench(
                $map, name, keys, shards, threads, reads, hot, round, millis, ticks,
            )
        };
    }
    match name {
        "core" => {
            let map = store::Store::with_hasher_and_shards(KEYS, shards, hasher);
            for key in keys {
                map.insert(*key, PAYLOAD.to_vec());
            }
            run!(Core(map));
        }
        "rw" => run!(
            Brown::<parking_lot::RwLock<HashTable<Full>>, Full, false>::new(keys, shards, hasher)
        ),
        "mutex" => run!(
            Brown::<parking_lot::Mutex<HashTable<Full>>, Full, false>::new(keys, shards, hasher)
        ),
        "std_rw" => run!(
            Brown::<std::sync::RwLock<HashTable<Full>>, Full, false>::new(keys, shards, hasher)
        ),
        "aligned" => run!(Brown::<
            parking_lot::RwLock<HashTable<Aligned>>,
            Aligned,
            false,
        >::new(keys, shards, hasher)),
        "compact" => run!(Brown::<
            parking_lot::RwLock<HashTable<Compact>>,
            Compact,
            false,
        >::new(keys, shards, hasher)),
        "prehashed" => run!(
            Brown::<parking_lot::RwLock<HashTable<Full>>, Full, true>::new(keys, shards, hasher)
        ),
        "hash_only" => run!(HashOnly(hasher)),
        "papaya" => {
            let map = papaya::HashMap::builder()
                .hasher(hasher)
                .capacity(KEYS)
                .build();
            for key in keys {
                map.pin().insert(*key, Value::new());
            }
            run!(Papaya(map));
        }
        "papaya_entry" => {
            let map = papaya::HashMap::builder()
                .hasher(hasher)
                .capacity(KEYS)
                .build();
            for key in keys {
                map.pin()
                    .insert(*key, parking_lot::RwLock::new(Value::new()));
            }
            run!(PapayaEntry(map));
        }
        _ => panic!("unknown candidate {name}"),
    }
}

fn list<T: std::str::FromStr>(value: &str) -> Vec<T>
where
    T::Err: std::fmt::Debug,
{
    value.split(',').map(|v| v.parse().unwrap()).collect()
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let names = args
        .get(1)
        .map(String::as_str)
        .unwrap_or("core,rw,mutex,std_rw,aligned,compact,prehashed,papaya,papaya_entry,hash_only");
    let rounds: usize = args.get(2).map(|x| x.parse().unwrap()).unwrap_or(3);
    let millis: u64 = args.get(3).map(|x| x.parse().unwrap()).unwrap_or(350);
    let shards = list::<usize>(
        args.get(4)
            .map(String::as_str)
            .unwrap_or("256,1024,4096,16384"),
    );
    let threads = list::<usize>(args.get(5).map(String::as_str).unwrap_or("1,8"));
    let reads = list::<u64>(args.get(6).map(String::as_str).unwrap_or("100"));
    let hot = match args.get(7).map(String::as_str).unwrap_or("uniform") {
        "uniform" => vec![false],
        "hot" => vec![true],
        "both" => vec![false, true],
        _ => panic!("distribution uniform|hot|both"),
    };
    assert!(
        rounds > 0 && millis >= 10 && shards.iter().all(|s| s.is_power_of_two() && *s <= 65_536)
    );
    assert!(threads.iter().all(|t| *t > 0) && reads.iter().all(|r| *r <= 100));
    let ticks = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .unwrap();
    let ticks: f64 = std::str::from_utf8(&ticks.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let keys: Vec<Key> = (0..KEYS)
        .map(|n| {
            let mut key = *b"nazo-key00000000";
            key[8..].copy_from_slice(&(n as u64).to_le_bytes());
            key
        })
        .collect();
    eprintln!("Record size={} align={} offsets hash={} key={} value={} expiry={}; aligned={} compact={}; core shard bytes={}; SipHash RandomState; sample 1/{SAMPLE_EVERY}; warmup60ms; no TTL entries; no deletion/transaction in candidates",
              size_of::<Full>(), std::mem::align_of::<Full>(), offset_of!(Full, hash), offset_of!(Full, key), offset_of!(Full, value), offset_of!(Full, expires_at), size_of::<Aligned>(), size_of::<Compact>(), size_of::<store::Shard<Key, Vec<u8>>>());
    println!("candidate,round,shards,threads,read_percent,distribution,operations,seconds,ops_per_second,cpu_seconds,cpu_cores,samples,p95_ns,p99_ns,p999_ns,fixed_shard_bytes,record_size,checksum,papaya_fast_barrier");
    for round in 0..rounds {
        let hasher = RandomState::new();
        let mut cases = Vec::new();
        for name in names.split(',') {
            let counts = if matches!(name, "papaya" | "papaya_entry" | "hash_only") {
                vec![0]
            } else {
                shards.clone()
            };
            for count in counts {
                for &thread in &threads {
                    for &read in &reads {
                        for &hot in &hot {
                            if name == "hash_only" && read != 100 {
                                continue;
                            }
                            cases.push((name, count, thread, read, hot));
                        }
                    }
                }
            }
        }
        let mut order = Rng(0x20261128 + round as u64);
        for i in (1..cases.len()).rev() {
            let j = order.next() as usize % (i + 1);
            cases.swap(i, j);
        }
        for (name, shards, threads, reads, hot) in cases {
            dispatch(
                name,
                &keys,
                hasher.clone(),
                shards,
                threads,
                reads,
                hot,
                round,
                millis,
                ticks,
            );
        }
    }
}
