//! Same-ELF whole-path controls; throughput and service-latency passes are separate.
#[allow(dead_code)]
#[path = "../../../42-baseline-round7/baseline_store.rs"]
mod baseline;
#[allow(dead_code)]
#[path = "../../c1_store.rs"]
mod c1;
#[allow(dead_code)]
#[path = "../../f7_store.rs"]
mod f7;

use serde_json::{Value, json};
use std::collections::hash_map::{DefaultHasher, RandomState};
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

type Hash = BuildHasherDefault<DefaultHasher>;
type Key = [u8; 16];
const SEED: u64 = 0x4d59_5df4_d0f3_3173;
const TARGET: u64 = 0x9368_21e5_47ac_19bd;

#[derive(Clone, Debug)]
struct Input {
    mode: String,
    engine: String,
    work: String,
    n: usize,
    shards: usize,
    threads: usize,
    ops: usize,
    latency: bool,
}
impl Input {
    fn parse() -> Self {
        let a: Vec<_> = std::env::args().collect();
        assert_eq!(
            a.len(),
            9,
            "mode engine work keys shards threads ops throughput|latency"
        );
        let input = Self {
            mode: a[1].clone(),
            engine: a[2].clone(),
            work: a[3].clone(),
            n: a[4].parse().unwrap(),
            shards: a[5].parse().unwrap(),
            threads: a[6].parse().unwrap(),
            ops: a[7].parse().unwrap(),
            latency: match a[8].as_str() {
                "latency" => true,
                "throughput" => false,
                _ => panic!("invalid phase"),
            },
        };
        assert!(input.n >= 2 && input.n.is_power_of_two() && input.ops > 0 && input.threads > 0);
        assert!(input.shards.is_power_of_two() && input.shards <= 65536);
        input
    }
}

fn next(r: &mut u64) -> u64 {
    *r ^= *r << 13;
    *r ^= *r >> 7;
    *r ^= *r << 17;
    *r
}
fn trace(n: usize, count: usize, seed: u64) -> Vec<usize> {
    let mut r = seed;
    (0..count)
        .map(|_| next(&mut r) as usize & (n - 1))
        .collect()
}
fn cpu_ns() -> Option<u64> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Writable initialized output; measures all threads of this process.
    (unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } == 0)
        .then(|| t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64)
}
fn memory() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let field = |text: &str, name: &str| -> Option<u64> {
        text.lines().find_map(|l| {
            l.strip_prefix(name)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
    };
    json!({"rss_kib":field(&status,"VmRSS:"),"pss_kib":field(&rollup,"Pss:"),
        "lifetime_rss_peak_kib":field(&status,"VmHWM:")})
}
fn quantiles(mut samples: Vec<u64>) -> Value {
    if samples.is_empty() {
        return Value::Null;
    }
    samples.sort_unstable();
    let n = samples.len();
    let mut histogram: Vec<(u64, u64)> = Vec::new();
    for &sample in &samples {
        if let Some((last, count)) = histogram.last_mut().filter(|x| x.0 == sample) {
            let _ = last;
            *count += 1;
        } else {
            histogram.push((sample, 1));
        }
    }
    let q = |a: usize, b: usize| samples[(n * a).div_ceil(b) - 1];
    json!({"samples":n,"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),
        "p999_ns":(n >= 100_000).then(||q(999,1000)),"max_ns":samples[n-1],
        "histogram":histogram,"method":"nearest rank, no timer subtraction; closed-loop service time, not arrival-queue latency"})
}
fn timed(input: &Input, indices: &[usize], mut action: impl FnMut(usize) -> u64) -> Value {
    let mut samples = Vec::with_capacity(if input.latency { indices.len() } else { 0 });
    let before = memory();
    let cpu_before = cpu_ns();
    let start = Instant::now();
    let mut checksum = 0u64;
    for &k in indices {
        let stamp = input.latency.then(Instant::now);
        checksum = checksum.wrapping_add(black_box(action(k)));
        if let Some(stamp) = stamp {
            samples.push(stamp.elapsed().as_nanos() as u64);
        }
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    let process_cpu_ns = cpu_before.zip(cpu_ns()).map(|(a, b)| b - a);
    let after = memory();
    json!({"operations":indices.len(),"elapsed_ns":elapsed_ns,"operations_per_second":indices.len() as f64*1e9/elapsed_ns as f64,
        "ns_per_operation":elapsed_ns as f64/indices.len() as f64,"process_cpu_ns":process_cpu_ns,
        "cpu_ns_per_operation":process_cpu_ns.map(|v|v as f64/indices.len() as f64),
        "checksum":checksum,"before":before,"after":after,"latency":quantiles(samples)})
}

trait Native<V>: Sized {
    fn new(capacity: usize, shards: usize) -> Self;
    fn put(&self, key: u64, value: V, deadline: Option<Instant>) -> Option<V>;
    fn take(&self, key: u64) -> Option<V>;
    fn with<R>(&self, key: u64, f: impl FnOnce(Option<&V>) -> R) -> R;
    fn sweep_all(&self, shards: usize) -> (usize, usize);
    fn len(&self) -> usize;
    fn deadline(&self, key: u64) -> Option<Option<Instant>>;
}
trait Scalar: Native<u64> {
    fn renew(&self, key: u64, deadline: Instant);
    fn pair(&self, first: u64, second: u64) -> u64;
    fn pair_ttl(&self, first: u64, second: u64) -> u64;
    fn group_read<const N: usize>(&self, first: u64) -> u64;
    fn move_pair(&self, first: u64, second: u64) -> u64;
}
macro_rules! native {
    ($module:ident) => {
        impl<V> Native<V> for $module::Store<u64, V, Hash> {
            fn new(capacity: usize, shards: usize) -> Self {
                Self::with_hasher_and_shards(capacity, shards, Hash::default())
            }
            #[inline]
            fn put(&self, key: u64, value: V, deadline: Option<Instant>) -> Option<V> {
                match deadline {
                    Some(d) => self.insert_until(key, value, d),
                    None => self.insert(key, value),
                }
            }
            #[inline]
            fn take(&self, key: u64) -> Option<V> {
                self.remove(&key)
            }
            #[inline]
            fn with<R>(&self, key: u64, f: impl FnOnce(Option<&V>) -> R) -> R {
                self.read(&key, f)
            }
            fn sweep_all(&self, shards: usize) -> (usize, usize) {
                let s = self.sweep(shards);
                (s.removed, s.examined)
            }
            fn len(&self) -> usize {
                self.resident_len()
            }
            fn deadline(&self, key: u64) -> Option<Option<Instant>> {
                self.update(key, |entry| {
                    ($module::Change::Keep, entry.map(|e| e.expires_at))
                })
            }
        }
        impl Scalar for $module::Store<u64, u64, Hash> {
            #[inline]
            fn renew(&self, key: u64, deadline: Instant) {
                self.update(key, |v| {
                    ($module::Change::until(*v.unwrap().value, deadline), ())
                });
            }
            #[inline]
            fn pair(&self, first: u64, second: u64) -> u64 {
                self.transaction([first, second], |v| {
                    let a = v[0].unwrap().value.wrapping_add(1);
                    let b = v[1].unwrap().value.wrapping_sub(1);
                    (
                        [$module::Change::set(a), $module::Change::set(b)],
                        a.wrapping_add(b),
                    )
                })
                .unwrap()
            }
            #[inline]
            fn group_read<const N: usize>(&self, first: u64) -> u64 {
                let first = first & !(N as u64 - 1);
                self.transaction(std::array::from_fn(|i| first + i as u64), |v| {
                    (
                        std::array::from_fn::<_, N, _>(|_| $module::Change::Keep),
                        v.iter()
                            .fold(0u64, |sum, e| sum.wrapping_add(*e.unwrap().value)),
                    )
                })
                .unwrap()
            }
            #[inline]
            fn pair_ttl(&self, first: u64, second: u64) -> u64 {
                self.transaction([first, second], |v| {
                    let a = v[0].unwrap().value.wrapping_add(1);
                    let b = v[1].unwrap().value.wrapping_sub(1);
                    (
                        [
                            $module::Change::Put {
                                value: a,
                                expires_at: v[0].unwrap().expires_at,
                            },
                            $module::Change::Put {
                                value: b,
                                expires_at: v[1].unwrap().expires_at,
                            },
                        ],
                        a.wrapping_add(b),
                    )
                })
                .unwrap()
            }
            #[inline]
            fn move_pair(&self, first: u64, second: u64) -> u64 {
                self.transaction([first, second], |v| match (v[0], v[1]) {
                    (Some(a), None) => (
                        [$module::Change::Delete, $module::Change::set(*a.value)],
                        *a.value,
                    ),
                    (None, Some(b)) => (
                        [$module::Change::set(*b.value), $module::Change::Delete],
                        *b.value,
                    ),
                    _ => panic!("invalid pair occupancy"),
                })
                .unwrap()
            }
        }
    };
}
native!(baseline);
native!(f7);
native!(c1);
native!(nazo_state);

fn native_run<S: Scalar>(input: &Input) -> Value {
    match input.work.as_str() {
        "read" => native_case::<S, 0>(input),
        "miss" => native_case::<S, 1>(input),
        "ttl-read" => native_case::<S, 2>(input),
        "overwrite" => native_case::<S, 3>(input),
        "churn" => native_case::<S, 4>(input),
        "tx2" => native_case::<S, 5>(input),
        "tx-churn" => native_case::<S, 6>(input),
        "renew" => native_case::<S, 7>(input),
        "sparse-expire" => native_case::<S, 8>(input),
        "dense-expire" => native_case::<S, 9>(input),
        "no-ttl-sweep" => native_case::<S, 11>(input),
        "zero-sweep" => native_case::<S, 12>(input),
        "ttl-tx2" => native_case::<S, 13>(input),
        "mixed-ttl-tx2" => native_case::<S, 14>(input),
        "tx8-read" => native_case::<S, 15>(input),
        "tx32-read" => native_case::<S, 16>(input),
        "ttl-tx32-read" => native_case::<S, 17>(input),
        "no-due-sweep" => native_case::<S, 10>(input),
        _ => panic!("invalid native workload"),
    }
}
fn native_case<S: Scalar, const W: u8>(input: &Input) -> Value {
    assert_eq!(input.threads, 1);
    let empty = memory();
    let store = S::new(input.n, input.shards);
    let future = Instant::now() + Duration::from_secs(3600);
    let past = Instant::now() - Duration::from_secs(1);
    let has_ttl = matches!(W, 2 | 7 | 8 | 9 | 10 | 13 | 14 | 17);
    for k in 0..input.n {
        if W != 6 || k.is_multiple_of(2) {
            store.put(
                k as u64,
                k as u64 + 1,
                (has_ttl && (W != 14 || k.is_multiple_of(2)))
                    .then_some(future + Duration::from_nanos(k as u64)),
            );
        }
    }
    let populated = memory();
    let warm_n = if W == 9 { 1 } else { 1000.min(input.ops) };
    let warm = trace(input.n, warm_n, SEED ^ 13);
    let measured = trace(input.n, input.ops, SEED);
    let mut examined = 0u64;
    let mut renew_sequence = 0u64;
    let mut action = |k: usize| -> u64 {
        let key = k as u64;
        match W {
            0 | 2 => store.with(key, |v| *v.unwrap()),
            1 => {
                assert!(store.with(key + input.n as u64, |v| v.is_none()));
                0
            }
            3 => {
                drop_scalar(store.put(key, key ^ TARGET, None));
                key ^ TARGET
            }
            4 => {
                let v = store.take(key).unwrap();
                assert!(store.put(key, v, None).is_none());
                v
            }
            5 => store.pair(key, key ^ 1),
            13 | 14 => store.pair_ttl(key, key ^ 1),
            15 => store.group_read::<8>(key),
            16 | 17 => store.group_read::<32>(key),
            6 => store.move_pair(key & !1, (key & !1) + 1),
            7 => {
                renew_sequence += 1;
                store.renew(key, future + Duration::from_nanos(renew_sequence));
                key + 1
            }
            8 => {
                store.renew(key, past);
                let (removed, seen) = store.sweep_all(input.shards);
                assert_eq!(removed, 1);
                examined += seen as u64;
                assert!(
                    store
                        .put(key, key + 1, Some(future + Duration::from_nanos(key)))
                        .is_none()
                );
                key + 1
            }
            9 => {
                for k in 0..input.n as u64 {
                    store.renew(k, past);
                }
                let (removed, seen) = store.sweep_all(input.shards);
                assert_eq!(removed, input.n);
                examined += seen as u64;
                for k in 0..input.n as u64 {
                    assert!(
                        store
                            .put(k, k + 1, Some(future + Duration::from_nanos(k)))
                            .is_none()
                    );
                }
                removed as u64
            }
            10..=12 => {
                let (removed, seen) = store.sweep_all(if W == 12 { 0 } else { input.shards });
                assert_eq!(removed, 0);
                examined += seen as u64;
                0
            }
            _ => panic!("invalid native workload"),
        }
    };
    for &k in &warm {
        black_box(action(k));
    }
    let measured_result = timed(input, &measured, &mut action);
    drop(action);
    // Independent model uses the complete key trace, not an aggregate sum only.
    let mut expected: Vec<Option<u64>> = (0..input.n)
        .map(|k| (W != 6 || k.is_multiple_of(2)).then_some(k as u64 + 1))
        .collect();
    let mut expected_deadlines: Vec<Option<Instant>> = (0..input.n)
        .map(|k| {
            (has_ttl && (W != 14 || k.is_multiple_of(2)))
                .then_some(future + Duration::from_nanos(k as u64))
        })
        .collect();
    let mut expected_renew_sequence = 0u64;
    let mut expected_checksum = 0u64;
    for (phase, indices) in [(false, &warm), (true, &measured)] {
        for &k in indices {
            let out = match W {
                15..=17 => {
                    let width = if W == 15 { 8 } else { 32 };
                    let first = k & !(width - 1);
                    expected[first..first + width]
                        .iter()
                        .fold(0u64, |sum, v| sum.wrapping_add(v.unwrap()))
                }
                7 => {
                    expected_renew_sequence += 1;
                    expected_deadlines[k] =
                        Some(future + Duration::from_nanos(expected_renew_sequence));
                    expected[k].unwrap()
                }
                1 | 10..=12 => 0,
                3 => {
                    expected[k] = Some(k as u64 ^ TARGET);
                    k as u64 ^ TARGET
                }
                5 | 13 | 14 => {
                    expected[k] = Some(expected[k].unwrap().wrapping_add(1));
                    expected[k ^ 1] = Some(expected[k ^ 1].unwrap().wrapping_sub(1));
                    expected[k].unwrap().wrapping_add(expected[k ^ 1].unwrap())
                }
                6 => {
                    let a = k & !1;
                    let v = expected[a].or(expected[a + 1]).unwrap();
                    expected.swap(a, a + 1);
                    v
                }
                9 => input.n as u64,
                _ => expected[k].unwrap(),
            };
            if phase {
                expected_checksum = expected_checksum.wrapping_add(out);
            }
        }
    }
    assert_eq!(
        measured_result["checksum"].as_u64().unwrap(),
        expected_checksum
    );
    let mut verified = 0;
    for (k, value) in expected.iter().enumerate() {
        store.with(k as u64, |actual| assert_eq!(actual.copied(), *value));
        assert_eq!(
            store.deadline(k as u64),
            value.map(|_| expected_deadlines[k])
        );
        verified += 1;
    }
    assert_eq!(store.len(), expected.iter().filter(|v| v.is_some()).count());
    let verified_residents = store.len();
    drop(store);
    json!({"measurement":measured_result,"warmup_operations":warm_n,"verified_keys":verified,
        "verified_residents":verified_residents,"expected_checksum":expected_checksum,
        "examined_including_warmup":examined,"memory_empty":empty,"memory_populated":populated,"memory_after_store_drop":memory(),
        "contract":"native u64 values; current-key exact TTL; complete shard sweep; scalar-copy renewal; full declared-key transactions",
        "unit":if W==9{"full rearm/sweep/reinsert batch"}else{"complete operation"}})
}
#[inline]
fn drop_scalar(value: Option<u64>) {
    black_box(value);
}

trait Bytes: Sync + Sized {
    fn new(shards: usize) -> Self;
    fn put(&self, key: &Key, value: &[u8], ttl: bool);
    fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R;
    fn len(&self) -> usize;
}
macro_rules! bytes {
    ($module:ident) => {
        impl Bytes for $module::Store<Key, Vec<u8>, RandomState> {
            fn new(shards: usize) -> Self {
                Self::with_shards(0, shards)
            }
            #[inline]
            fn put(&self, key: &Key, value: &[u8], ttl: bool) {
                if ttl {
                    self.insert_until(
                        *key,
                        value.to_vec(),
                        Instant::now() + Duration::from_secs(3600),
                    );
                } else {
                    self.insert(*key, value.to_vec());
                }
            }
            #[inline]
            fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
                self.read(key, |v| f(v.map(Vec::as_slice)))
            }
            fn len(&self) -> usize {
                self.resident_len()
            }
        }
    };
}
bytes!(baseline);
bytes!(f7);
bytes!(c1);
bytes!(nazo_state);
struct Kevy(kevy_embedded::Store);
impl Bytes for Kevy {
    fn new(shards: usize) -> Self {
        Self(
            kevy_embedded::Store::open(
                kevy_embedded::Config::default()
                    .with_shards(shards)
                    .with_ttl_reaper_manual(),
            )
            .unwrap(),
        )
    }
    #[inline]
    fn put(&self, key: &Key, value: &[u8], ttl: bool) {
        if ttl {
            self.0
                .set_with_ttl(key, value, Duration::from_secs(3600))
                .unwrap();
        } else {
            self.0.set(key, value).unwrap();
        }
    }
    #[inline]
    fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.0.get_with(key, f).unwrap()
    }
    fn len(&self) -> usize {
        self.0.dbsize()
    }
}
fn key(index: usize) -> Key {
    let mut k = [0u8; 16];
    k[..8].copy_from_slice(&(index as u64).to_le_bytes());
    k[8..].copy_from_slice(&(index as u64 ^ 0x43da_a0e5_f910_d25b).to_le_bytes());
    k
}
fn payload(index: usize, changed: bool) -> [u8; 64] {
    let mut p = std::array::from_fn(|i| (index.wrapping_mul(131).wrapping_add(i * 17)) as u8);
    p[2..10].copy_from_slice(&(index as u64).to_le_bytes());
    if !changed {
        p[1] ^= 0x80;
    }
    p
}
#[inline]
fn inspect(p: &[u8]) -> u64 {
    p.len() as u64 + p[0] as u64 + p[p.len() - 1] as u64
}
#[inline]
fn inspect_key(p: &[u8], expected: usize) -> u64 {
    assert_eq!(
        u64::from_le_bytes(p[2..10].try_into().unwrap()),
        expected as u64
    );
    inspect(p)
}
fn bytes_run<S: Bytes>(input: &Input) -> Value {
    match input.work.as_str() {
        "read" => bytes_case::<S, 0>(input),
        "miss" => bytes_case::<S, 1>(input),
        "write" => bytes_case::<S, 2>(input),
        "mixed50" => bytes_case::<S, 3>(input),
        "ttl-read" => bytes_case::<S, 4>(input),
        _ => panic!("invalid bytes workload"),
    }
}
fn bytes_case<S: Bytes, const W: u8>(input: &Input) -> Value {
    let empty = memory();
    let keys: Vec<_> = (0..input.n * 2).map(key).collect();
    let targets: Vec<_> = (0..input.n).map(|i| payload(i, true)).collect();
    let store = S::new(input.shards);
    for (i, k) in keys[..input.n].iter().enumerate() {
        store.put(k, &payload(i, false), W == 4);
    }
    let populated = memory();
    let traces: Vec<_> = (0..input.threads)
        .map(|t| {
            trace(
                input.n,
                input.ops,
                SEED.wrapping_add(t as u64 * 0x9e37_79b9),
            )
        })
        .collect();
    // Warmup never mutates data, so the independent final-state model is exact.
    for indices in &traces {
        for &i in indices.iter().take(1000) {
            black_box(store.with(&keys[i], |v| inspect_key(v.unwrap(), i)));
        }
    }
    let ready = Barrier::new(input.threads + 1);
    let go = Barrier::new(input.threads + 1);
    let done = Barrier::new(input.threads + 1);
    let origin = OnceLock::new();
    let before = memory();
    let (wall_ns, process_cpu_ns, workers) = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (worker, indices) in traces.iter().enumerate() {
            let store = &store;
            let keys = &keys;
            let targets = &targets;
            let ready = &ready;
            let go = &go;
            let done = &done;
            let origin = &origin;
            handles.push(scope.spawn(move || {
                let mut samples = Vec::with_capacity(if input.latency { input.ops } else { 0 });
                let mut checksum = 0u64;
                let mut writes = 0usize;
                let mut reads = 0usize;
                ready.wait();
                go.wait();
                for (step, &i) in indices.iter().enumerate() {
                    let stamp = input.latency.then(Instant::now);
                    if W == 2 || (W == 3 && step.is_multiple_of(2)) {
                        store.put(&keys[i], &targets[i], false);
                        writes += 1;
                    } else if W == 1 {
                        assert!(store.with(&keys[i + input.n], |v| v.is_none()));
                        reads += 1;
                    } else {
                        checksum = checksum.wrapping_add(black_box(
                            store.with(&keys[i], |v| inspect_key(v.unwrap(), i)),
                        ));
                        reads += 1;
                    }
                    if let Some(stamp) = stamp {
                        samples.push(stamp.elapsed().as_nanos() as u64);
                    }
                }
                let end = Instant::now();
                let elapsed = end.duration_since(*origin.get().unwrap()).as_nanos() as u64;
                done.wait();
                (worker, elapsed, checksum, reads, writes, samples)
            }));
        }
        ready.wait();
        let cpu_start = cpu_ns();
        origin.set(Instant::now()).unwrap();
        go.wait();
        done.wait();
        let elapsed = origin.get().unwrap().elapsed().as_nanos() as u64;
        let cpu = cpu_start.zip(cpu_ns()).map(|(a, b)| b - a);
        (
            elapsed,
            cpu,
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>(),
        )
    });
    let after = memory();
    let mut expected_written = vec![false; input.n];
    let mut all_samples = Vec::new();
    let mut worker_results = Vec::new();
    for (worker, elapsed, checksum, reads, writes, samples) in workers {
        let mut expected_checksum = 0u64;
        let mut expected_reads = 0usize;
        let mut expected_writes = 0usize;
        for (step, &i) in traces[worker].iter().enumerate() {
            if W == 2 || (W == 3 && step.is_multiple_of(2)) {
                expected_written[i] = true;
                expected_writes += 1;
            } else {
                expected_reads += 1;
                if W != 1 {
                    expected_checksum = expected_checksum.wrapping_add(inspect(&targets[i]));
                }
            }
        }
        assert_eq!(
            (checksum, reads, writes),
            (expected_checksum, expected_reads, expected_writes)
        );
        worker_results.push(json!({"worker":worker,"elapsed_ns":elapsed,"checksum":checksum,"reads":reads,"writes":writes,"latency":quantiles(samples.clone())}));
        all_samples.extend(samples);
    }
    for (i, k) in keys[..input.n].iter().enumerate() {
        let expected = payload(i, expected_written[i]);
        store.with(k, |actual| assert_eq!(actual, Some(expected.as_slice())));
    }
    assert_eq!(store.len(), input.n);
    let operations = input.ops * input.threads;
    let result = json!({"operations":operations,"elapsed_ns":wall_ns,"ns_per_operation":wall_ns as f64/operations as f64,
        "operations_per_second":operations as f64*1e9/wall_ns as f64,"process_cpu_ns":process_cpu_ns,
        "cpu_ns_per_operation":process_cpu_ns.map(|v|v as f64/operations as f64),"before":before,"after":after,
        "latency":quantiles(all_samples),"workers":worker_results});
    drop(store);
    json!({"measurement":result,"verified_keys":input.n,"verified_payload_bytes":input.n*64,
        "changed_keys":expected_written.iter().filter(|v|**v).count(),"memory_empty":empty,"memory_populated":populated,
        "memory_after_store_drop":memory(),"hashing":"each implementation's public randomly keyed/default hash; not a single-instruction causal comparison",
        "contract":"16B keys,64B bytes; callback borrow or copying overwrite; live TTL only; no native ownership/transaction/persistence equivalence claimed",
        "unit":"complete byte operation"})
}

static CREATED: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);
trait Life: Sized {
    fn make(id: u64) -> Self;
    fn id(&self) -> u64;
    fn check(&self);
}
struct ScalarValue {
    id: u64,
    value: u64,
}
struct OwnedValue {
    id: u64,
    value: Vec<u8>,
}
struct InlineValue {
    id: u64,
    value: [u8; 4096],
}
macro_rules! counted_drop {
    ($name:ident) => {
        impl Drop for $name {
            fn drop(&mut self) {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    };
}
counted_drop!(ScalarValue);
counted_drop!(OwnedValue);
counted_drop!(InlineValue);
impl Life for ScalarValue {
    fn make(id: u64) -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            value: id ^ TARGET,
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        assert_eq!(self.value, self.id ^ TARGET);
    }
}
impl Life for OwnedValue {
    fn make(id: u64) -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            value: payload(id as usize, true).to_vec(),
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        assert_eq!(self.value, payload(self.id as usize, true));
    }
}
impl Life for InlineValue {
    fn make(id: u64) -> Self {
        CREATED.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            value: std::array::from_fn(|i| (id as usize * 131 + i * 17) as u8),
        }
    }
    fn id(&self) -> u64 {
        self.id
    }
    fn check(&self) {
        for (i, b) in self.value.iter().enumerate() {
            assert_eq!(*b, (self.id as usize * 131 + i * 17) as u8);
        }
    }
}
fn life_phase(name: &str, count: usize, action: impl FnOnce()) -> Value {
    let cpu_before = cpu_ns();
    let start = Instant::now();
    action();
    let elapsed = start.elapsed().as_nanos() as u64;
    let cpu = cpu_before.zip(cpu_ns()).map(|(a, b)| b - a);
    json!({"phase":name,"objects":count,"elapsed_ns":elapsed,"process_cpu_ns":cpu,"memory":memory()})
}
fn lifecycle<S: Native<V>, V: Life>(input: &Input) -> Value {
    assert!(!input.latency && input.threads == 1);
    let empty = memory();
    let store = S::new(0, input.shards);
    let constructed = memory();
    let mut stages = Vec::new();
    stages.push(life_phase("insert_n", input.n, || {
        for i in 0..input.n as u64 {
            assert!(store.put(i, V::make(i), None).is_none());
        }
    }));
    stages.push(life_phase("grow_n_to_2n", input.n, || {
        for i in input.n as u64..input.n as u64 * 2 {
            assert!(store.put(i, V::make(i), None).is_none());
        }
    }));
    for i in 0..input.n as u64 * 2 {
        store.with(i, |v| {
            let v = v.unwrap();
            assert_eq!(v.id(), i);
            v.check();
        });
    }
    assert_eq!(CREATED.load(Ordering::Relaxed), input.n * 2);
    assert_eq!(DROPPED.load(Ordering::Relaxed), 0);
    stages.push(life_phase("remove_and_drop_2n", input.n * 2, || {
        for i in 0..input.n as u64 * 2 {
            let v = store.take(i).unwrap();
            assert_eq!(v.id(), i);
            drop(v);
        }
    }));
    assert_eq!(store.len(), 0);
    assert_eq!(DROPPED.load(Ordering::Relaxed), input.n * 2);
    stages.push(life_phase("drop_empty_store", 0, || drop(store)));
    json!({"stages":stages,"created":CREATED.load(Ordering::Relaxed),"dropped":DROPPED.load(Ordering::Relaxed),
        "memory_empty":empty,"memory_constructed":constructed,"memory_after_store_drop":memory(),"verified_values":input.n*2,
        "contract":"non-Clone identity-bearing native object; all inserted payload bytes validated outside timing; owned removal plus actual Drop timed",
        "unit":"full lifecycle stage; no quantiles claimed from a handful of batches"})
}
macro_rules! dispatch_life {
    ($input:ident,$module:ident) => {
        match $input.work.as_str() {
            "scalar" => lifecycle::<$module::Store<u64, ScalarValue, Hash>, ScalarValue>(&$input),
            "owned64" => lifecycle::<$module::Store<u64, OwnedValue, Hash>, OwnedValue>(&$input),
            "inline4096" => {
                lifecycle::<$module::Store<u64, InlineValue, Hash>, InlineValue>(&$input)
            }
            _ => panic!("invalid lifecycle shape"),
        }
    };
}
fn main() {
    let input = Input::parse();
    let result = match (input.mode.as_str(), input.engine.as_str()) {
        ("native", "baseline") => native_run::<baseline::Store<u64, u64, Hash>>(&input),
        ("native", "f7") => native_run::<f7::Store<u64, u64, Hash>>(&input),
        ("native", "c1") => native_run::<c1::Store<u64, u64, Hash>>(&input),
        ("native", "candidate") => native_run::<nazo_state::Store<u64, u64, Hash>>(&input),
        ("payload", "baseline") => payload_run::<baseline::Store<u64, Vec<u8>, Hash>>(&input),
        ("payload", "f7") => payload_run::<f7::Store<u64, Vec<u8>, Hash>>(&input),
        ("payload", "c1") => payload_run::<c1::Store<u64, Vec<u8>, Hash>>(&input),
        ("payload", "candidate") => payload_run::<nazo_state::Store<u64, Vec<u8>, Hash>>(&input),
        ("bytes", "baseline") => bytes_run::<baseline::Store<Key, Vec<u8>>>(&input),
        ("bytes", "f7") => bytes_run::<f7::Store<Key, Vec<u8>>>(&input),
        ("bytes", "c1") => bytes_run::<c1::Store<Key, Vec<u8>>>(&input),
        ("bytes", "candidate") => bytes_run::<nazo_state::Store<Key, Vec<u8>>>(&input),
        ("bytes", "kevy") => bytes_run::<Kevy>(&input),
        ("life", "baseline") => dispatch_life!(input, baseline),
        ("life", "f7") => dispatch_life!(input, f7),
        ("life", "c1") => dispatch_life!(input, c1),
        ("life", "candidate") => dispatch_life!(input, nazo_state),
        _ => panic!("unsupported mode/engine combination"),
    };
    println!(
        "{}",
        json!({"schema":1,"mode":input.mode,"engine":input.engine,"workload":input.work,"keys":input.n,
        "shards":input.shards,"threads":input.threads,"ops_per_worker":input.ops,
        "phase":if input.latency{"latency"}else{"throughput"},"trace_seed":SEED,"result":result})
    );
}

trait Payload: Native<Vec<u8>> {
    fn expiration(&self, key: u64, deadline: Option<Instant>) -> bool;
}
macro_rules! rebuilding_payload {
    ($module:ident) => {
        impl Payload for $module::Store<u64, Vec<u8>, Hash> {
            fn expiration(&self, key: u64, deadline: Option<Instant>) -> bool {
                self.update(key, |entry| match entry {
                    Some(entry) => (
                        $module::Change::Put {
                            value: entry.value.clone(),
                            expires_at: deadline,
                        },
                        true,
                    ),
                    None => ($module::Change::Keep, false),
                })
            }
        }
    };
}
rebuilding_payload!(baseline);
rebuilding_payload!(f7);
impl Payload for nazo_state::Store<u64, Vec<u8>, Hash> {
    fn expiration(&self, key: u64, deadline: Option<Instant>) -> bool {
        self.set_expiration(&key, deadline)
    }
}
impl Payload for c1::Store<u64, Vec<u8>, Hash> {
    fn expiration(&self, key: u64, deadline: Option<Instant>) -> bool {
        self.set_expiration(&key, deadline)
    }
}
fn large_payload(key: u64, size: usize) -> Vec<u8> {
    let mut value: Vec<u8> = (0..size)
        .map(|i| (key.wrapping_mul(131).wrapping_add(i as u64 * 17)) as u8)
        .collect();
    value[..8].copy_from_slice(&key.to_le_bytes());
    value
}
fn payload_run<S: Payload>(input: &Input) -> Value {
    assert_eq!(input.threads, 1);
    let (size, cancel) = match input.work.as_str() {
        "renew64" => (64, false),
        "renew4096" => (4096, false),
        "cancel-rearm4096" => (4096, true),
        _ => panic!("invalid payload workload"),
    };
    let empty = memory();
    let store = S::new(input.n, input.shards);
    let future = Instant::now() + Duration::from_secs(3600);
    for k in 0..input.n as u64 {
        store.put(k, large_payload(k, size), Some(future));
    }
    let populated = memory();
    let warm = trace(input.n, 1000, SEED ^ 13);
    let measured = trace(input.n, input.ops, SEED);
    let mut action = |k: usize| -> u64 {
        let key = k as u64;
        if cancel {
            assert!(store.expiration(key, None));
        }
        assert!(store.expiration(key, Some(future + Duration::from_nanos(key))));
        key + 1
    };
    for &k in &warm {
        black_box(action(k));
    }
    let result = timed(input, &measured, &mut action);
    let checksum = measured
        .iter()
        .fold(0u64, |s, &k| s.wrapping_add(k as u64 + 1));
    assert_eq!(result["checksum"].as_u64().unwrap(), checksum);
    let mut touched = vec![false; input.n];
    for &k in warm.iter().chain(&measured) {
        touched[k] = true;
    }
    for k in 0..input.n as u64 {
        store.with(k, |actual| {
            assert_eq!(actual, Some(&large_payload(k, size)))
        });
        assert_eq!(
            store.deadline(k),
            Some(Some(if touched[k as usize] {
                future + Duration::from_nanos(k)
            } else {
                future
            }))
        );
    }
    assert_eq!(store.len(), input.n);
    drop(store);
    json!({"measurement":result,"verified_keys":input.n,"verified_payload_bytes":input.n*size,
        "memory_empty":empty,"memory_populated":populated,"memory_after_store_drop":memory(),
        "warmup_operations":warm.len(),"api_calls_per_operation":if cancel{2}else{1},
        "contract":"identical live byte contents and deadline; baseline/F7 reconstruct Vec via existing atomic update API, candidate changes native metadata; API work elimination, not an index-algorithm comparison",
        "unit":if cancel{"complete cancel+rearm cycle"}else{"complete renewal"}})
}
