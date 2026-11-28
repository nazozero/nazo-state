//! Actual public PreparedRead API: ordinary, prepare every call, reuse handle.
//! Standalone read-only workload, never substituted for ordinary engine results.
#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "read_paths.rs"]
mod harness;
#[allow(dead_code)]
#[path = "../../../src/store.rs"]
mod store;

use harness::{inspect, Key, Map, KEYS, PAYLOAD};
use std::collections::hash_map::RandomState;
use std::mem::size_of;
use std::time::Instant;
use store::{PreparedRead, Store};

type Native = Store<Key, Vec<u8>>;
type Handle<'a> = PreparedRead<'a, Key, Vec<u8>, Key>;

struct Ordinary<'a>(&'a Native);
struct Each<'a>(&'a Native);
struct Prepared<'a> {
    store: &'a Native,
    handles: Vec<Handle<'a>>,
}

impl Map for Ordinary<'_> {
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
        size_of::<store::Record<Key, Vec<u8>>>()
    }
}
impl Map for Each<'_> {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0
            .prepare_read(key)
            .read(|v| inspect(v.expect("hit required")))
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        self.0.insert(*key, PAYLOAD.to_vec());
    }
    fn fixed_shard_bytes(&self) -> usize {
        self.0.shard_count() * size_of::<store::Shard<Key, Vec<u8>>>()
    }
    fn record_size(&self) -> usize {
        size_of::<store::Record<Key, Vec<u8>>>()
    }
}
impl Map for Prepared<'_> {
    #[inline]
    fn read(&self, _: &Key, index: usize) -> u64 {
        self.handles[index].read(|v| inspect(v.expect("hit required")))
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        self.store.insert(*key, PAYLOAD.to_vec());
    }
    fn fixed_shard_bytes(&self) -> usize {
        self.store.shard_count() * size_of::<store::Shard<Key, Vec<u8>>>()
    }
    fn record_size(&self) -> usize {
        size_of::<store::Record<Key, Vec<u8>>>()
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let rounds: usize = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(3);
    let millis: u64 = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(1000);
    let shards: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(256);
    assert!(rounds > 0 && millis >= 10 && shards.is_power_of_two() && shards <= 65_536);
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
    eprintln!("Actual public API; RandomState; {KEYS} keys; 64B owned payload; Handle={}B; warmup60ms; random sample1/64; worker seeds use FNV-prime offset, not SplitMix step; preparation includes allocation and all key hashes", size_of::<Handle<'_>>());
    println!("preparation_ns,handle_count,handle_bytes,candidate,round,shards,threads,read_percent,distribution,operations,seconds,ops_per_second,cpu_seconds,cpu_cores,samples,p95_ns,p99_ns,p999_ns,fixed_shard_bytes,record_size,checksum,papaya_fast_barrier");
    for round in 0..rounds {
        let hasher = RandomState::new();
        let mut modes = ["ordinary", "prepare_each", "prepared_reuse"];
        modes.rotate_left(round % 3);
        for threads in [1, 8] {
            for mode in modes {
                let store = Store::with_hasher_and_shards(KEYS, shards, hasher.clone());
                for key in &keys {
                    store.insert(*key, PAYLOAD.to_vec());
                }
                match mode {
                    "ordinary" => {
                        print!("0,0,0,");
                        harness::bench(
                            Ordinary(&store),
                            mode,
                            &keys,
                            shards,
                            threads,
                            100,
                            false,
                            round,
                            millis,
                            ticks,
                        );
                    }
                    "prepare_each" => {
                        print!("0,0,0,");
                        harness::bench(
                            Each(&store),
                            mode,
                            &keys,
                            shards,
                            threads,
                            100,
                            false,
                            round,
                            millis,
                            ticks,
                        );
                    }
                    "prepared_reuse" => {
                        let started = Instant::now();
                        let handles: Vec<_> =
                            keys.iter().map(|key| store.prepare_read(key)).collect();
                        let preparation_ns = started.elapsed().as_nanos();
                        print!(
                            "{preparation_ns},{},{},",
                            handles.len(),
                            handles.capacity() * size_of::<Handle<'_>>()
                        );
                        harness::bench(
                            Prepared {
                                store: &store,
                                handles,
                            },
                            mode,
                            &keys,
                            shards,
                            threads,
                            100,
                            false,
                            round,
                            millis,
                            ticks,
                        );
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}
