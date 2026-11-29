//! Public byte APIs: live renewal, cancel/rearm, and remaining-TTL queries.
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../f7_store.rs"]
mod f7;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

type Key = [u8; 16];
const SHARDS: usize = 256;
const TTL: Duration = Duration::from_secs(3600);
const WARMUP: usize = 8192;
const TRACE_SEED: u64 = 0x61c8_345f_e009_ba3d;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn key(i: usize) -> Key {
    let mut key = [0; 16];
    key[..8].copy_from_slice(&(i as u64).to_le_bytes());
    key[8..].copy_from_slice(&mix(i as u64).to_le_bytes());
    key
}
fn payload(i: usize, size: usize) -> Vec<u8> {
    assert!(size.is_multiple_of(8));
    let mut bytes = vec![0; size];
    for (j, part) in bytes.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        part.copy_from_slice(&mix(i as u64 ^ (j as u64).rotate_left(32)).to_le_bytes());
    }
    bytes
}
fn trace(n: usize, operations: usize) -> Vec<usize> {
    let mut state = TRACE_SEED;
    (0..operations)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as usize % n
        })
        .collect()
}

trait Api: Sized {
    fn new(capacity: usize) -> Self;
    fn put(&self, key: Key, value: Vec<u8>);
    fn expire_for(&self, key: &Key, ttl: Duration) -> bool;
    fn cancel(&self, key: &Key) -> bool;
    fn ttl_ms(&self, key: &Key) -> i64;
    /// Verify exact bytes and a live finite deadline, return remaining whole ms.
    fn verify(&self, key: &Key, expected: &[u8]) -> u64;
    fn residents(&self) -> usize;
    fn drain_events(&self) -> usize;
    fn destroy(self) -> Value;
    #[cfg(test)]
    fn verify_persistent(&self, key: &Key, expected: &[u8]);
    #[cfg(test)]
    fn reclaim_to(&self, target: usize) -> (usize, usize);
}

struct F7(f7::Store<Key, Vec<u8>>);
struct Candidate(nazo_state::Store<Key, Vec<u8>>);
struct Kevy(kevy_embedded::Store);

impl Api for F7 {
    fn new(capacity: usize) -> Self {
        Self(f7::Store::with_shards(capacity, SHARDS))
    }
    fn put(&self, key: Key, value: Vec<u8>) {
        assert!(
            self.0
                .insert_until(key, value, Instant::now() + TTL)
                .is_none()
        );
    }
    #[inline]
    fn expire_for(&self, key: &Key, ttl: Duration) -> bool {
        // The same relative-TTL wrapper cost paid by Candidate is inside timing.
        let deadline = Instant::now() + ttl;
        self.0.update(*key, |entry| match entry {
            Some(entry) => (f7::Change::until(entry.value.clone(), deadline), true),
            None => (f7::Change::Keep, false),
        })
    }
    #[inline]
    fn cancel(&self, key: &Key) -> bool {
        self.0.update(*key, |entry| match entry {
            Some(entry) => (f7::Change::set(entry.value.clone()), true),
            None => (f7::Change::Keep, false),
        })
    }
    #[inline]
    fn ttl_ms(&self, key: &Key) -> i64 {
        self.0.update(*key, |entry| {
            let ttl = entry.map_or(-2, |entry| {
                entry.expires_at.map_or(-1, |deadline| {
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis() as i64
                })
            });
            (f7::Change::Keep, ttl)
        })
    }
    fn verify(&self, key: &Key, expected: &[u8]) -> u64 {
        self.0.update(*key, |entry| {
            let entry = entry.expect("all keys must remain live");
            assert_eq!(entry.value.as_slice(), expected, "native payload changed");
            let deadline = entry.expires_at.expect("all final TTLs must be finite");
            let now = Instant::now();
            assert!(now < deadline, "finite deadline must remain live");
            let remaining = deadline.duration_since(now);
            assert!(remaining <= TTL);
            (f7::Change::Keep, remaining.as_millis() as u64)
        })
    }
    fn residents(&self) -> usize {
        self.0.resident_len()
    }
    fn drain_events(&self) -> usize {
        0
    }
    fn destroy(self) -> Value {
        drop(self);
        json!({"native_payload_drop":"synchronous Store destruction","additional_api_calls":0})
    }
    #[cfg(test)]
    fn verify_persistent(&self, key: &Key, expected: &[u8]) {
        self.0.update(*key, |entry| {
            let entry = entry.expect("cancelled key must remain live");
            assert_eq!(entry.value.as_slice(), expected);
            assert_eq!(entry.expires_at, None);
            (f7::Change::Keep, ())
        });
    }
    #[cfg(test)]
    fn reclaim_to(&self, target: usize) -> (usize, usize) {
        let mut calls = 0;
        while self.residents() != target {
            assert!(calls < 1000, "bounded cleanup did not converge");
            self.0.sweep(SHARDS);
            calls += 1;
        }
        (calls, 0)
    }
}

impl Api for Candidate {
    fn new(capacity: usize) -> Self {
        Self(nazo_state::Store::with_shards(capacity, SHARDS))
    }
    fn put(&self, key: Key, value: Vec<u8>) {
        assert!(
            self.0
                .insert_until(key, value, Instant::now() + TTL)
                .is_none()
        );
    }
    #[inline]
    fn expire_for(&self, key: &Key, ttl: Duration) -> bool {
        self.0.set_expiration(key, Some(Instant::now() + ttl))
    }
    #[inline]
    fn cancel(&self, key: &Key) -> bool {
        self.0.set_expiration(key, None)
    }
    #[inline]
    fn ttl_ms(&self, key: &Key) -> i64 {
        self.0.update(*key, |entry| {
            let ttl = entry.map_or(-2, |entry| {
                entry.expires_at.map_or(-1, |deadline| {
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis() as i64
                })
            });
            (nazo_state::Change::Keep, ttl)
        })
    }
    fn verify(&self, key: &Key, expected: &[u8]) -> u64 {
        self.0.update(*key, |entry| {
            let entry = entry.expect("all keys must remain live");
            assert_eq!(entry.value.as_slice(), expected, "native payload changed");
            let deadline = entry.expires_at.expect("all final TTLs must be finite");
            let now = Instant::now();
            assert!(now < deadline, "finite deadline must remain live");
            let remaining = deadline.duration_since(now);
            assert!(remaining <= TTL);
            (nazo_state::Change::Keep, remaining.as_millis() as u64)
        })
    }
    fn residents(&self) -> usize {
        self.0.resident_len()
    }
    fn drain_events(&self) -> usize {
        0
    }
    fn destroy(self) -> Value {
        drop(self);
        json!({"native_payload_drop":"synchronous Store destruction","additional_api_calls":0})
    }
    #[cfg(test)]
    fn verify_persistent(&self, key: &Key, expected: &[u8]) {
        self.0.update(*key, |entry| {
            let entry = entry.expect("cancelled key must remain live");
            assert_eq!(entry.value.as_slice(), expected);
            assert_eq!(entry.expires_at, None);
            (nazo_state::Change::Keep, ())
        });
    }
    #[cfg(test)]
    fn reclaim_to(&self, target: usize) -> (usize, usize) {
        let mut calls = 0;
        while self.residents() != target {
            assert!(calls < 1000, "bounded cleanup did not converge");
            self.0.sweep(SHARDS);
            calls += 1;
        }
        (calls, 0)
    }
}

impl Api for Kevy {
    fn new(_: usize) -> Self {
        Self(
            kevy_embedded::Store::open(
                kevy_embedded::Config::default()
                    .with_shards(SHARDS)
                    .with_ttl_reaper_manual(),
            )
            .unwrap(),
        )
    }
    fn put(&self, key: Key, value: Vec<u8>) {
        assert!(self.0.set_with_ttl(&key, &value, TTL).unwrap());
    }
    #[inline]
    fn expire_for(&self, key: &Key, ttl: Duration) -> bool {
        self.0.expire(key, ttl).unwrap()
    }
    #[inline]
    fn cancel(&self, key: &Key) -> bool {
        self.0.persist(key).unwrap()
    }
    #[inline]
    fn ttl_ms(&self, key: &Key) -> i64 {
        self.0.ttl_ms(key)
    }
    fn verify(&self, key: &Key, expected: &[u8]) -> u64 {
        self.0
            .get_with(key, |value| {
                assert_eq!(value, Some(expected), "byte payload changed")
            })
            .unwrap();
        let ms = self.0.ttl_ms(key);
        assert!(
            (0..=TTL.as_millis() as i64).contains(&ms),
            "expected live finite TTL"
        );
        ms as u64
    }
    fn residents(&self) -> usize {
        // Despite the wrapper wording, the core implementation returns map.len()
        // without reaping. It measures physical residents, which this oracle needs.
        self.0.dbsize()
    }
    fn drain_events(&self) -> usize {
        let mut drained = 0;
        self.0.for_each_shard(|inner| {
            let keys = inner.take_expired_keys();
            drained += keys.len();
            drop(keys);
        });
        drained
    }
    fn destroy(self) -> Value {
        // Kevy's final Store drop can detach values for asynchronous release.
        // Flush first so this endpoint includes synchronous native payload Drop;
        // empty table metadata may still be released asynchronously afterwards.
        self.0.flushall().unwrap();
        let drained = self.drain_events();
        assert_eq!(drained, 0, "hot TTL campaign must not expire keys");
        drop(self);
        json!({"native_payload_drop":"synchronous public flushall before Store drop",
            "additional_api_calls":2,"drained_events":drained,
            "empty_table_teardown":"may remain asynchronous; immediate RSS/PSS is not complete allocator reclamation"})
    }
    #[cfg(test)]
    fn verify_persistent(&self, key: &Key, expected: &[u8]) {
        self.0
            .get_with(key, |value| assert_eq!(value, Some(expected)))
            .unwrap();
        assert_eq!(self.0.ttl_ms(key), -1);
    }
    #[cfg(test)]
    fn reclaim_to(&self, target: usize) -> (usize, usize) {
        let mut calls = 0;
        while self.residents() != target {
            assert!(calls < 1000, "bounded cleanup did not converge");
            self.0.tick();
            calls += 1;
        }
        (calls, self.drain_events())
    }
}

#[inline]
fn action<A: Api, const CANCEL: bool, const QUERY: bool>(api: &A, key: &Key) -> u64 {
    if QUERY {
        u64::from((1..=TTL.as_millis() as i64).contains(&api.ttl_ms(key)))
    } else if CANCEL {
        u64::from(api.cancel(key)) + u64::from(api.expire_for(key, TTL))
    } else {
        u64::from(api.expire_for(key, TTL))
    }
}
fn cpu_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Initialized writable timespec; includes this entire process's CPU usage.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn memory() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let field = |s: &str, key: &str| -> Option<u64> {
        s.lines().find_map(|line| {
            line.strip_prefix(key)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
    };
    json!({"rss_kib":field(&status,"VmRSS:"),"pss_kib":field(&rollup,"Pss:"),
        "lifetime_rss_peak_kib":field(&status,"VmHWM:")})
}
fn latency(samples: Vec<u64>) -> Value {
    if samples.is_empty() {
        return Value::Null;
    }
    let mut histogram = BTreeMap::new();
    for ns in samples {
        *histogram.entry(ns).or_insert(0usize) += 1;
    }
    let n = histogram.values().sum::<usize>();
    let q = |a: usize, b: usize| {
        let rank = (n * a).div_ceil(b);
        let mut count = 0;
        histogram
            .iter()
            .find_map(|(&ns, &observations)| {
                count += observations;
                (count >= rank).then_some(ns)
            })
            .unwrap()
    };
    json!({"samples":n,"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),
        "p999_ns":(n>=100_000).then(||q(999,1000)),"max_ns":histogram.last_key_value().unwrap().0,
        "histogram":histogram.into_iter().collect::<Vec<_>>(),
        "method":"nearest rank, no timer subtraction; cancel-rearm is a complete two-call action"})
}

fn run<A: Api, const CANCEL: bool, const QUERY: bool>(
    engine: &str,
    n: usize,
    size: usize,
    operations: usize,
    tails: bool,
) {
    let keys: Vec<_> = (0..n).map(key).collect();
    let indices = trace(n, operations + WARMUP);
    let baseline_memory = memory();
    let setup_start = Instant::now();
    let api = A::new(n);
    for (i, &key) in keys.iter().enumerate() {
        api.put(key, payload(i, size));
    }
    let setup_ns = setup_start.elapsed().as_nanos() as u64;
    let calls_per_action = if CANCEL { 2 } else { 1 };
    let mut warmup_valid = 0u64;
    for &i in &indices[..WARMUP] {
        warmup_valid += action::<A, CANCEL, QUERY>(&api, &keys[i]);
    }
    assert_eq!(warmup_valid, WARMUP as u64 * calls_per_action);
    assert_eq!(api.residents(), n);
    let populated_memory = memory();
    let mut samples = Vec::with_capacity(if tails { operations } else { 0 });
    let mut valid_returns = 0u64;
    let cpu_start = cpu_ns();
    let start = Instant::now();
    for &i in &indices[WARMUP..] {
        let stamp = tails.then(Instant::now);
        valid_returns += black_box(action::<A, CANCEL, QUERY>(&api, black_box(&keys[i])));
        if let Some(stamp) = stamp {
            samples.push(stamp.elapsed().as_nanos() as u64);
        }
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    let process_cpu_ns = cpu_ns() - cpu_start;
    let completed_memory = memory();
    assert_eq!(
        valid_returns,
        operations as u64 * calls_per_action,
        "every public return must match the live finite-key trace"
    );
    assert_eq!(api.residents(), n, "physical residents changed");
    let mut min_ttl_ms = u64::MAX;
    let mut max_ttl_ms = 0;
    for (i, key) in keys.iter().enumerate() {
        let ttl = api.verify(key, &payload(i, size));
        min_ttl_ms = min_ttl_ms.min(ttl);
        max_ttl_ms = max_ttl_ms.max(ttl);
    }
    let events = api.drain_events();
    assert_eq!(events, 0, "no expiration should occur within one-hour TTL");
    let drop_start = Instant::now();
    let destruction = api.destroy();
    let destruction_ns = drop_start.elapsed().as_nanos() as u64;
    let post_drop_memory = memory();
    println!(
        "{}",
        json!({"engine":engine,"work":if QUERY{"ttl-query"}else if CANCEL{"cancel-rearm"}else{"renew"},"keys":n,
        "payload_bytes":size,"shards":SHARDS,"threads":1,"operations":operations,
        "phase":if tails{"latency"}else{"throughput"},"warmup_actions":WARMUP,"trace_seed":TRACE_SEED,
        "warmup_api_calls":WARMUP as u64*calls_per_action,"setup_api_calls":n,
        "ttl_seconds":TTL.as_secs(),"api_calls_per_action":calls_per_action,
        "paid_api_calls":operations as u64*calls_per_action,"relative_ttl_calls":if QUERY{0}else{operations},
        "ttl_query_calls":if QUERY{operations}else{0},"valid_returns":valid_returns,
        "caller_instant_now_calls":if engine=="kevy"{0}else{operations},
        "true_returns":if QUERY{0}else{valid_returns},"finite_query_returns":if QUERY{valid_returns}else{0},
        "elapsed_ns":elapsed_ns,"process_cpu_ns":process_cpu_ns,
        "operations_per_second":operations as f64*1e9/elapsed_ns as f64,
        "ns_per_operation":elapsed_ns as f64/operations as f64,
        "cpu_ns_per_operation":process_cpu_ns as f64/operations as f64,"latency":latency(samples),
        "setup_ns":setup_ns,"destruction_ns":destruction_ns,"destruction":destruction,
        "oracle":{"result":"passed","keys_checked":n,"payload_bytes_checked":n*size,
            "all_final_deadlines":"live and finite","all_bool_returns":(!QUERY).then_some("true"),
            "all_query_returns":QUERY.then_some("remaining milliseconds in (0, 3600000]"),
            "minimum_remaining_ttl_ms":min_ttl_ms,"maximum_remaining_ttl_ms":max_ttl_ms,"expired_events":events},
        "memory":{"baseline":baseline_memory,"populated":populated_memory,"completed":completed_memory,"post_drop":post_drop_memory},
        "scope":"single-thread complete public in-memory TTL API; no persistence guarantee compared",
        "latency_unit":"one complete action; cancel-rearm contains two public calls, never divided by two"})
    );
}
fn dispatch<A: Api>(engine: &str, work: &str, n: usize, size: usize, ops: usize, tails: bool) {
    match work {
        "renew" => run::<A, false, false>(engine, n, size, ops, tails),
        "cancel-rearm" => run::<A, true, false>(engine, n, size, ops, tails),
        "ttl-query" => run::<A, false, true>(engine, n, size, ops, tails),
        _ => panic!("work must be renew|cancel-rearm|ttl-query"),
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(
        a.len(),
        7,
        "f7|candidate|kevy renew|cancel-rearm|ttl-query keys payload_bytes ops throughput|latency"
    );
    let n = a[3].parse().unwrap();
    let size = a[4].parse().unwrap();
    let ops = a[5].parse().unwrap();
    assert!(n > 0 && ops > 0 && matches!(size, 64 | 4096));
    let tails = match a[6].as_str() {
        "latency" => true,
        "throughput" => false,
        _ => panic!("invalid phase"),
    };
    match a[1].as_str() {
        "f7" => dispatch::<F7>(&a[1], &a[2], n, size, ops, tails),
        "candidate" => dispatch::<Candidate>(&a[1], &a[2], n, size, ops, tails),
        "kevy" => dispatch::<Kevy>(&a[1], &a[2], n, size, ops, tails),
        _ => panic!("invalid engine"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn live_trace<A: Api>() {
        for size in [64, 4096] {
            let api = A::new(17);
            for i in 0..17 {
                api.put(key(i), payload(i, size));
            }
            for i in 0..17 {
                assert!(api.expire_for(&key(i), Duration::from_secs(60)));
                assert!(api.verify(&key(i), &payload(i, size)) <= 60_000);
                assert!((1..=60_000).contains(&api.ttl_ms(&key(i))));
                assert!(api.expire_for(&key(i), TTL));
                assert!(api.verify(&key(i), &payload(i, size)) > 60_000);
                assert!(api.ttl_ms(&key(i)) > 60_000);
            }
            for i in trace(17, 1000) {
                assert_eq!(action::<A, false, false>(&api, &key(i)), 1);
                assert_eq!(action::<A, true, false>(&api, &key(i)), 2);
                assert_eq!(action::<A, false, true>(&api, &key(i)), 1);
                assert!(api.cancel(&key(i)));
                api.verify_persistent(&key(i), &payload(i, size));
                assert_eq!(api.ttl_ms(&key(i)), -1);
                assert!(api.expire_for(&key(i), TTL));
                api.verify(&key(i), &payload(i, size));
            }
            for i in 0..17 {
                api.verify(&key(i), &payload(i, size));
            }
            assert_eq!(api.residents(), 17);
            assert_eq!(api.drain_events(), 0);
            api.destroy();
        }
    }
    #[test]
    fn all_public_apis_preserve_payload_and_bool_contract() {
        live_trace::<F7>();
        live_trace::<Candidate>();
        live_trace::<Kevy>();
    }
    fn expiry_contract<A: Api>(expected_events: usize) {
        let api = A::new(17);
        for i in 0..17 {
            api.put(key(i), payload(i, 64));
        }
        // No measurement claim: converge to identical physical state, rather
        // than declaring a fixed number of Kevy sampling ticks sufficient.
        for i in 0..5 {
            assert!(api.expire_for(&key(i), Duration::ZERO));
        }
        let (_, events) = api.reclaim_to(12);
        assert_eq!(events, expected_events);
        assert_eq!(api.residents(), 12);
        assert!(!api.expire_for(&key(0), TTL));
        assert!(!api.cancel(&key(0)));
        assert_eq!(api.ttl_ms(&key(0)), -2);
        for i in 5..17 {
            api.verify(&key(i), &payload(i, 64));
        }
        assert_eq!(api.drain_events(), 0);
        api.destroy();
    }
    #[test]
    fn sparse_expiry_reaches_equal_physical_state_and_drains_events() {
        expiry_contract::<F7>(0);
        expiry_contract::<Candidate>(0);
        expiry_contract::<Kevy>(5);
    }
}
