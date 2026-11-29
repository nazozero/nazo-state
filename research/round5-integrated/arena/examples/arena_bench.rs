use integrated_state::{Change, Store};
use serde_json::json;
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::time::{Duration, Instant};

type Hash = BuildHasherDefault<DefaultHasher>;
type Candidate<const F: bool, const C: bool, const ONE: bool, const PACK: bool, const H: u8> =
    Store<u64, u64, Hash, F, C, ONE, PACK, H>;
type Base = nazo_state::Store<u64, u64, Hash>;
type Arena<const H: u8> = integrated_arena::Store<u64, u64, Hash, H>;

struct Input {
    kind: String,
    work: String,
    n: usize,
    ops: usize,
    latency: bool,
    shards: usize,
}
fn quantiles(mut samples: Vec<u64>) -> serde_json::Value {
    if samples.is_empty() {
        return serde_json::Value::Null;
    }
    samples.sort_unstable();
    let n = samples.len();
    let q = |a: usize, b: usize| samples[(n * a).div_ceil(b) - 1];
    json!({"samples":n,"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),"p999_ns":(n>=100000).then(||q(999,1000)),"max_ns":samples[n-1]})
}
fn measure(input: &Input, mut action: impl FnMut(u64) -> u64) -> serde_json::Value {
    let mut rng = 0x4d595df4d0f33173u64;
    let mut samples = Vec::with_capacity(if input.latency { input.ops } else { 0 });
    let mut checksum = 0u64;
    for _ in 0..10000 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        black_box(action(rng));
    }
    let start = Instant::now();
    for _ in 0..input.ops {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let stamp = input.latency.then(Instant::now);
        checksum = checksum.wrapping_add(black_box(action(rng)));
        if let Some(stamp) = stamp {
            samples.push(stamp.elapsed().as_nanos() as u64);
        }
    }
    let elapsed = start.elapsed().as_nanos();
    json!({"elapsed_ns":elapsed,"ns_per_operation":elapsed as f64/input.ops as f64,"operations":input.ops,"checksum":checksum,"latency":quantiles(samples)})
}
fn candidate<const F: bool, const C: bool, const ONE: bool, const PACK: bool, const H: u8>(
    input: &Input,
) -> serde_json::Value {
    let store = Candidate::<F, C, ONE, PACK, H>::with_hasher_and_shards(
        input.n,
        input.shards,
        Hash::default(),
    );
    let future = Instant::now() + Duration::from_secs(3600);
    for key in 0..input.n as u64 {
        if input.work.starts_with("renew") || input.work == "ttl-read" {
            store.insert_until(key, key, future + Duration::from_nanos(key % 17));
        } else {
            store.insert(key, key);
        }
    }
    let keys: Vec<_> = (0..input.n as u64).collect();
    let m = input.n as u64;
    let result = match input.work.as_str() {
        "read" | "ttl-read" => measure(input, |r| store.read(&(r % m), |v| *v.unwrap())),
        "miss" => measure(input, |r| {
            store.read(&(r % m + m), |v| u64::from(v.is_some()))
        }),
        "prepared" => {
            let handles: Vec<_> = keys.iter().map(|k| store.prepare_read(k)).collect();
            measure(input, |r| handles[(r % m) as usize].read(|v| *v.unwrap()))
        }
        "renew-extend" => {
            let mut step = 100u64;
            measure(input, |r| {
                step += 1;
                u64::from(store.renew(r % m, Some(future + Duration::from_nanos(step))))
            })
        }
        "renew-late" => measure(input, |r| {
            u64::from(store.renew(r % m, Some(future + Duration::from_nanos(r % 4096))))
        }),
        "renew-early" => measure(input, |r| {
            u64::from(store.renew(r % m, Some(future - Duration::from_nanos(r % 4096))))
        }),
        "tx2" => measure(input, |r| {
            let a = r % m;
            let b = (a + 1) % m;
            store
                .transaction([a, b], |e| {
                    let x = *e[0].unwrap().value;
                    let y = *e[1].unwrap().value;
                    (
                        [
                            Change::set(x.wrapping_add(1)),
                            Change::set(y.wrapping_sub(1)),
                        ],
                        x.wrapping_add(y),
                    )
                })
                .unwrap()
        }),
        "churn" => measure(input, |r| {
            let key = r % m;
            let old = store.remove(&key).unwrap();
            assert!(store.insert(key, old).is_none());
            old
        }),
        "stale-expire" => measure(input, |r| {
            let key = r % m;
            store.insert_until(key, key, Instant::now());
            store.insert_until(key, key, future);
            store.sweep(input.shards).removed as u64
        }),
        "sparse-expire" => measure(input, |r| {
            let key = r % m;
            store.renew(key, Some(Instant::now()));
            let n = store.sweep(input.shards).removed;
            store.insert_until(key, key, future);
            n as u64
        }),
        _ => panic!("unknown workload"),
    };
    assert_eq!(store.resident_len(), input.n);
    result
}
fn arena<const H: u8>(input: &Input) -> serde_json::Value {
    let store = Arena::<H>::with_hasher_and_shards(input.n, input.shards, Hash::default());
    let future = Instant::now() + Duration::from_secs(3600);
    for key in 0..input.n as u64 {
        if input.work.starts_with("renew") || input.work == "ttl-read" {
            store.insert_until(key, key, future + Duration::from_nanos(key % 17));
        } else {
            store.insert(key, key);
        }
    }
    let keys: Vec<_> = (0..input.n as u64).collect();
    let m = input.n as u64;
    let result = match input.work.as_str() {
        "read" | "ttl-read" => measure(input, |r| store.read(&(r % m), |v| *v.unwrap())),
        "miss" => measure(input, |r| {
            store.read(&(r % m + m), |v| u64::from(v.is_some()))
        }),
        "prepared" => {
            let handles: Vec<_> = keys.iter().map(|k| store.prepare_read(k)).collect();
            measure(input, |r| handles[(r % m) as usize].read(|v| *v.unwrap()))
        }
        "renew-extend" => {
            let mut step = 100u64;
            measure(input, |r| {
                step += 1;
                u64::from(store.renew(r % m, Some(future + Duration::from_nanos(step))))
            })
        }
        "renew-late" => measure(input, |r| {
            u64::from(store.renew(r % m, Some(future + Duration::from_nanos(r % 4096))))
        }),
        "renew-early" => measure(input, |r| {
            u64::from(store.renew(r % m, Some(future - Duration::from_nanos(r % 4096))))
        }),
        "tx2" => measure(input, |r| {
            let a = r % m;
            let b = (a + 1) % m;
            store
                .transaction([a, b], |e| {
                    let x = *e[0].unwrap().value;
                    let y = *e[1].unwrap().value;
                    (
                        [
                            integrated_arena::Change::set(x.wrapping_add(1)),
                            integrated_arena::Change::set(y.wrapping_sub(1)),
                        ],
                        x.wrapping_add(y),
                    )
                })
                .unwrap()
        }),
        "churn" => measure(input, |r| {
            let key = r % m;
            let old = store.remove(&key).unwrap();
            assert!(store.insert(key, old).is_none());
            old
        }),
        "stale-expire" => measure(input, |r| {
            let key = r % m;
            store.insert_until(key, key, Instant::now());
            store.insert_until(key, key, future);
            store.sweep(input.shards).removed as u64
        }),
        "sparse-expire" => measure(input, |r| {
            let key = r % m;
            store.renew(key, Some(Instant::now()));
            let n = store.sweep(input.shards).removed;
            store.insert_until(key, key, future);
            n as u64
        }),
        _ => panic!("unknown workload"),
    };
    assert_eq!(store.resident_len(), input.n);
    result
}
fn baseline(input: &Input) -> serde_json::Value {
    let store = Base::with_hasher_and_shards(input.n, input.shards, Hash::default());
    let future = Instant::now() + Duration::from_secs(3600);
    for key in 0..input.n as u64 {
        if input.work.starts_with("renew") || input.work == "ttl-read" {
            store.insert_until(key, key, future + Duration::from_nanos(key % 17));
        } else {
            store.insert(key, key);
        }
    }
    let keys: Vec<_> = (0..input.n as u64).collect();
    let m = input.n as u64;
    let result = match input.work.as_str() {
        "read" | "ttl-read" => measure(input, |r| store.read(&(r % m), |v| *v.unwrap())),
        "miss" => measure(input, |r| {
            store.read(&(r % m + m), |v| u64::from(v.is_some()))
        }),
        "prepared" => {
            let handles: Vec<_> = keys.iter().map(|k| store.prepare_read(k)).collect();
            measure(input, |r| handles[(r % m) as usize].read(|v| *v.unwrap()))
        }
        "renew-extend" => {
            let mut step = 100u64;
            measure(input, |r| {
                step += 1;
                store.update(r % m, |entry| {
                    (
                        nazo_state::Change::until(
                            *entry.unwrap().value,
                            future + Duration::from_nanos(step),
                        ),
                        1,
                    )
                })
            })
        }
        "renew-late" | "renew-early" => measure(input, |r| {
            let delta = Duration::from_nanos(r % 4096);
            let deadline = if input.work == "renew-late" {
                future + delta
            } else {
                future - delta
            };
            store.update(r % m, |entry| {
                let e = entry.unwrap();
                (nazo_state::Change::until(*e.value, deadline), 1)
            })
        }),
        "tx2" => measure(input, |r| {
            let a = r % m;
            let b = (a + 1) % m;
            store
                .transaction([a, b], |e| {
                    let x = *e[0].unwrap().value;
                    let y = *e[1].unwrap().value;
                    (
                        [
                            nazo_state::Change::set(x.wrapping_add(1)),
                            nazo_state::Change::set(y.wrapping_sub(1)),
                        ],
                        x.wrapping_add(y),
                    )
                })
                .unwrap()
        }),
        "churn" => measure(input, |r| {
            let key = r % m;
            let old = store.remove(&key).unwrap();
            assert!(store.insert(key, old).is_none());
            old
        }),
        "stale-expire" => measure(input, |r| {
            let key = r % m;
            store.insert_until(key, key, Instant::now());
            store.insert_until(key, key, future);
            store.sweep(input.shards).removed as u64
        }),
        "sparse-expire" => measure(input, |r| {
            let key = r % m;
            store.update(key, |e| {
                (
                    nazo_state::Change::until(*e.unwrap().value, Instant::now()),
                    (),
                )
            });
            let n = store.sweep(input.shards).removed;
            store.insert_until(key, key, future);
            n as u64
        }),
        _ => panic!("unknown workload"),
    };
    assert_eq!(store.resident_len(), input.n);
    result
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(args.len() == 7, "kind workload n ops latency shards");
    let input = Input {
        kind: args[1].clone(),
        work: args[2].clone(),
        n: args[3].parse().unwrap(),
        ops: args[4].parse().unwrap(),
        latency: args[5] == "1",
        shards: args[6].parse().unwrap(),
    };
    assert!(input.n >= 2 && input.ops > 0);
    let result = match input.kind.as_str() {
        "boxed-inline" => candidate::<false, false, false, false, 2>(&input),
        "boxed-side" => candidate::<false, false, false, false, 4>(&input),
        "arena-inline" => arena::<2>(&input),
        "arena-side" => arena::<4>(&input),
        "baseline" => baseline(&input),
        _ => panic!("unknown kind"),
    };
    println!(
        "{}",
        json!({"schema":1,"kind":input.kind,"workload":input.work,"keys":input.n,"shards":input.shards,"mode":if input.latency{"every-op closed-loop latency"}else{"throughput"},"result":result,"scope":"exploratory shared guest; scalar native semantic stratum; same deterministic standard hasher","warmup_operations":10000,"operation_unit":if input.work=="churn"{"remove+insert cycle"}else if input.work=="sparse-expire"{"expire+sweep+reinsert cycle"}else if input.work=="stale-expire"{"expire+replace-live+sweep cycle"}else if input.work=="tx2"{"two-key atomic transaction"}else{"one API operation"},"baseline_renew_note":"baseline has no TTL-only API; scalar-copy update control, not a payload-zero-copy comparison"})
    );
}
