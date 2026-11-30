//! Whole public Store paths, inherited from the fixed P8 normal harness.
//! Added ordinary point-read/transaction-write controls; byte and native contracts
//! remain distinct. Counts are public calls, including all old-value destruction.
#![recursion_limit = "256"]
#[cfg(feature = "phases")]
mod phases;

use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::Instant;

type Hash = BuildHasherDefault<DefaultHasher>;
type Key = [u8; 16];
static ALLOWED_CPUS: OnceLock<Vec<usize>> = OnceLock::new();

#[cfg(feature = "census")]
mod census {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub static CREATED: AtomicU64 = AtomicU64::new(0);
    pub static DROPPED: AtomicU64 = AtomicU64::new(0);
    pub fn birth() {
        CREATED.fetch_add(1, Ordering::Relaxed);
    }
    pub fn death() {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
    pub fn counts() -> (u64, u64) {
        (
            CREATED.load(Ordering::Relaxed),
            DROPPED.load(Ordering::Relaxed),
        )
    }
}
#[inline]
fn birth() {
    #[cfg(feature = "census")]
    census::birth();
}

trait Payload: Send + Sync {
    fn new(version: u64, bytes: usize) -> Self;
    fn version(&self) -> u64;
    fn sample(&self, probe: usize) -> u64;
    fn validate(&self, version: u64, bytes: usize);
}
struct NativeVec {
    version: u64,
    bytes: Vec<u8>,
}
impl Payload for NativeVec {
    #[inline]
    fn new(version: u64, bytes: usize) -> Self {
        birth();
        Self {
            version,
            bytes: vec![(version as u8) | 1; bytes],
        }
    }
    #[inline]
    fn version(&self) -> u64 {
        self.version
    }
    #[inline]
    fn sample(&self, probe: usize) -> u64 {
        let byte = self.bytes[probe & (self.bytes.len() - 1)];
        assert_eq!(byte, (self.version as u8) | 1);
        self.version.wrapping_add(u64::from(byte))
    }
    fn validate(&self, version: u64, bytes: usize) {
        assert_eq!(self.version, version);
        assert_eq!(self.bytes.len(), bytes);
        assert!(self.bytes.iter().all(|b| *b == (version as u8) | 1));
    }
}
struct NativeInline {
    version: u64,
    bytes: [u8; 4096],
}
impl Payload for NativeInline {
    #[inline]
    fn new(version: u64, bytes: usize) -> Self {
        assert_eq!(bytes, 4096);
        birth();
        Self {
            version,
            bytes: [(version as u8) | 1; 4096],
        }
    }
    #[inline]
    fn version(&self) -> u64 {
        self.version
    }
    #[inline]
    fn sample(&self, probe: usize) -> u64 {
        let byte = self.bytes[probe & 4095];
        assert_eq!(byte, (self.version as u8) | 1);
        self.version.wrapping_add(u64::from(byte))
    }
    fn validate(&self, version: u64, bytes: usize) {
        assert_eq!(self.version, version);
        assert_eq!(bytes, 4096);
        assert!(self.bytes.iter().all(|b| *b == (version as u8) | 1));
    }
}
struct NativeScalar {
    version: u64,
}
impl Payload for NativeScalar {
    #[inline]
    fn new(version: u64, _: usize) -> Self {
        birth();
        Self { version }
    }
    #[inline]
    fn version(&self) -> u64 {
        self.version
    }
    #[inline]
    fn sample(&self, _: usize) -> u64 {
        self.version
    }
    fn validate(&self, version: u64, _: usize) {
        assert_eq!(self.version, version);
    }
}
#[cfg(feature = "census")]
impl Drop for NativeVec {
    fn drop(&mut self) {
        census::death();
    }
}
#[cfg(feature = "census")]
impl Drop for NativeInline {
    fn drop(&mut self) {
        census::death();
    }
}
#[cfg(feature = "census")]
impl Drop for NativeScalar {
    fn drop(&mut self) {
        census::death();
    }
}

trait Native<V: Payload>: Send + Sync + Sized {
    fn new(n: usize, shards: usize) -> Self;
    fn insert(&self, key: u64, value: V);
    fn point(&self, key: u64, probe: usize) -> u64;
    fn update(&self, key: u64, bytes: usize) -> u64;
    fn pair(&self, keys: [u64; 2], bytes: usize, probe: usize, read: bool, churn: bool) -> u64;
    fn overlap(&self, keys: [u64; 2], bytes: usize) -> u64;
    fn all256(&self, keys: [u64; 256], bytes: usize) -> u64;
    fn validate(&self, key: u64, version: Option<u64>, bytes: usize);
}
macro_rules! native {
    ($module:ident) => {
        impl<V: Payload> Native<V> for $module::Store<u64, V, Hash> {
            fn new(n: usize, shards: usize) -> Self {
                Self::with_hasher_and_shards(n, shards, Hash::default())
            }
            fn insert(&self, key: u64, value: V) {
                assert!(self.insert(key, value).is_none());
            }
            #[inline]
            fn point(&self, key: u64, probe: usize) -> u64 {
                self.read(&key, |v| {
                    #[cfg(feature = "phases")]
                    let _phase = phases::Callback::enter();
                    black_box(v.unwrap()).sample(probe)
                })
            }
            #[inline]
            fn update(&self, key: u64, bytes: usize) -> u64 {
                self.update(key, |v| {
                    #[cfg(feature = "phases")]
                    let _phase = phases::Callback::enter();
                    let next = v.unwrap().value.version() + 1;
                    ($module::Change::set(V::new(next, bytes)), next)
                })
            }
            #[inline]
            fn pair(
                &self,
                keys: [u64; 2],
                bytes: usize,
                probe: usize,
                read: bool,
                churn: bool,
            ) -> u64 {
                self.transaction(keys, |e| {
                    #[cfg(feature = "phases")]
                    let _phase = phases::Callback::enter();
                    if churn {
                        let (at, old) = match (e[0], e[1]) {
                            (Some(a), None) => (0, a.value),
                            (None, Some(b)) => (1, b.value),
                            _ => panic!("churn pair occupancy is not exactly one"),
                        };
                        let seen = black_box(old).sample(probe);
                        if read {
                            return ([$module::Change::Keep, $module::Change::Keep], seen);
                        }
                        let next = old.version() + 1;
                        let mut changes = [$module::Change::Delete, $module::Change::Delete];
                        changes[1 - at] = $module::Change::set(V::new(next, bytes));
                        (changes, next)
                    } else {
                        let a = e[0].unwrap().value;
                        let b = e[1].unwrap().value;
                        assert_eq!(a.version(), b.version(), "fractured pair");
                        if read {
                            (
                                [$module::Change::Keep, $module::Change::Keep],
                                black_box(a)
                                    .sample(probe)
                                    .wrapping_add(black_box(b).sample(probe)),
                            )
                        } else {
                            let next = a.version() + 1;
                            (
                                [
                                    $module::Change::set(V::new(next, bytes)),
                                    $module::Change::set(V::new(next, bytes)),
                                ],
                                next,
                            )
                        }
                    }
                })
                .unwrap()
            }
            #[inline]
            fn overlap(&self, keys: [u64; 2], bytes: usize) -> u64 {
                self.transaction(keys, |entries| {
                    #[cfg(feature = "phases")]
                    let _phase = phases::Callback::enter();
                    let next = entries.map(|entry| entry.unwrap().value.version() + 1);
                    // Overlapping pairs can have different versions. Each key's
                    // update count is checked independently after every worker ends.
                    (
                        next.map(|version| $module::Change::set(V::new(version, bytes))),
                        next[0].wrapping_add(next[1]),
                    )
                })
                .unwrap()
            }
            #[inline(never)]
            fn all256(&self, keys: [u64; 256], bytes: usize) -> u64 {
                self.transaction(keys, |entries| {
                    #[cfg(feature = "phases")]
                    let _phase = phases::Callback::enter();
                    let version = entries[0].unwrap().value.version();
                    assert!(
                        entries
                            .iter()
                            .all(|entry| entry.unwrap().value.version() == version),
                        "fractured all-shard column"
                    );
                    let next = version + 1;
                    (
                        std::array::from_fn(|_| $module::Change::set(V::new(next, bytes))),
                        next,
                    )
                })
                .unwrap()
            }
            fn validate(&self, key: u64, version: Option<u64>, bytes: usize) {
                self.read(&key, |v| match version {
                    Some(version) => v.expect("missing resident").validate(version, bytes),
                    None => assert!(v.is_none(), "unexpected resident"),
                });
            }
        }
    };
}
native!(nazo_state_f8);
native!(nazo_state_reverse);
native!(nazo_state);

trait Bytes: Send + Sync + Sized {
    fn new(n: usize, shards: usize) -> Self;
    fn put(&self, key: &Key, value: &[u8]);
    fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R;
    fn remove(&self, key: &Key);
    fn len(&self) -> usize;
}
macro_rules! bytes {
    ($module:ident) => {
        impl Bytes for $module::Store<Key, Vec<u8>, Hash> {
            fn new(n: usize, shards: usize) -> Self {
                Self::with_hasher_and_shards(n, shards, Hash::default())
            }
            #[inline]
            fn put(&self, key: &Key, value: &[u8]) {
                drop(self.insert(*key, value.to_vec()));
            }
            #[inline]
            fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
                self.read(key, |v| f(v.map(Vec::as_slice)))
            }
            fn remove(&self, key: &Key) {
                assert!(self.remove(key).is_some());
            }
            fn len(&self) -> usize {
                self.resident_len()
            }
        }
    };
}
bytes!(nazo_state_f8);
bytes!(nazo_state_reverse);
bytes!(nazo_state);
struct Kevy(kevy_embedded::Store);
impl Bytes for Kevy {
    fn new(_: usize, shards: usize) -> Self {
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
    fn put(&self, key: &Key, value: &[u8]) {
        self.0.set(key, value).unwrap();
    }
    #[inline]
    fn with<R>(&self, key: &Key, f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        self.0.get_with(key, f).unwrap()
    }
    fn remove(&self, key: &Key) {
        assert_eq!(self.0.del(&[key.as_slice()]).unwrap(), 1);
    }
    fn len(&self) -> usize {
        self.0.dbsize()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pattern {
    Uniform,
    Hot,
    Disjoint,
    Shard,
    Overlap,
}
struct Args {
    mode: String,
    backend: String,
    operation: String,
    pattern_name: String,
    pattern: Pattern,
    threads: usize,
    ops: usize,
    read_percent: usize,
    bytes: usize,
    pass: String,
    n: usize,
    shards: usize,
    payload: String,
}
impl Args {
    #[inline]
    fn reading(&self, thread: usize, op: usize) -> bool {
        (op * 37 + thread * 17) % 100 < self.read_percent
    }
    #[inline]
    fn indices<const W: u8>(&self, thread: usize, op: usize) -> [usize; 2] {
        let per = self.n / self.shards;
        let stride = op.wrapping_mul(104729).wrapping_add(op / 100);
        if W == 4 {
            let offset = stride & (per - 1);
            return [
                thread * per + offset,
                ((thread + 1) % self.threads) * per + offset,
            ];
        }
        let index = match self.pattern {
            Pattern::Hot => 0,
            Pattern::Uniform => {
                stride.wrapping_add(thread * 17) & (if W == 0 { self.n } else { self.n / 2 } - 1)
            }
            Pattern::Disjoint => thread * per + (stride & (per - 1)),
            Pattern::Shard => stride.wrapping_add(thread * 17) & (per - 1),
            Pattern::Overlap => unreachable!("overlap has its own index construction"),
        };
        if W == 0 {
            [index, index]
        } else {
            let first = 2 * (index / per) * per + index % per;
            [first, first + per]
        }
    }
    #[inline]
    fn column(&self, thread: usize, op: usize) -> usize {
        op.wrapping_mul(104729)
            .wrapping_add(op / 100)
            .wrapping_add(thread * 17)
            & (self.n / self.shards - 1)
    }
    fn expected<const W: u8>(&self) -> Vec<u64> {
        let mut expected = vec![0u64; self.n];
        for t in 0..self.threads {
            for op in 0..self.ops {
                if !self.reading(t, op) {
                    if W == 5 {
                        let per = self.n / self.shards;
                        let column = self.column(t, op);
                        for shard in 0..256 {
                            expected[shard * per + column] += 1;
                        }
                    } else {
                        let [a, b] = self.indices::<W>(t, op);
                        expected[a] += 1;
                        if matches!(W, 1 | 3 | 4) {
                            expected[b] += 1;
                        }
                    }
                }
            }
        }
        expected
    }
}
fn native_keys(n: usize, shards: usize) -> Vec<u64> {
    let per = n / shards;
    let mut groups: Vec<Vec<u64>> = (0..shards).map(|_| Vec::with_capacity(per)).collect();
    let mut remaining = n;
    let mut key = 0u64;
    while remaining != 0 {
        let id = ((Hash::default().hash_one(key) >> 32) as usize) & (shards - 1);
        if groups[id].len() < per {
            groups[id].push(key);
            remaining -= 1;
        }
        key += 1;
    }
    groups.into_iter().flatten().collect()
}
fn byte_key(index: usize) -> Key {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&(index as u64).to_le_bytes());
    out[8..].copy_from_slice(&(index as u64 ^ 0x43da_a0e5_f910_d25b).to_le_bytes());
    out
}
fn byte_payload(index: usize, bytes: usize, changed: bool) -> Vec<u8> {
    let mut out: Vec<u8> = (0..bytes)
        .map(|i| index.wrapping_mul(131).wrapping_add(i * 17) as u8)
        .collect();
    out[2..10].copy_from_slice(&(index as u64).to_le_bytes());
    if !changed {
        out[1] ^= 0x80;
    }
    out
}

trait Case: Sync {
    fn perform<const W: u8>(&self, args: &Args, t: usize, op: usize, read: bool) -> u64;
    fn validate<const W: u8>(&self, args: &Args, expected: &[u64]);
    fn drain(&self) {}
}
struct NativeCase<'a, E, V> {
    store: E,
    keys: &'a [u64],
    value: std::marker::PhantomData<V>,
}
impl<E: Native<V>, V: Payload> Case for NativeCase<'_, E, V> {
    #[inline]
    fn perform<const W: u8>(&self, args: &Args, t: usize, op: usize, read: bool) -> u64 {
        if W == 5 {
            if read {
                let index = args.indices::<0>(t, op)[0];
                return self.store.point(black_box(self.keys[index]), black_box(op));
            }
            let per = args.n / args.shards;
            let column = args.column(t, op);
            let keys = std::array::from_fn(|shard| black_box(self.keys[shard * per + column]));
            return self.store.all256(keys, black_box(args.bytes));
        }
        let [a, b] = args.indices::<W>(t, op);
        let key = black_box(self.keys[a]);
        if matches!(W, 3 | 4) && read {
            self.store.point(key, black_box(op))
        } else if W == 4 {
            self.store
                .overlap([key, black_box(self.keys[b])], black_box(args.bytes))
        } else if W != 0 {
            self.store.pair(
                [key, black_box(self.keys[b])],
                black_box(args.bytes),
                black_box(op),
                read,
                W == 2,
            )
        } else if read {
            self.store.point(key, black_box(op))
        } else {
            self.store.update(key, black_box(args.bytes))
        }
    }
    fn validate<const W: u8>(&self, args: &Args, expected: &[u64]) {
        if W == 2 {
            let per = args.n / args.shards;
            for pair in 0..args.n / 2 {
                let a = 2 * (pair / per) * per + pair % per;
                let b = a + per;
                let version = expected[a];
                self.store.validate(
                    self.keys[a],
                    version.is_multiple_of(2).then_some(version),
                    args.bytes,
                );
                self.store.validate(
                    self.keys[b],
                    (!version.is_multiple_of(2)).then_some(version),
                    args.bytes,
                );
            }
        } else {
            for (key, version) in self.keys.iter().zip(expected) {
                self.store.validate(*key, Some(*version), args.bytes);
            }
        }
    }
}
struct ByteCase<'a, E> {
    store: E,
    keys: &'a [Key],
    initial: &'a [Vec<u8>],
    target: &'a [Vec<u8>],
}
impl<E: Bytes> Case for ByteCase<'_, E> {
    #[inline]
    fn perform<const W: u8>(&self, args: &Args, t: usize, op: usize, read: bool) -> u64 {
        assert_eq!(W, 0);
        let index = args.indices::<0>(t, op)[0];
        if read {
            self.store.with(&self.keys[index], |value| {
                #[cfg(feature = "phases")]
                let _phase = phases::Callback::enter();
                let value = black_box(value.unwrap());
                assert_eq!(value.len(), args.bytes);
                // Both initial and updated values carry the exact key identity.
                assert_eq!(&value[2..10], &self.target[index][2..10]);
                let p = op & (args.bytes - 1);
                if p != 1 {
                    assert_eq!(value[p], self.target[index][p]);
                }
                u64::from(value[p]).wrapping_add(u64::from(value[args.bytes - 1]))
            })
        } else {
            self.store
                .put(&self.keys[index], black_box(&self.target[index]));
            index as u64
        }
    }
    fn validate<const W: u8>(&self, args: &Args, expected: &[u64]) {
        assert_eq!(W, 0);
        assert_eq!(self.store.len(), args.n);
        for (i, count) in expected.iter().enumerate() {
            self.store.with(&self.keys[i], |value| {
                assert_eq!(
                    value.unwrap(),
                    if *count == 0 {
                        &self.initial[i]
                    } else {
                        &self.target[i]
                    }
                )
            });
        }
    }
    fn drain(&self) {
        for key in self.keys {
            self.store.remove(key);
        }
        assert_eq!(self.store.len(), 0);
    }
}

fn scheduler_snapshot() -> Value {
    match std::fs::read_to_string("/proc/thread-self/schedstat") {
        Ok(raw) => json!({"raw":raw,"error":Value::Null}),
        Err(error) => json!({"raw":Value::Null,"error":error.to_string()}),
    }
}

fn cpu_ns(clock: libc::clockid_t) -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: Initialized writable timespec and a supported Linux CPU clock.
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut t) }, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn switches() -> (i64, i64) {
    // SAFETY: rusage is a C POD output structure; getrusage initializes its fields.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: Valid initialized writable structure and Linux thread selector.
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut usage) },
        0
    );
    (usage.ru_nvcsw, usage.ru_nivcsw)
}
fn cpus() -> Vec<usize> {
    // SAFETY: cpu_set_t is POD and zero is an empty set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    // SAFETY: Exact size and valid writable set for the current thread.
    assert_eq!(
        unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&set), &mut set) },
        0
    );
    (0..libc::CPU_SETSIZE as usize)
        // SAFETY: Each index is below CPU_SETSIZE.
        .filter(|cpu| unsafe { libc::CPU_ISSET(*cpu, &set) })
        .collect()
}
fn pin(cpu: usize) -> bool {
    // SAFETY: cpu_set_t is POD and zero is an empty set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    // SAFETY: cpu is returned by sched_getaffinity and in bounds.
    unsafe { libc::CPU_SET(cpu, &mut set) };
    // SAFETY: Exact size and valid readable set for the current thread.
    unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) == 0 }
}
fn memory() -> Value {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |text: &str, prefix: &str| -> Option<u64> {
        text.lines().find_map(|l| {
            l.strip_prefix(prefix)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
    };
    json!({"rss_kib":field(&rollup,"Rss:"),"pss_kib":field(&rollup,"Pss:"),"private_dirty_kib":field(&rollup,"Private_Dirty:"),"hwm_kib":field(&status,"VmHWM:")})
}
fn distribution(samples: &mut [u64]) -> Value {
    samples.sort_unstable();
    if samples.is_empty() {
        return json!({"samples":0,"histogram":[]});
    }
    let q = |num: usize, den: usize| samples[(samples.len() * num).div_ceil(den) - 1];
    let mut histogram = Vec::new();
    let mut at = 0;
    while at < samples.len() {
        let value = samples[at];
        let mut end = at + 1;
        while end < samples.len() && samples[end] == value {
            end += 1;
        }
        histogram.push([value, (end - at) as u64]);
        at = end;
    }
    json!({"samples":samples.len(),"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),"p999_ns":(samples.len()>=100_000).then(||q(999,1000)),"empirical_p999_ns":q(999,1000),"p999_minimum_100k":samples.len()>=100_000,"max_ns":q(1,1),"histogram":histogram,"quantile":"nearest-rank","scope":"closed-loop service time; no timer subtraction"})
}
struct Start {
    ready: Barrier,
    go: Barrier,
    epoch: OnceLock<Instant>,
}
struct Worker {
    json: Value,
    #[cfg(feature = "phases")]
    phases: phases::Samples,
    reads: Vec<u64>,
    writes: Vec<u64>,
}
fn worker<C: Case, const W: u8>(
    case: &C,
    args: &Args,
    t: usize,
    cpu: usize,
    start: &Start,
) -> Worker {
    let pinned = pin(cpu);
    assert!(pinned, "worker affinity failed");
    let latency = args.pass == "latency";
    let read_count = args.ops / 100 * args.read_percent;
    #[cfg(feature = "phases")]
    let mut phase_samples = phases::Samples::new(args.ops / 1024 + 1);
    let mut reads = Vec::with_capacity(if latency { read_count } else { 0 });
    let mut writes = Vec::with_capacity(if latency { args.ops - read_count } else { 0 });
    for op in 0..1000 {
        black_box(case.perform::<W>(args, t, op, true));
    }
    start.ready.wait();
    start.go.wait();
    let epoch = *start.epoch.get().unwrap();
    let start_lag = epoch.elapsed().as_nanos() as u64;
    let before_scheduler = scheduler_snapshot();
    let before_switches = switches();
    let before_cpu = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
    let mut checksum = 0u64;
    for op in 0..args.ops {
        let read = args.reading(t, op);
        #[cfg(feature = "phases")]
        let diagnostic = op.is_multiple_of(1024).then(phases::begin);
        let stamp = latency.then(Instant::now);
        checksum = checksum.wrapping_add(case.perform::<W>(args, t, op, read));
        #[cfg(feature = "phases")]
        let diagnostic = diagnostic.map(phases::Token::finish);
        if let Some(stamp) = stamp {
            let ns = stamp.elapsed().as_nanos() as u64;
            if read {
                reads.push(ns);
            } else {
                writes.push(ns);
            }
        }
        #[cfg(feature = "phases")]
        if let Some(sample) = diagnostic {
            phase_samples.push(read, sample);
        }
    }
    let after_cpu = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
    let cpu_ns = after_cpu
        .checked_sub(before_cpu)
        .expect("thread CPU clock reversed");
    let after_switches = switches();
    let finish_ns = epoch.elapsed().as_nanos() as u64;
    let after_scheduler = scheduler_snapshot();
    black_box(checksum);
    Worker {
        #[cfg(feature = "phases")]
        phases: phase_samples,
        json: json!({"thread":t,"cpu":cpu,"pin_ok":pinned,"start_lag_ns":start_lag,"finish_ns":finish_ns,"cpu_ns":cpu_ns,"cpu_before_ns":before_cpu,"cpu_after_ns":after_cpu,"switches_before":[before_switches.0,before_switches.1],"switches_after":[after_switches.0,after_switches.1],"scheduler_before":before_scheduler,"scheduler_after":after_scheduler,"voluntary_switches":after_switches.0-before_switches.0,"involuntary_switches":after_switches.1-before_switches.1,"reads":read_count,"writes":args.ops-read_count,"checksum":checksum}),
        reads,
        writes,
    }
}
fn execute<C: Case, const W: u8>(
    args: &Args,
    case: C,
    expected: &[u64],
    full_start: Instant,
    full_cpu_start: u64,
    before: Value,
    setup_ns: u64,
) -> Value {
    let allowed = ALLOWED_CPUS.get().unwrap().clone();
    assert!(
        args.threads <= 8 && (1..=args.threads).all(|cpu| allowed.contains(&cpu)),
        "workers require guest CPUs 1 through THREADS"
    );
    let coordinator_pin_ok = pin(0);
    assert!(coordinator_pin_ok, "coordinator affinity failed");
    let start = Start {
        ready: Barrier::new(args.threads + 1),
        go: Barrier::new(args.threads + 1),
        epoch: OnceLock::new(),
    };
    let prepare_start = Instant::now();
    let (
        mut workers,
        phase_ns,
        phase_cpu_ns,
        phase_cpu_before_ns,
        phase_cpu_after_ns,
        ready_memory,
        prepare_ns,
    ) = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for t in 0..args.threads {
            let (case, start) = (&case, &start);
            let cpu = t + 1;
            handles.push(scope.spawn(move || worker::<C, W>(case, args, t, cpu, start)));
        }
        start.ready.wait();
        let ready_memory = memory();
        let prepare_ns = prepare_start.elapsed().as_nanos() as u64;
        let before_cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
        let epoch = Instant::now();
        start.epoch.set(epoch).unwrap();
        start.go.wait();
        let workers: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let phase_ns = epoch.elapsed().as_nanos() as u64;
        let after_cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
        let phase_cpu_ns = after_cpu
            .checked_sub(before_cpu)
            .expect("process CPU clock reversed");
        (
            workers,
            phase_ns,
            phase_cpu_ns,
            before_cpu,
            after_cpu,
            ready_memory,
            prepare_ns,
        )
    });
    let valid_start = Instant::now();
    case.validate::<W>(args, expected);
    let validation_ns = valid_start.elapsed().as_nanos() as u64;
    let before_drop = memory();
    let drain_start = Instant::now();
    case.drain();
    let drain_ns = drain_start.elapsed().as_nanos() as u64;
    let drop_start = Instant::now();
    drop(case);
    let drop_ns = drop_start.elapsed().as_nanos() as u64;
    let full_lifecycle_ns = full_start.elapsed().as_nanos() as u64;
    let full_lifecycle_cpu_ns = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID) - full_cpu_start;
    let after_drop = memory();
    let count = args.threads * args.ops;
    let mut reads = Vec::new();
    let mut writes = Vec::new();
    #[cfg(feature = "phases")]
    let mut phase_samples = phases::Samples::default();
    for worker in &mut workers {
        #[cfg(feature = "phases")]
        phase_samples.append(&mut worker.phases);
        reads.append(&mut worker.reads);
        writes.append(&mut worker.writes);
    }
    #[cfg(feature = "phases")]
    let phase_diagnostics = phase_samples.json();
    #[cfg(not(feature = "phases"))]
    let phase_diagnostics = Value::Null;
    #[cfg(feature = "census")]
    let census = {
        let (created, dropped) = census::counts();
        let expected_births = if args.mode == "native" {
            (if W == 2 { args.n / 2 } else { args.n })
                + (count - count / 100 * args.read_percent)
                    * match W {
                        1 | 3 | 4 => 2,
                        5 => 256,
                        _ => 1,
                    }
        } else {
            0
        };
        assert_eq!(
            created, expected_births as u64,
            "unexpected native constructor count"
        );
        assert_eq!(created, dropped, "native lifetime imbalance");
        json!({"created":created,"dropped":dropped,"timing_admissible":false})
    };
    #[cfg(not(feature = "census"))]
    let census = Value::Null;
    json!({"mode":args.mode,"backend":args.backend,"operation":args.operation,"pattern":args.pattern_name,"threads":args.threads,"operations_per_thread":args.ops,"read_percent":args.read_percent,"payload_bytes":args.bytes,"payload_kind":args.payload,"pass":args.pass,"keys":args.n,"shards":args.shards,"operations":count,"write_keys_per_call":match W { 1..=4 => 2, 5 => 256, _ => 1 },"read_contract":if matches!(W, 1 | 2) { "transaction Keep with write guards" } else { "ordinary borrowed point read" },"completed_reads":count/100*args.read_percent,"completed_writes":count-count/100*args.read_percent,"phase_ns":phase_ns,"phase_cpu_ns":phase_cpu_ns,"phase_cpu_before_ns":phase_cpu_before_ns,"phase_cpu_after_ns":phase_cpu_after_ns,"ops_per_s":count as f64*1e9/phase_ns as f64,"phase_cpu_ns_per_op":phase_cpu_ns as f64/count as f64,"setup_ns":setup_ns,"prepare_ns":prepare_ns,"validation_ns":validation_ns,"drain_ns":drain_ns,"drop_ns":drop_ns,"full_lifecycle_ns":full_lifecycle_ns,"full_lifecycle_cpu_ns":full_lifecycle_cpu_ns,"memory_before":before,"memory_ready":ready_memory,"memory_before_drop":before_drop,"memory_after_drop":after_drop,"coordinator_pin_ok":coordinator_pin_ok,"allowed_cpus":allowed,"workers":workers.into_iter().map(|w|w.json).collect::<Vec<_>>(),"read_latency":distribution(&mut reads),"write_latency":distribution(&mut writes),"census":census,"phases":phase_diagnostics,"cleanup_scope":if args.backend=="kevy" { "synchronous payload del drain; empty table capacities and background shutdown may outlive Store drop" } else { "synchronous Store destruction including native resident payloads" },"correct":true})
}
fn run_native<E: Native<V>, V: Payload, const W: u8>(args: &Args) -> Value {
    let keys = native_keys(args.n, args.shards);
    let expected = args.expected::<W>();
    let before = memory();
    let full_cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
    let full_start = Instant::now();
    let store = E::new(args.n, args.shards);
    let per = args.n / args.shards;
    for (i, key) in keys.iter().enumerate() {
        if W != 2 || (i / per).is_multiple_of(2) {
            store.insert(*key, V::new(0, args.bytes));
        }
    }
    let setup_ns = full_start.elapsed().as_nanos() as u64;
    let case = NativeCase::<E, V> {
        store,
        keys: &keys,
        value: std::marker::PhantomData,
    };
    execute::<_, W>(
        args,
        case,
        &expected,
        full_start,
        full_cpu_start,
        before,
        setup_ns,
    )
}
fn native_operation<E: Native<V>, V: Payload>(args: &Args) -> Value {
    match args.operation.as_str() {
        "point" => run_native::<E, V, 0>(args),
        "pair" => run_native::<E, V, 1>(args),
        "txchurn" => run_native::<E, V, 2>(args),
        "pair-point" => run_native::<E, V, 3>(args),
        "overlap-point" => run_native::<E, V, 4>(args),
        "all256-point" => run_native::<E, V, 5>(args),
        _ => unreachable!(),
    }
}
fn run_bytes<E: Bytes>(args: &Args) -> Value {
    let expected = args.expected::<0>();
    let keys: Vec<_> = (0..args.n).map(byte_key).collect();
    let initial: Vec<_> = (0..args.n)
        .map(|i| byte_payload(i, args.bytes, false))
        .collect();
    let target: Vec<_> = (0..args.n)
        .map(|i| byte_payload(i, args.bytes, true))
        .collect();
    let before = memory();
    let full_cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
    let full_start = Instant::now();
    let store = E::new(args.n, args.shards);
    for (key, value) in keys.iter().zip(&initial) {
        store.put(key, value);
    }
    let setup_ns = full_start.elapsed().as_nanos() as u64;
    execute::<_, 0>(
        args,
        ByteCase {
            store,
            keys: &keys,
            initial: &initial,
            target: &target,
        },
        &expected,
        full_start,
        full_cpu_start,
        before,
        setup_ns,
    )
}
fn main() {
    let allowed = cpus();
    assert!(allowed.contains(&0), "coordinator requires guest CPU 0");
    ALLOWED_CPUS.set(allowed).unwrap();
    assert!(pin(0), "coordinator affinity failed");
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(
        a.len(),
        13,
        "native|bytes f8|reverse|candidate|kevy point|pair|txchurn|pair-point|overlap-point|all256-point uniform|hot|disjoint|shard|overlap THREADS OPS READ_PERCENT BYTES throughput|latency KEYS SHARDS vec|inline|scalar"
    );
    let args = Args {
        mode: a[1].clone(),
        backend: a[2].clone(),
        operation: a[3].clone(),
        pattern_name: a[4].clone(),
        pattern: match a[4].as_str() {
            "uniform" => Pattern::Uniform,
            "hot" => Pattern::Hot,
            "disjoint" => Pattern::Disjoint,
            "shard" => Pattern::Shard,
            "overlap" => Pattern::Overlap,
            _ => panic!("pattern"),
        },
        threads: a[5].parse().unwrap(),
        ops: a[6].parse().unwrap(),
        read_percent: a[7].parse().unwrap(),
        bytes: a[8].parse().unwrap(),
        pass: a[9].clone(),
        n: a[10].parse().unwrap(),
        shards: a[11].parse().unwrap(),
        payload: a[12].clone(),
    };
    assert!(matches!(
        args.operation.as_str(),
        "point" | "pair" | "txchurn" | "pair-point" | "overlap-point" | "all256-point"
    ));
    assert!(matches!(args.pass.as_str(), "throughput" | "latency"));
    assert!(
        args.threads > 0
            && args.ops > 0
            && args.ops.is_multiple_of(100)
            && args.read_percent <= 100
    );
    assert!(
        args.n.is_power_of_two()
            && args.shards.is_power_of_two()
            && args.shards >= 2
            && args.shards <= 65536
            && args.n >= args.shards
    );
    assert!(args.bytes.is_power_of_two());
    if args.operation == "overlap-point" {
        assert_eq!(args.pattern_name, "overlap");
        assert!(args.threads >= 2 && args.threads <= args.shards);
    } else {
        assert!(args.pattern != Pattern::Overlap);
    }
    if args.operation == "all256-point" {
        assert_eq!(args.shards, 256);
        assert_eq!(args.pattern_name, "uniform");
        // A scalar control isolates broad lock coordination; a 256 x 4-KiB
        // staged array has a different stack/copy contract and is not admitted.
        assert_eq!(args.payload, "scalar");
    }
    if args.pattern == Pattern::Disjoint {
        assert!(args.threads * if args.operation == "point" { 1 } else { 2 } <= args.shards);
    }
    let result = if args.mode == "bytes" {
        assert!(
            !matches!(args.pattern, Pattern::Disjoint | Pattern::Shard),
            "byte shard mapping differs; only uniform/hot contracts are admitted"
        );
        assert_eq!(args.operation, "point");
        assert_eq!(args.payload, "vec");
        assert!(args.bytes >= 16);
        match args.backend.as_str() {
            "f8" => run_bytes::<nazo_state_f8::Store<Key, Vec<u8>, Hash>>(&args),
            "reverse" => run_bytes::<nazo_state_reverse::Store<Key, Vec<u8>, Hash>>(&args),
            "candidate" => run_bytes::<nazo_state::Store<Key, Vec<u8>, Hash>>(&args),
            "kevy" => run_bytes::<Kevy>(&args),
            _ => panic!("backend"),
        }
    } else {
        assert_eq!(args.mode, "native");
        macro_rules! choose {
            ($v:ty) => {
                match args.backend.as_str() {
                    "f8" => native_operation::<nazo_state_f8::Store<u64, $v, Hash>, $v>(&args),
                    "reverse" => {
                        native_operation::<nazo_state_reverse::Store<u64, $v, Hash>, $v>(&args)
                    }
                    "candidate" => native_operation::<nazo_state::Store<u64, $v, Hash>, $v>(&args),
                    _ => panic!("native backend"),
                }
            };
        }
        match args.payload.as_str() {
            "vec" => choose!(NativeVec),
            "inline" => {
                assert_eq!(args.bytes, 4096);
                choose!(NativeInline)
            }
            "scalar" => choose!(NativeScalar),
            _ => panic!("payload"),
        }
    };
    println!("{result}");
}
