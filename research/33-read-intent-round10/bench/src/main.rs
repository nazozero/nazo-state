//! Finite, complete public-call comparison of read-only transaction intent.
//! One Engine type and worker body; only read_pair dispatches the strategy.
//! This is a source draft: build and admission are root's separate next step.

use nazo_state::{Change, Store};
use serde_json::{Value, json};
use std::collections::hash_map::{DefaultHasher, RandomState};
use std::hash::{BuildHasher, BuildHasherDefault};
use std::hint::black_box;
use std::sync::Barrier;

#[cfg(feature = "census")]
mod lifetime {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, Ordering};
    static BIRTHS: AtomicU64 = AtomicU64::new(0);
    static DEATHS: AtomicU64 = AtomicU64::new(0);
    thread_local! { static LOCAL: Cell<(u64, u64)> = const { Cell::new((0, 0)) }; }
    pub fn born() {
        BIRTHS.fetch_add(1, Ordering::Relaxed);
        LOCAL.with(|x| {
            let (b, d) = x.get();
            x.set((b + 1, d));
        });
    }
    pub fn died() {
        DEATHS.fetch_add(1, Ordering::Relaxed);
        LOCAL.with(|x| {
            let (b, d) = x.get();
            x.set((b, d + 1));
        });
    }
    pub fn local() -> (u64, u64) {
        LOCAL.with(Cell::get)
    }
    pub fn global() -> (u64, u64) {
        (
            BIRTHS.load(Ordering::Relaxed),
            DEATHS.load(Ordering::Relaxed),
        )
    }
}

// Deliberately non-Clone; replacement constructs a fresh native Vec.
struct Payload {
    key: u64,
    version: u64,
    bytes: Vec<u8>,
}
impl Payload {
    fn new(key: u64, version: u64, bytes: usize) -> Self {
        #[cfg(feature = "census")]
        lifetime::born();
        let mut value = vec![0; bytes];
        for (i, chunk) in value.chunks_mut(8).enumerate() {
            chunk.copy_from_slice(&mix(key ^ version.rotate_left(17) ^ i as u64).to_le_bytes());
        }
        Self {
            key,
            version,
            bytes: value,
        }
    }
    #[inline]
    fn consume(&self, key: u64, full: bool) -> u64 {
        assert_eq!(self.key, key, "wrong key owner");
        let mut checksum = self.version;
        if full {
            for (i, chunk) in self.bytes.as_chunks::<8>().0.iter().enumerate() {
                let word = u64::from_le_bytes(*chunk);
                assert_eq!(
                    word,
                    mix(key ^ self.version.rotate_left(17) ^ i as u64),
                    "torn payload"
                );
                checksum = checksum.wrapping_add(word);
            }
        } else {
            // The same real-value consumer is used for both read_pair strategies.
            let first = u64::from_le_bytes(self.bytes[..8].try_into().unwrap());
            let i = self.bytes.len() / 8 - 1;
            let last = u64::from_le_bytes(self.bytes[i * 8..].try_into().unwrap());
            assert_eq!(first, mix(key ^ self.version.rotate_left(17)));
            assert_eq!(last, mix(key ^ self.version.rotate_left(17) ^ i as u64));
            checksum = checksum.wrapping_add(first).wrapping_add(last);
        }
        black_box(checksum)
    }
}
#[cfg(feature = "census")]
impl Drop for Payload {
    fn drop(&mut self) {
        lifetime::died();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadPairMode {
    KeepTransaction,
    ReadMany,
}
impl ReadPairMode {
    fn name(self) -> &'static str {
        match self {
            Self::KeepTransaction => "baseline_keep",
            Self::ReadMany => "candidate_shared",
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum Role {
    Read = 0,
    Write = 1,
    ReadPair = 2,
    WritePair = 3,
}
impl Role {
    const ALL: [Role; 4] = [Self::Read, Self::Write, Self::ReadPair, Self::WritePair];
    fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::ReadPair => "read_pair",
            Self::WritePair => "write_pair",
        }
    }
}
#[derive(Clone, Copy)]
struct Op {
    role: Role,
    index: u32,
}

struct Config {
    mode: ReadPairMode,
    hash: String,
    pass: String,
    threads: usize,
    ops: usize,
    warmup_ops: usize,
    singles: usize,
    pairs: usize,
    shards: usize,
    bytes: usize,
    percent: [usize; 4],
    seed: u64,
    full: bool,
}
impl Config {
    fn parse() -> Self {
        let mut c = Self {
            mode: ReadPairMode::KeepTransaction,
            hash: "stable".into(),
            pass: "throughput".into(),
            threads: 4,
            ops: 4_000_000,
            warmup_ops: 100_000,
            singles: 32_768,
            pairs: 16_384,
            shards: 256,
            bytes: 64,
            percent: [80, 15, 5, 0],
            seed: 42,
            full: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(k) = args.next() {
            if k == "--help" {
                println!(
                    "--mode baseline_keep|candidate_shared --hash stable|random --pass throughput|latency|verify --threads 1|4|8 --ops N --warmup-ops N --singles N --pairs N --shards N --bytes N --percent READ,WRITE,READ_PAIR,WRITE_PAIR --seed N --full 0|1"
                );
                std::process::exit(0);
            }
            let v = args.next().expect("option needs a value");
            match k.as_str() {
                "--mode" => {
                    c.mode = match v.as_str() {
                        "baseline_keep" => ReadPairMode::KeepTransaction,
                        "candidate_shared" => ReadPairMode::ReadMany,
                        _ => panic!("invalid mode"),
                    }
                }
                "--hash" => c.hash = v,
                "--pass" => c.pass = v,
                "--threads" => c.threads = v.parse().unwrap(),
                "--ops" => c.ops = v.parse().unwrap(),
                "--warmup-ops" => c.warmup_ops = v.parse().unwrap(),
                "--singles" => c.singles = v.parse().unwrap(),
                "--pairs" => c.pairs = v.parse().unwrap(),
                "--shards" => c.shards = v.parse().unwrap(),
                "--bytes" => c.bytes = v.parse().unwrap(),
                "--seed" => c.seed = v.parse().unwrap(),
                "--percent" => {
                    c.percent = v
                        .split(',')
                        .map(|x| x.parse().unwrap())
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap()
                }
                "--full" => {
                    c.full = match v.as_str() {
                        "0" => false,
                        "1" => true,
                        _ => panic!("full must be 0 or 1"),
                    }
                }
                _ => panic!("unknown option {k}"),
            }
        }
        assert!(matches!(c.hash.as_str(), "stable" | "random"));
        assert!(matches!(
            c.pass.as_str(),
            "throughput" | "latency" | "verify"
        ));
        assert!(c.threads > 0 && c.threads <= 8);
        assert!(c.ops > 0 && c.ops.is_multiple_of(100) && c.warmup_ops.is_multiple_of(100));
        assert!(c.percent.iter().sum::<usize>() == 100);
        assert!(c.singles >= c.threads && c.pairs >= c.threads);
        assert!(c.singles.is_multiple_of(c.threads) && c.pairs.is_multiple_of(c.threads));
        assert!(
            c.total_keys() <= u32::MAX as usize,
            "trace key domain must fit u32"
        );
        assert!(c.shards >= 2 && c.shards.is_power_of_two());
        assert!(c.bytes >= 16 && c.bytes.is_multiple_of(8));
        if c.pass == "verify" {
            c.full = true;
        }
        c
    }
    fn total_keys(&self) -> usize {
        self.singles
            .checked_add(self.pairs.checked_mul(2).unwrap())
            .unwrap()
    }
    fn pair_keys(&self, i: usize) -> [u64; 2] {
        [
            (self.singles + 2 * i) as u64,
            (self.singles + 2 * i + 1) as u64,
        ]
    }
}

trait Engine: Sync {
    fn read(&self, key: u64, full: bool) -> u64;
    fn write(&self, key: u64) -> u64;
    fn read_pair(&self, keys: [u64; 2], full: bool) -> u64;
    fn write_pair(&self, keys: [u64; 2]) -> u64;
    fn verify(&self, key: u64, version: u64);
}
struct StoreEngine<S> {
    store: Store<u64, Payload, S>,
    mode: ReadPairMode,
    bytes: usize,
}
impl<S: BuildHasher + Default> StoreEngine<S> {
    fn new(c: &Config) -> Self {
        let store = Store::with_hasher_and_shards(c.total_keys(), c.shards, S::default());
        for key in 0..c.total_keys() as u64 {
            assert!(store.insert(key, Payload::new(key, 0, c.bytes)).is_none());
        }
        Self {
            store,
            mode: c.mode,
            bytes: c.bytes,
        }
    }
}
#[inline]
fn consume_pair(a: &Payload, b: &Payload, keys: [u64; 2], full: bool) -> u64 {
    assert_eq!(a.version, b.version, "fractured pair");
    a.consume(keys[0], full)
        .wrapping_add(b.consume(keys[1], full))
}
impl<S: BuildHasher + Send + Sync> Engine for StoreEngine<S> {
    #[inline]
    fn read(&self, key: u64, full: bool) -> u64 {
        self.store
            .read(&key, |v| v.expect("missing read key").consume(key, full))
    }
    #[inline]
    fn write(&self, key: u64) -> u64 {
        self.store.update(key, |v| {
            let current = v.expect("missing update key").value;
            let next = current.version.checked_add(1).unwrap();
            (Change::set(Payload::new(key, next, self.bytes)), next)
        })
    }
    #[inline]
    fn read_pair(&self, keys: [u64; 2], full: bool) -> u64 {
        // The sole strategy dispatch: every other ordinary/transaction path is shared.
        match self.mode {
            ReadPairMode::KeepTransaction => self
                .store
                .transaction(keys, |v| {
                    let check = consume_pair(
                        v[0].expect("missing pair a").value,
                        v[1].expect("missing pair b").value,
                        keys,
                        full,
                    );
                    ([Change::Keep, Change::Keep], check)
                })
                .unwrap(),
            ReadPairMode::ReadMany => self.store.read_many([&keys[0], &keys[1]], |v| {
                consume_pair(
                    v[0].expect("missing pair a").value,
                    v[1].expect("missing pair b").value,
                    keys,
                    full,
                )
            }),
        }
    }
    #[inline]
    fn write_pair(&self, keys: [u64; 2]) -> u64 {
        self.store
            .transaction(keys, |v| {
                let a = v[0].expect("missing pair a").value;
                let b = v[1].expect("missing pair b").value;
                assert_eq!(a.version, b.version, "fractured write pair");
                let next = a.version.checked_add(1).unwrap();
                (
                    [
                        Change::set(Payload::new(keys[0], next, self.bytes)),
                        Change::set(Payload::new(keys[1], next, self.bytes)),
                    ],
                    next,
                )
            })
            .unwrap()
    }
    fn verify(&self, key: u64, version: u64) {
        self.store.read(&key, |v| {
            let p = v.expect("missing final key");
            assert_eq!(p.version, version, "incorrect final version for key {key}");
            assert_eq!(p.bytes.len(), self.bytes);
            black_box(p.consume(key, true));
        });
    }
}

#[inline]
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    mix(*state)
}
struct Trace {
    operations: Vec<Op>,
    counts: [usize; 4],
    digest: u64,
}
fn trace(c: &Config, worker: usize, n: usize, phase: u64) -> Trace {
    let mut roles = Vec::with_capacity(100);
    for role in Role::ALL {
        roles.extend(std::iter::repeat_n(role, c.percent[role as usize]));
    }
    let mut state = mix(c.seed ^ phase ^ worker as u64);
    let mut operations = Vec::with_capacity(n);
    let mut digest = 0u64;
    for _ in 0..n / 100 {
        // Fixed construction, exact roles per block, no generator in measured calls.
        for at in (1..100).rev() {
            let other = random(&mut state) as usize % (at + 1);
            roles.swap(at, other);
        }
        for &role in &roles {
            let value = random(&mut state) as usize;
            let index = match role {
                Role::Read => value % c.total_keys(),
                Role::Write => worker * (c.singles / c.threads) + value % (c.singles / c.threads),
                Role::ReadPair => value % c.pairs,
                Role::WritePair => worker * (c.pairs / c.threads) + value % (c.pairs / c.threads),
            };
            digest = mix(digest ^ (index as u64).rotate_left(7) ^ role as u64);
            operations.push(Op {
                role,
                index: u32::try_from(index).unwrap(),
            });
        }
    }
    Trace {
        operations,
        counts: c.percent.map(|percent| n / 100 * percent),
        digest,
    }
}
fn expected(c: &Config, traces: &[Trace], values: &mut [u64]) {
    for trace in traces {
        for op in &trace.operations {
            match op.role {
                Role::Write => values[op.index as usize] += 1,
                Role::WritePair => {
                    for key in c.pair_keys(op.index as usize) {
                        values[key as usize] += 1;
                    }
                }
                Role::Read | Role::ReadPair => (),
            }
        }
    }
}

fn clock(clock: libc::clockid_t) -> u64 {
    // SAFETY: writable timespec and a Linux clock id; success is checked.
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut ts) }, 0);
    (ts.tv_sec as u64)
        .checked_mul(1_000_000_000)
        .unwrap()
        .checked_add(ts.tv_nsec as u64)
        .unwrap()
}
fn wall() -> u64 {
    clock(libc::CLOCK_MONOTONIC)
}
fn allowed_cpus() -> Vec<usize> {
    // SAFETY: cpu_set_t is initialized to zero, sized correctly, and read after success.
    let mut cpus: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    assert_eq!(
        unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&cpus), &mut cpus) },
        0
    );
    (0..libc::CPU_SETSIZE as usize)
        .filter(|cpu| unsafe { libc::CPU_ISSET(*cpu, &cpus) })
        .collect()
}
fn pin(cpu: usize) {
    // SAFETY: CPU is validated against available CPUs before worker launch.
    let mut cpus: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe { libc::CPU_SET(cpu, &mut cpus) };
    assert_eq!(
        unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&cpus), &cpus) },
        0,
        "affinity failed"
    );
}
fn switches() -> [i64; 2] {
    // SAFETY: writable rusage, valid selector, and success checked before reading.
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut r) }, 0);
    [r.ru_nvcsw, r.ru_nivcsw]
}
struct Window {
    outer_start: u64,
    cpu_before: u64,
    inner_start: u64,
    inner_end: u64,
    cpu_after: u64,
    outer_end: u64,
}
impl Window {
    fn start(id: libc::clockid_t) -> Self {
        let outer_start = wall();
        let cpu_before = clock(id);
        let inner_start = wall();
        Self {
            outer_start,
            cpu_before,
            inner_start,
            inner_end: 0,
            cpu_after: 0,
            outer_end: 0,
        }
    }
    fn finish(&mut self, id: libc::clockid_t) {
        self.inner_end = wall();
        self.cpu_after = clock(id);
        self.outer_end = wall();
    }
    fn cpu(&self) -> u64 {
        self.cpu_after
            .checked_sub(self.cpu_before)
            .expect("CPU reversed")
    }
    fn outer_wall(&self) -> u64 {
        self.outer_end
            .checked_sub(self.outer_start)
            .expect("wall reversed")
    }
    fn inner_wall(&self) -> u64 {
        self.inner_end
            .checked_sub(self.inner_start)
            .expect("wall reversed")
    }
    fn json(&self) -> Value {
        json!({"outer_wall_before_ns":self.outer_start,"cpu_before_ns":self.cpu_before,"inner_wall_before_ns":self.inner_start,
            "inner_wall_after_ns":self.inner_end,"cpu_after_ns":self.cpu_after,"outer_wall_after_ns":self.outer_end,
            "cpu_ns":self.cpu(),"outer_wall_ns":self.outer_wall(),"inner_wall_ns":self.inner_wall()})
    }
}
struct Worker {
    window: Window,
    samples: [Vec<u64>; 4],
    checksum: u64,
    switches_before: [i64; 2],
    switches_after: [i64; 2],
}
#[inline]
fn perform<E: Engine>(engine: &E, c: &Config, op: Op) -> u64 {
    #[cfg(feature = "census")]
    let before = lifetime::local();
    let result = match op.role {
        Role::Read => engine.read(op.index as u64, c.full),
        Role::Write => engine.write(op.index as u64),
        Role::ReadPair => engine.read_pair(c.pair_keys(op.index as usize), c.full),
        Role::WritePair => engine.write_pair(c.pair_keys(op.index as usize)),
    };
    #[cfg(feature = "census")]
    {
        let after = lifetime::local();
        let changes = match op.role {
            Role::Write => 1,
            Role::WritePair => 2,
            _ => 0,
        };
        assert_eq!(
            after.0 - before.0,
            changes,
            "unexpected native construction count"
        );
        assert_eq!(
            after.1 - before.1,
            changes,
            "old owner was not synchronously dropped on caller thread"
        );
    }
    result
}
fn worker_phase<E: Engine>(
    engine: &E,
    c: &Config,
    trace: &Trace,
    latency: bool,
    mut samples: [Vec<u64>; 4],
) -> Worker {
    let mut checksum = 0u64;
    let mut positions = [0usize; 4];
    let switches_before = switches();
    let mut window = Window::start(libc::CLOCK_THREAD_CPUTIME_ID);
    for &op in &trace.operations {
        let started = latency.then(wall);
        checksum = checksum.wrapping_add(perform(engine, c, op));
        if let Some(started) = started {
            let ns = wall() - started;
            let role = op.role as usize;
            samples[role][positions[role]] = ns;
            positions[role] += 1;
        }
    }
    window.finish(libc::CLOCK_THREAD_CPUTIME_ID);
    let switches_after = switches();
    if latency {
        assert_eq!(positions, trace.counts, "unexpected measured role counts");
    }
    black_box(checksum);
    Worker {
        window,
        samples,
        checksum,
        switches_before,
        switches_after,
    }
}
fn phases<E: Engine>(
    engine: &E,
    c: &Config,
    warm: &[Trace],
    measured: &[Trace],
    latency: bool,
) -> (Value, Value) {
    let ready = Barrier::new(c.threads + 1);
    let warm_go = Barrier::new(c.threads + 1);
    let warm_done = Barrier::new(c.threads + 1);
    let measured_go = Barrier::new(c.threads + 1);
    let (warm_workers, measured_workers, warm_process, measured_process) =
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(c.threads);
            for (id, (warm_trace, measured_trace)) in warm.iter().zip(measured).enumerate() {
                let (ready, warm_go, warm_done, measured_go) =
                    (&ready, &warm_go, &warm_done, &measured_go);
                handles.push(scope.spawn(move || {
                    pin(id + 1);
                    // Nonzero initialization touches the complete backing pages on
                    // this pinned worker before either phase. black_box prevents
                    // treating the initial bytes as unobserved dead stores.
                    let measured_samples = std::array::from_fn(|role| {
                        let mut values = vec![
                            1u64;
                            if latency {
                                measured_trace.counts[role]
                            } else {
                                0
                            }
                        ];
                        black_box(values.as_mut_slice());
                        values
                    });
                    ready.wait();
                    warm_go.wait();
                    let warm_result = worker_phase(
                        engine,
                        c,
                        warm_trace,
                        false,
                        std::array::from_fn(|_| Vec::new()),
                    );
                    warm_done.wait();
                    measured_go.wait();
                    // The same OS thread and its allocator/thread-local state carry
                    // directly from mixed warmup into measurement.
                    let measured_result =
                        worker_phase(engine, c, measured_trace, latency, measured_samples);
                    (warm_result, measured_result)
                }));
            }
            ready.wait();
            let mut warm_process = Window::start(libc::CLOCK_PROCESS_CPUTIME_ID);
            warm_go.wait();
            warm_done.wait();
            warm_process.finish(libc::CLOCK_PROCESS_CPUTIME_ID);
            let mut measured_process = Window::start(libc::CLOCK_PROCESS_CPUTIME_ID);
            measured_go.wait();
            let (warm_workers, measured_workers): (Vec<_>, Vec<_>) = handles
                .into_iter()
                .map(|h| h.join().expect("worker panicked"))
                .unzip();
            measured_process.finish(libc::CLOCK_PROCESS_CPUTIME_ID);
            (
                warm_workers,
                measured_workers,
                warm_process,
                measured_process,
            )
        });
    let warmup = if c.warmup_ops > 0 {
        phase_report(c, warm, warm_workers, warm_process, false)
    } else {
        Value::Null
    };
    let measurement = phase_report(c, measured, measured_workers, measured_process, latency);
    (warmup, measurement)
}
fn phase_report(
    c: &Config,
    traces: &[Trace],
    mut workers: Vec<Worker>,
    process: Window,
    latency: bool,
) -> Value {
    let calls = traces
        .iter()
        .map(|trace| trace.operations.len())
        .sum::<usize>();
    let counts = std::array::from_fn::<_, 4, _>(|role| {
        traces.iter().map(|trace| trace.counts[role]).sum::<usize>()
    });
    let worker_cpu = workers
        .iter()
        .map(|worker| worker.window.cpu())
        .sum::<u64>();
    let worker_cpu_qualified = workers
        .iter()
        .all(|worker| worker.window.cpu() <= worker.window.outer_wall());
    let process_cpu_qualified = worker_cpu <= process.cpu()
        && u128::from(process.cpu()) <= u128::from(process.outer_wall()) * (c.threads + 1) as u128;
    let mut merged: [Vec<u64>; 4] =
        std::array::from_fn(|role| Vec::with_capacity(if latency { counts[role] } else { 0 }));
    let worker_json=workers.iter_mut().enumerate().map(|(id,worker)| {
        for (all,local) in merged.iter_mut().zip(worker.samples.iter_mut()) { all.append(local); }
        json!({"id":id,"cpu":id+1,"window":worker.window.json(),"cpu_qualified":worker.window.cpu()<=worker.window.outer_wall(),
            "checksum":worker.checksum,"switches_before":worker.switches_before,"switches_after":worker.switches_after,
            "trace_digest_u64":traces[id].digest,"calls":traces[id].operations.len(),"role_counts":traces[id].counts})
    }).collect::<Vec<_>>();
    let distributions = Role::ALL
        .into_iter()
        .map(|role| {
            (
                role.name().to_string(),
                distribution(&mut merged[role as usize]),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    json!({"calls":calls,"role_counts":counts,"write_key_updates":counts[1]+2*counts[3],
        "ops_per_second":calls as f64*1e9/process.inner_wall() as f64,
        "process_cpu_ns_per_call":process.cpu() as f64/calls.max(1) as f64,
        "worker_cpu_ns_per_call":worker_cpu as f64/calls.max(1) as f64,
        "process_window":process.json(),"worker_cpu_sum_ns":worker_cpu,"workers":worker_json,
        "process_cpu_max_active_threads":c.threads+1,
        "cpu_qualified":worker_cpu_qualified && process_cpu_qualified,
        "worker_cpu_qualified":worker_cpu_qualified,"process_cpu_qualified":process_cpu_qualified,
        "latency":distributions,"latency_kind":"closed-loop complete public-call service time; no subtraction",
        "timing_admissible":!cfg!(feature="census") && c.pass!="verify"})
}
fn distribution(samples: &mut [u64]) -> Value {
    if samples.is_empty() {
        return json!({"samples":0,"p50_ns":null,"p95_ns":null,"p99_ns":null,"p999_ns":null,"histogram":[]});
    }
    samples.sort_unstable();
    let quantile = |n: usize, d: usize| samples[(samples.len() * n).div_ceil(d) - 1];
    let mut histogram = Vec::<[u64; 2]>::new();
    for &sample in samples.iter() {
        if let Some(last) = histogram.last_mut()
            && last[0] == sample
        {
            last[1] += 1;
            continue;
        }
        histogram.push([sample, 1]);
    }
    json!({"samples":samples.len(),"p50_ns":quantile(1,2),"p95_ns":quantile(95,100),"p99_ns":quantile(99,100),
        "p999_ns":(samples.len()>=100_000).then(||quantile(999,1000)),"empirical_p999_ns":quantile(999,1000),
        "p999_minimum_samples":100_000,"max_ns":samples.last().unwrap(),"histogram":histogram,"quantile":"exact nearest rank"})
}
fn run<S: BuildHasher + Default + Send + Sync>(c: &Config, allowed: &[usize]) -> Value {
    let full_start = wall();
    let full_cpu_start = clock(libc::CLOCK_PROCESS_CPUTIME_ID);
    let setup_start = wall();
    let engine = StoreEngine::<S>::new(c);
    let setup_ns = wall() - setup_start;
    let mut expected_values = vec![0u64; c.total_keys()];
    let warm = (0..c.threads)
        .map(|id| trace(c, id, c.warmup_ops, 0x5741524d))
        .collect::<Vec<_>>();
    let measured = (0..c.threads)
        .map(|id| trace(c, id, c.ops, 0x4d454153))
        .collect::<Vec<_>>();
    expected(c, &warm, &mut expected_values);
    expected(c, &measured, &mut expected_values);
    let (warmup, observation) = phases(&engine, c, &warm, &measured, c.pass == "latency");
    let verify_start = wall();
    for (key, version) in expected_values.iter().enumerate() {
        engine.verify(key as u64, *version);
    }
    let verify_ns = wall() - verify_start;
    let drop_start = wall();
    drop(engine);
    let drop_ns = wall() - drop_start;
    let full_cpu_end = clock(libc::CLOCK_PROCESS_CPUTIME_ID);
    let full_end = wall();
    #[cfg(feature = "census")]
    let census = {
        let (born, died) = lifetime::global();
        assert_eq!(born, died, "native owner leak");
        json!({"born":born,"died":died,"per_call_synchronous_drop_checked":true})
    };
    #[cfg(not(feature = "census"))]
    let census = Value::Null;
    json!({"config":{"mode":c.mode.name(),"hash":c.hash,"pass":c.pass,"threads":c.threads,"ops_per_thread":c.ops,"warmup_ops_per_thread":c.warmup_ops,
        "singles":c.singles,"pairs":c.pairs,"shards":c.shards,"payload_bytes":c.bytes,"percent":c.percent,"seed":c.seed,"full_payload_read_validation":c.full},
        "contracts":{"read":"ordinary borrowed read","write":"single-key callback replacement with owning Drop before return",
            "read_pair":if c.mode==ReadPairMode::ReadMany {"read_many shared guards, complete atomically observed entries"}else{"transaction Keep with write guards"},
            "write_pair":"two-key atomic replacement; one public call","hash_stability":if c.hash=="stable" {"explicit deterministic DefaultHasher; not production RandomState"}else{"production RandomState; fresh per process seed; physical routing varies"}},
        "allowed_cpus":allowed,"setup_ns":setup_ns,"warmup":warmup,"measurement":observation,
        "measurement_setup":{"same_worker_cohort_for_warmup_and_measurement":true,"trace_element_bytes":std::mem::size_of::<Op>(),
            "latency_buffers_prefilled_nonzero_before_warmup":c.pass=="latency","latency_buffer_bytes":if c.pass=="latency" {c.ops*c.threads*std::mem::size_of::<u64>()} else {0}},
        "oracle":{"passed":true,"verified_keys":expected_values.len(),"kind":"exact warmup+measurement per-key versions and complete native payload"},
        "verification_ns":verify_ns,"store_drop_ns":drop_ns,"full_lifecycle_wall_ns":full_end-full_start,"full_lifecycle_cpu_ns":full_cpu_end-full_cpu_start,
        "full_lifecycle_scope":"setup, trace generation, warmup, measurement, histogram assembly, final verification and synchronous Store Drop", "census":census})
}
fn main() {
    let c = Config::parse();
    let allowed = allowed_cpus();
    assert!(
        allowed.contains(&0) && (1..=c.threads).all(|cpu| allowed.contains(&cpu)),
        "required guest CPUs unavailable"
    );
    pin(0);
    let result = if c.hash == "stable" {
        run::<BuildHasherDefault<DefaultHasher>>(&c, &allowed)
    } else {
        run::<RandomState>(&c, &allowed)
    };
    println!("{}", serde_json::to_string(&result).unwrap());
}
