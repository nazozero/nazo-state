//! Same 64-byte payload in two native layouts; this is not a variable-byte API comparison.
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
use store::Store;

struct Bytes(Store<Key, Vec<u8>>);
struct Inline(Store<Key, [u8; 64]>);

impl Map for Bytes {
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
impl Map for Inline {
    #[inline]
    fn read(&self, key: &Key, _: usize) -> u64 {
        self.0.read(key, |v| inspect(v.expect("hit required")))
    }
    #[inline]
    fn write(&self, key: &Key, _: usize) {
        // Same 64 owned bytes, copied into the replacement native value. There is
        // no payload allocation to remove: [u8; 64] does not need one.
        self.0.insert(*key, PAYLOAD);
    }
    fn fixed_shard_bytes(&self) -> usize {
        self.0.shard_count() * size_of::<store::Shard<Key, [u8; 64]>>()
    }
    fn record_size(&self) -> usize {
        size_of::<store::Record<Key, [u8; 64]>>()
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let rounds: usize = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(3);
    let millis: u64 = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(500);
    let shards: usize = args.get(3).map(|s| s.parse().unwrap()).unwrap_or(1024);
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
    eprintln!("Current production Store; ordinary unprepared read; RandomState cloned per round; 65536 16B keys; equal 64B payload and inspection; Vec value={}B/record={}B, array value={}B/record={}B; setup includes Store construction and all prefill writes; warmup60ms, independent random sample1/64", size_of::<Vec<u8>>(), size_of::<store::Record<Key, Vec<u8>>>(), size_of::<[u8; 64]>(), size_of::<store::Record<Key, [u8; 64]>>());
    println!("setup_ns,native_value_bytes,candidate,round,shards,threads,read_percent,distribution,operations,seconds,ops_per_second,cpu_seconds,cpu_cores,samples,p95_ns,p99_ns,p999_ns,fixed_shard_bytes,record_size,checksum,papaya_fast_barrier");
    for round in 0..rounds {
        let hasher = RandomState::new();
        for threads in [1, 8] {
            for reads in [100, 50, 0] {
                // Alternate adjacent layout order; keep each comparison close
                // in wall time instead of putting all of one layout first.
                let modes = if (round + threads + reads as usize).is_multiple_of(2) {
                    ["vec", "inline_array"]
                } else {
                    ["inline_array", "vec"]
                };
                for mode in modes {
                    let started = Instant::now();
                    if mode == "vec" {
                        let store = Store::with_hasher_and_shards(KEYS, shards, hasher.clone());
                        for key in &keys {
                            store.insert(*key, PAYLOAD.to_vec());
                        }
                        let setup_ns = started.elapsed().as_nanos();
                        print!("{setup_ns},{},", size_of::<Vec<u8>>());
                        harness::bench(
                            Bytes(store),
                            mode,
                            &keys,
                            shards,
                            threads,
                            reads,
                            false,
                            round,
                            millis,
                            ticks,
                        );
                    } else {
                        let store = Store::with_hasher_and_shards(KEYS, shards, hasher.clone());
                        for key in &keys {
                            store.insert(*key, PAYLOAD);
                        }
                        let setup_ns = started.elapsed().as_nanos();
                        print!("{setup_ns},{},", size_of::<[u8; 64]>());
                        harness::bench(
                            Inline(store),
                            mode,
                            &keys,
                            shards,
                            threads,
                            reads,
                            false,
                            round,
                            millis,
                            ticks,
                        );
                    }
                }
            }
        }
    }
}
