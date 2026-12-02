#![recursion_limit = "256"]

use hdrhistogram::Histogram;
use kevy_embedded::{AppendFsync, Config as KevyConfig, Store as KevyStore};
use nazo_state::{Change, DurableStore};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Barrier, OnceLock, mpsc};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
type Key = [u8; 16];
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Clone, Serialize)]
struct Config {
    engine: String,
    threads: usize,
    payload: usize,
    work: String,
    pass: String,
    operations_per_thread: usize,
    keys: usize,
    seed: u64,
    shards: usize,
    directory: PathBuf,
    cpus: Vec<usize>,
    stop_mode: String,
    fault_kind: String,
    fault_worker: usize,
    fault_after: usize,
}
impl Config {
    fn parse() -> Result<Self> {
        let mut c = Self {
            engine: "nazo".into(),
            threads: 4,
            payload: 4096,
            work: "changing_write".into(),
            pass: "throughput".into(),
            operations_per_thread: 4096,
            keys: 1024,
            seed: 49,
            shards: 256,
            directory: PathBuf::new(),
            cpus: Vec::new(),
            stop_mode: "keep-callers".into(),
            fault_kind: "none".into(),
            fault_worker: 0,
            fault_after: 3,
        };
        let mut args = std::env::args().skip(1);
        while let Some(key) = args.next() {
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {key}"))?;
            match key.as_str() {
                "--engine" => c.engine = value,
                "--threads" => c.threads = value.parse().map_err(err)?,
                "--payload" => c.payload = value.parse().map_err(err)?,
                "--work" => c.work = value,
                "--pass" => c.pass = value,
                "--operations" => c.operations_per_thread = value.parse().map_err(err)?,
                "--keys" => c.keys = value.parse().map_err(err)?,
                "--seed" => c.seed = value.parse().map_err(err)?,
                "--shards" => c.shards = value.parse().map_err(err)?,
                "--directory" => c.directory = PathBuf::from(value),
                "--stop-mode" => c.stop_mode = value,
                "--fault-kind" => c.fault_kind = value,
                "--fault-worker" => c.fault_worker = value.parse().map_err(err)?,
                "--fault-after" => c.fault_after = value.parse().map_err(err)?,
                "--cpus" => {
                    c.cpus = value
                        .split(',')
                        .map(|x| x.parse().map_err(err))
                        .collect::<Result<_>>()?
                }
                _ => return Err(format!("unknown argument {key}")),
            }
        }
        if ![
            "nazo",
            "nazo_parallel",
            "nazo_aof",
            "nazo_parallel_aof",
            "kevy",
        ]
        .contains(&c.engine.as_str())
            || ![1, 2, 4, 8].contains(&c.threads)
            || ![64, 4096].contains(&c.payload)
            || !["changing_write", "mixed20", "mixed50", "mixed_tx", "ttl"]
                .contains(&c.work.as_str())
            || !["throughput", "latency"].contains(&c.pass.as_str())
            || !["fixed", "keep-callers"].contains(&c.stop_mode.as_str())
            || !["none", "error", "panic", "cancel", "setup-panic"].contains(&c.fault_kind.as_str())
            || c.fault_worker >= c.threads
            || (c.fault_kind != "none" && c.fault_after >= c.operations_per_thread)
            || c.keys < c.threads * 2
            || c.operations_per_thread == 0
            || c.directory.as_os_str().is_empty()
            || (!c.cpus.is_empty() && c.cpus.len() < c.threads)
        {
            return Err("invalid configuration".into());
        }
        if c.engine == "nazo_parallel" && !cfg!(feature = "parallel") {
            return Err("nazo_parallel requires the harness parallel Cargo feature".into());
        }
        if c.engine == "kevy" && c.work == "mixed_tx" {
            return Err("mixed_tx is Nazo baseline/candidate only; Kevy transaction durability is not asserted equivalent".into());
        }
        if c.directory.exists() {
            return Err("directory must be new; existing data will not be touched".into());
        }
        if !c.directory.is_absolute() {
            return Err("directory must be absolute".into());
        }
        Ok(c)
    }
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}
struct Data {
    keys: Vec<Key>,
    values: Vec<[Vec<u8>; 2]>,
    size: usize,
}
impl Data {
    fn new(c: &Config) -> Self {
        let mut keys = Vec::with_capacity(c.keys);
        let mut values = Vec::with_capacity(c.keys);
        for i in 0..c.keys {
            let mut key = [0; 16];
            // The first word is a seeded permutation of indices, so random
            // keys remain distinct without requiring a benchmark-only key type.
            let mut rng = Rng(c.seed.wrapping_add(i as u64));
            key[..8].copy_from_slice(&rng.next().to_le_bytes());
            key[8..].copy_from_slice(&rng.next().to_le_bytes());
            keys.push(key);
            values.push(std::array::from_fn(|v| {
                let mut rng =
                    Rng(c.seed ^ (i as u64).wrapping_mul(0xD6E8FEB86659FD93) ^ (v as u64));
                let mut b = vec![0; c.payload];
                for x in b.chunks_mut(8) {
                    let bytes = rng.next().to_le_bytes();
                    x.copy_from_slice(&bytes[..x.len()]);
                }
                b[..8].copy_from_slice(&(i as u64).to_le_bytes());
                b[8..16].copy_from_slice(&(v as u64).to_le_bytes());
                b
            }));
        }
        Self {
            keys,
            values,
            size: c.payload,
        }
    }
    fn value(&self, i: usize, version: u64) -> Vec<u8> {
        let mut v = self.values[i][(version & 1) as usize].clone();
        v[8..16].copy_from_slice(&version.to_le_bytes());
        v
    }
    fn fill_value(&self, out: &mut [u8], i: usize, version: u64) {
        out.copy_from_slice(&self.values[i][(version & 1) as usize]);
        out[8..16].copy_from_slice(&version.to_le_bytes());
    }
    fn check(&self, i: usize, value: Option<&[u8]>, full: bool) -> Result<u64> {
        let v = value.ok_or_else(|| format!("missing key {i}"))?;
        if v.len() != self.size || v[..8] != (i as u64).to_le_bytes() {
            return Err(format!("bad identity key {i}"));
        }
        let version = u64::from_le_bytes(v[8..16].try_into().unwrap());
        let model = &self.values[i][(version & 1) as usize];
        if v[self.size - 1] != model[self.size - 1] || (full && v[16..] != model[16..]) {
            return Err(format!("payload mismatch key {i}"));
        }
        Ok(version)
    }
}
trait Engine: Sync + Sized {
    fn open(c: &Config) -> Result<Self>;
    fn set(&self, key: Key, value: &[u8]) -> Result<()>;
    fn renew(&self, key: Key) -> Result<()>;
    fn read(&self, d: &Data, i: usize, full: bool) -> Result<u64>;
    fn increment(&self, _d: &Data, _i: usize) -> Result<u64> {
        Err("increment unsupported".into())
    }
    fn pair(&self, _d: &Data, _i: usize, _j: usize) -> Result<u64> {
        Err("pair unsupported".into())
    }
}
struct Nazo(DurableStore<Key, Vec<u8>>);
impl Engine for Nazo {
    fn open(c: &Config) -> Result<Self> {
        // The engine choice is resolved only at open/reopen, outside timing.
        // Both Nazo modes execute the same monomorphized measured adapter.
        Ok(Self(if c.engine == "nazo_parallel" {
            #[cfg(feature = "parallel")]
            {
                DurableStore::open_partitioned_with_shards(&c.directory, c.shards).map_err(err)?
            }
            #[cfg(not(feature = "parallel"))]
            {
                return Err("parallel persistence was not compiled into this ELF".into());
            }
        } else if c.engine == "nazo_parallel_aof" {
            DurableStore::open_partitioned_aof_with_shards(&c.directory, c.shards).map_err(err)?
        } else if c.engine == "nazo_aof" {
            DurableStore::open_aof_with_shards(&c.directory, c.shards).map_err(err)?
        } else {
            DurableStore::open_with_shards(&c.directory, c.shards).map_err(err)?
        }))
    }
    fn set(&self, key: Key, value: &[u8]) -> Result<()> {
        drop(self.0.insert(key, value.to_vec()).map_err(err)?);
        Ok(())
    }
    fn renew(&self, key: Key) -> Result<()> {
        self.0
            .set_expiration(&key, Some(Instant::now() + Duration::from_secs(3600)))
            .map_err(err)?
            .then_some(())
            .ok_or_else(|| "missing renewal key".into())
    }
    fn read(&self, d: &Data, i: usize, full: bool) -> Result<u64> {
        self.0
            .read(&d.keys[i], |v| d.check(i, v.map(Vec::as_slice), full))
            .map_err(err)?
    }
    fn increment(&self, d: &Data, i: usize) -> Result<u64> {
        self.0
            .update(d.keys[i], |entry| {
                match d.check(i, entry.map(|e| e.value.as_slice()), false) {
                    Ok(v) => (Change::set(d.value(i, v + 1)), Ok(v + 1)),
                    Err(e) => (Change::Keep, Err(e)),
                }
            })
            .map_err(err)?
    }
    fn pair(&self, d: &Data, i: usize, j: usize) -> Result<u64> {
        self.0
            .transaction([d.keys[i], d.keys[j]], |entries| {
                let a = d.check(i, entries[0].map(|e| e.value.as_slice()), false);
                let b = d.check(j, entries[1].map(|e| e.value.as_slice()), false);
                match (a, b) {
                    (Ok(a), Ok(b)) => (
                        [
                            Change::set(d.value(i, a + 1)),
                            Change::set(d.value(j, b + 1)),
                        ],
                        Ok(a + b + 2),
                    ),
                    (Err(e), _) | (_, Err(e)) => ([Change::Keep, Change::Keep], Err(e)),
                }
            })
            .map_err(err)?
    }
}
struct Kevy(KevyStore);
impl Engine for Kevy {
    fn open(c: &Config) -> Result<Self> {
        Ok(Self(
            KevyStore::open(
                KevyConfig::default()
                    .with_shards(c.shards)
                    .with_ttl_reaper_manual()
                    .with_persist(&c.directory)
                    .with_appendfsync(AppendFsync::Always),
            )
            .map_err(err)?,
        ))
    }
    fn set(&self, key: Key, value: &[u8]) -> Result<()> {
        self.0.set(&key, value).map_err(err)?;
        Ok(())
    }
    fn renew(&self, key: Key) -> Result<()> {
        self.0
            .expire(&key, Duration::from_secs(3600))
            .map_err(err)?
            .then_some(())
            .ok_or_else(|| "missing renewal key".into())
    }
    fn read(&self, d: &Data, i: usize, full: bool) -> Result<u64> {
        self.0
            .get_with(&d.keys[i], |v| d.check(i, v, full))
            .map_err(err)?
    }
}
fn cpu_ns(clock: libc::clockid_t) -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Valid local timespec storage for Linux clock_gettime; no engine internals.
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut ts) }, 0);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}
fn pin(cpu: usize) -> Result<()> {
    if cpu >= libc::CPU_SETSIZE as usize {
        return Err("CPU exceeds CPU_SETSIZE".into());
    }
    // Initialize the whole opaque CPU set and pass its exact size to libc.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(cpu, &mut set);
        if libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) != 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
    }
    Ok(())
}
#[derive(Clone, Copy, Default, Serialize)]
struct Memory {
    rss_kib: Option<u64>,
    pss_kib: Option<u64>,
}
#[derive(Serialize)]
struct MemorySample {
    start_ns: u64,
    end_ns: u64,
    rss_kib: Option<u64>,
    pss_kib: Option<u64>,
}
fn memory() -> Memory {
    let s = fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let get = |key: &str| {
        s.lines()
            .find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse().ok())
    };
    Memory {
        rss_kib: get("Rss:"),
        pss_kib: get("Pss:"),
    }
}
impl Memory {
    fn observe(&mut self, m: Self) {
        self.rss_kib = self.rss_kib.into_iter().chain(m.rss_kib).max();
        self.pss_kib = self.pss_kib.into_iter().chain(m.pss_kib).max();
    }
}
fn hist() -> Histogram<u64> {
    let mut h = Histogram::new_with_bounds(1, 60_000_000_000, 3).unwrap();
    let bins: Vec<_> = h.iter_all().map(|v| v.value_iterated_to()).collect();
    for b in bins {
        h.record(b).unwrap();
    }
    h.reset();
    h
}
fn quantiles(h: &Histogram<u64>) -> Value {
    let q = |p| (!h.is_empty()).then(|| h.value_at_quantile(p));
    let bins: Vec<[u64; 2]> = h
        .iter_recorded()
        .map(|x| {
            [
                h.highest_equivalent(x.value_iterated_to()),
                x.count_at_value(),
            ]
        })
        .collect();
    json!({"samples":h.len(),"p95_ns":q(0.95),"p99_ns":q(0.99),
        "p999_ns":if h.len()>=100000{q(0.999)}else{None},"p999_min_samples":100000,
        "max_ns":(!h.is_empty()).then(||h.max()),"hdr_significant_digits":3,"buckets":bins})
}
struct Counts {
    worker_id: usize,
    roles: [u64; 3],
    delta: Vec<u64>,
    checksum: u64,
    thread_cpu_ns: u64,
    start_ns: u64,
    end_ns: u64,
    threshold_ns: Option<u64>,
    threshold_ordinal: Option<usize>,
    stop_observed_ns: Option<u64>,
    request: Option<[Histogram<u64>; 3]>,
    api: Option<[Histogram<u64>; 3]>,
    error: Option<String>,
}
struct AbortOnExit<'a> {
    aborted: &'a AtomicBool,
    armed: bool,
}
impl Drop for AbortOnExit<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.aborted.store(true, Ordering::Release);
        }
    }
}
fn worker_report(r: &Counts) -> Value {
    json!({"worker_id":r.worker_id,"start_ns":r.start_ns,"end_ns":r.end_ns,
        "roles":r.roles,"actual_operations":r.roles.iter().sum::<u64>(),
        "threshold_ns":r.threshold_ns,"threshold_ordinal":r.threshold_ordinal,
        "stop_observed_ns":r.stop_observed_ns,"thread_cpu_ns":r.thread_cpu_ns,"error":r.error})
}
fn run<E: Engine>(c: &Config, d: &Data) -> Result<Value> {
    let engine = E::open(c)?;
    for i in 0..c.keys {
        engine.set(d.keys[i], &d.value(i, 0))?;
    }
    for i in 0..c.keys {
        if engine.read(d, i, true)? != 0 {
            return Err("bad preload".into());
        }
    }
    let ready = Barrier::new(c.threads + 1);
    let go = Barrier::new(c.threads + 1);
    let start = OnceLock::new();
    let aborted = AtomicBool::new(false);
    let thresholds = AtomicUsize::new(0);
    let common_stop = AtomicU64::new(0);
    let (tx, rx) = mpsc::channel();
    let mut peak = Memory::default();
    let mut samples = 0;
    let mut sample_bounds = Vec::new();
    let mut sample_values = Vec::new();
    let mut counts = Vec::new();
    let (cpu, wall_cpu_window, before, after, process_cpu_before, process_cpu_after) =
        std::thread::scope(|scope| -> Result<_> {
            let mut handles = Vec::new();
            for worker in 0..c.threads {
                let (tx, ready, go, start, engine, aborted, thresholds, common_stop) = (
                    tx.clone(),
                    &ready,
                    &go,
                    &start,
                    &engine,
                    &aborted,
                    &thresholds,
                    &common_stop,
                );
                handles.push(scope.spawn(move || {
                    let mut abort_guard = AbortOnExit {
                        aborted,
                        armed: true,
                    };
                    let mut r = Counts {
                        worker_id: worker,
                        roles: [0; 3],
                        delta: Vec::new(),
                        checksum: 0,
                        thread_cpu_ns: 0,
                        start_ns: 0,
                        end_ns: 0,
                        threshold_ns: None,
                        threshold_ordinal: None,
                        stop_observed_ns: None,
                        request: None,
                        api: None,
                        error: None,
                    };
                    let mut rng = Rng(c
                        .seed
                        .wrapping_add((worker as u64).wrapping_mul(0xD1B54A32D192ED03)));
                    let mut request_buffer = Vec::new();
                    // A setup panic still participates in both barriers. Otherwise
                    // its peers could wait forever before they can observe abort.
                    let setup = catch_unwind(AssertUnwindSafe(|| {
                        if c.fault_kind == "setup-panic" && c.fault_worker == worker {
                            panic!("injected worker setup panic");
                        }
                        r.delta = vec![0; c.keys];
                        r.request = (c.pass == "latency").then(|| std::array::from_fn(|_| hist()));
                        r.api = (c.pass == "latency").then(|| std::array::from_fn(|_| hist()));
                        request_buffer.resize(c.payload, 0);
                        if !c.cpus.is_empty() {
                            r.error = pin(c.cpus[worker]).err();
                        }
                    }));
                    if setup.is_err() {
                        r.error = Some("worker setup panic".into());
                    }
                    if r.error.is_some() {
                        aborted.store(true, Ordering::Release);
                    }
                    ready.wait();
                    go.wait();
                    let begin: Instant = *start.get().unwrap();
                    let cpu_start = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
                    r.start_ns = begin.elapsed().as_nanos() as u64;
                    let outcome = catch_unwind(AssertUnwindSafe(|| {
                        let mut step = 0;
                        loop {
                            if r.error.is_some() || aborted.load(Ordering::Acquire) {
                                if r.error.is_none() {
                                    r.error = Some("peer worker aborted".into());
                                }
                                break;
                            }
                            if c.stop_mode == "fixed" && step == c.operations_per_thread {
                                break;
                            }
                            if c.stop_mode == "keep-callers"
                                && r.threshold_ns.is_some()
                                && common_stop.load(Ordering::Acquire) != 0
                            {
                                r.stop_observed_ns = Some(begin.elapsed().as_nanos() as u64);
                                break;
                            }
                            if c.fault_worker == worker && step == c.fault_after {
                                match c.fault_kind.as_str() {
                                    "panic" => panic!("injected worker request panic"),
                                    "error" | "cancel" => {
                                        r.error = Some(format!("injected worker {}", c.fault_kind));
                                        aborted.store(true, Ordering::Release);
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                            let request_start = (c.pass == "latency").then(Instant::now);
                            let role = match c.work.as_str() {
                                "changing_write" | "ttl" => 1,
                                "mixed20" => usize::from((step + worker) % 5 == 0),
                                "mixed50" => (step + worker) & 1,
                                "mixed_tx" => match (step + worker) & 3 {
                                    0 => 1,
                                    1 => 2,
                                    _ => 0,
                                },
                                _ => unreachable!(),
                            };
                            let random = rng.next() as usize;
                            let i = if role == 1 && c.work != "mixed_tx" {
                                worker
                                    + (random % ((c.keys + c.threads - 1 - worker) / c.threads))
                                        * c.threads
                            } else {
                                random % c.keys
                            };
                            let j = if role == 2 {
                                (i + 1 + (rng.next() as usize % (c.keys - 1))) % c.keys
                            } else {
                                i
                            };
                            // Both engines receive the same reusable borrowed request
                            // buffer. Nazo's required ownership clone is charged inside
                            // its adapter; Kevy uses its shortest public borrowed set.
                            if role == 1 && c.work != "mixed_tx" && c.work != "ttl" {
                                d.fill_value(&mut request_buffer, i, r.delta[i] + 1);
                            }
                            let api_start = (c.pass == "latency").then(Instant::now);
                            let outcome = match role {
                                0 => engine.read(d, i, false),
                                1 if c.work == "mixed_tx" => engine.increment(d, i),
                                1 if c.work == "ttl" => engine.renew(d.keys[i]).map(|()| 0),
                                1 => engine.set(d.keys[i], &request_buffer).map(|()| 0),
                                2 => engine.pair(d, i, j),
                                _ => unreachable!(),
                            };
                            let api_elapsed = api_start.map(|t| t.elapsed().as_nanos() as u64);
                            let request_elapsed =
                                request_start.map(|t| t.elapsed().as_nanos() as u64);
                            match outcome {
                                Ok(v) => r.checksum = r.checksum.wrapping_add(black_box(v)),
                                Err(e) => {
                                    r.error = Some(e);
                                    aborted.store(true, Ordering::Release);
                                    break;
                                }
                            }
                            if let (Some(h), Some(ns)) = (&mut r.api, api_elapsed) {
                                h[role].record(ns.max(1)).unwrap();
                            }
                            if let (Some(h), Some(ns)) = (&mut r.request, request_elapsed) {
                                h[role].record(ns.max(1)).unwrap();
                            }
                            r.roles[role] += 1;
                            if role > 0 && c.work != "ttl" {
                                r.delta[i] += 1;
                                if role == 2 {
                                    r.delta[j] += 1;
                                }
                            }
                            step += 1;
                            if step == c.operations_per_thread {
                                r.threshold_ns = Some(begin.elapsed().as_nanos() as u64);
                                let ordinal = thresholds.fetch_add(1, Ordering::AcqRel) + 1;
                                r.threshold_ordinal = Some(ordinal);
                                if c.stop_mode == "keep-callers" && ordinal == c.threads {
                                    // Publish the timestamp as the stop flag, after
                                    // every worker's successful calls and ledger reached N.
                                    common_stop.store(
                                        begin.elapsed().as_nanos() as u64,
                                        Ordering::Release,
                                    );
                                }
                            }
                        }
                    }));
                    if outcome.is_err() {
                        r.error = Some("worker request panic".into());
                        aborted.store(true, Ordering::Release);
                    }
                    r.thread_cpu_ns = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID) - cpu_start;
                    r.end_ns = begin.elapsed().as_nanos() as u64;
                    let succeeded = r.error.is_none();
                    tx.send(r).unwrap();
                    if succeeded {
                        abort_guard.armed = false;
                    }
                }));
            }
            drop(tx);
            ready.wait();
            let before = memory();
            let observer = route_study_marker();
            if let Some(observer) = observer {
                unsafe { observer(1) };
            }
            let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
            let started = Instant::now();
            start.set(started).unwrap();
            go.wait();
            let mut observe = |peak: &mut Memory| {
                let began = started.elapsed().as_nanos() as u64;
                let m = memory();
                let ended = started.elapsed().as_nanos() as u64;
                sample_bounds.push([began, ended]);
                sample_values.push(MemorySample {
                    start_ns: began,
                    end_ns: ended,
                    rss_kib: m.rss_kib,
                    pss_kib: m.pss_kib,
                });
                peak.observe(m);
                samples += 1;
                m
            };
            observe(&mut peak);
            while counts.len() < c.threads {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(r) => counts.push(r),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        observe(&mut peak);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("worker channel disconnected".into());
                    }
                }
            }
            for h in handles {
                h.join().map_err(|_| "worker panic".to_owned())?;
            }
            let after = observe(&mut peak);
            let cpu_end = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
            if let Some(observer) = observer {
                unsafe { observer(0) };
            }
            let cpu = cpu_end - cpu_start;
            let wall = started.elapsed().as_nanos() as u64;
            Ok((cpu, wall, before, after, cpu_start, cpu_end))
        })?;
    if aborted.load(Ordering::Acquire) || counts.iter().any(|r| r.error.is_some()) {
        eprintln!(
            "{}",
            json!({"kind":"worker_abort","data_valid":false,
            "aborted":aborted.load(Ordering::Acquire),"completed_workers":counts.len(),
            "thresholds_reached":thresholds.load(Ordering::Acquire),
            "common_stop_ns":common_stop.load(Ordering::Acquire),
            "workers":counts.iter().map(worker_report).collect::<Vec<_>>() })
        );
        return Err("worker failure or cancellation; success oracle and ranking suppressed".into());
    }
    let mut expected = vec![0; c.keys];
    let mut roles = [0u64; 3];
    let mut request: [Histogram<u64>; 3] = std::array::from_fn(|_| hist());
    let mut api: [Histogram<u64>; 3] = std::array::from_fn(|_| hist());
    let mut worker_cpu = 0;
    let mut checksum = 0u64;
    let wall = counts.iter().map(|r| r.end_ns).max().unwrap();
    let first_end = counts.iter().map(|r| r.end_ns).min().unwrap();
    let first_threshold = counts.iter().filter_map(|r| r.threshold_ns).min();
    let last_threshold = counts.iter().filter_map(|r| r.threshold_ns).max();
    let common_stop_ns = match common_stop.load(Ordering::Acquire) {
        0 => None,
        ns => Some(ns),
    };
    if thresholds.load(Ordering::Acquire) != c.threads
        || counts
            .iter()
            .any(|r| r.roles.iter().sum::<u64>() < c.operations_per_thread as u64)
        || (c.stop_mode == "keep-callers"
            && (common_stop_ns.is_none() || counts.iter().any(|r| r.stop_observed_ns.is_none())))
    {
        return Err("incomplete worker thresholds or common stop".into());
    }
    let mut per_worker: Vec<Value> = counts.iter().map(worker_report).collect();
    per_worker.sort_by_key(|r| r["worker_id"].as_u64().unwrap());
    for r in counts {
        for (i, v) in r.delta.into_iter().enumerate() {
            expected[i] += v;
        }
        for (i, v) in r.roles.into_iter().enumerate() {
            roles[i] += v;
        }
        worker_cpu += r.thread_cpu_ns;
        checksum = checksum.wrapping_add(r.checksum);
        if let Some(h) = r.request {
            for (a, b) in request.iter_mut().zip(h) {
                a.add(&b).map_err(err)?;
            }
        }
        if let Some(h) = r.api {
            for (a, b) in api.iter_mut().zip(h) {
                a.add(&b).map_err(err)?;
            }
        }
    }
    let operations: u64 = roles.iter().sum();
    if c.stop_mode == "fixed" && operations != (c.threads * c.operations_per_thread) as u64 {
        return Err("incomplete run".into());
    }
    if c.pass == "latency"
        && (0..3).any(|i| request[i].len() != roles[i] || api[i].len() != roles[i])
    {
        return Err("histogram count mismatch".into());
    }
    for (i, &version) in expected.iter().enumerate() {
        if engine.read(d, i, true)? != version {
            return Err(format!("live oracle mismatch key {i}, expected {version}"));
        }
    }
    drop(engine);
    let (wal_bytes, allocated_bytes) = file_bytes(&c.directory).map_err(err)?;
    let recovery_start = Instant::now();
    let recovered = E::open(c)?;
    let recovery_ns = recovery_start.elapsed().as_nanos() as u64;
    for (i, &version) in expected.iter().enumerate() {
        if recovered.read(d, i, true)? != version {
            return Err(format!(
                "recovered oracle mismatch key {i}, expected {version}"
            ));
        }
    }
    drop(recovered);
    let logical_mutations: u64 = expected.iter().sum();
    if c.work != "ttl" && logical_mutations != roles[1] + 2 * roles[2] {
        return Err("mutation ledger mismatch".into());
    }
    let role_names = ["read", "write", "transaction"];
    let per_role:Value=role_names.into_iter().enumerate().map(|(i,name)|
        (name.to_owned(),json!({"operations":roles[i],"request":quantiles(&request[i]),"api":quantiles(&api[i])}))).collect();
    let report = json!({"config":c,"operations":operations,"logical_mutations":logical_mutations,
        "deadline_updates":if c.work=="ttl" {roles[1]} else {0},
        "worker_service_wall_ns":wall,"cpu_window_wall_ns":wall_cpu_window,"process_cpu_ns":cpu,
        "process_cpu_before_ns":process_cpu_before,"process_cpu_after_ns":process_cpu_after,
        "first_worker_end_ns":first_end,"last_worker_end_ns":wall,"drain_tail_ns":wall-first_end,
        "drain_tail_fraction":(wall-first_end)as f64/wall as f64,"workers":per_worker,
        "service_end_to_cpu_end_ns":wall_cpu_window.saturating_sub(wall),
        "stop":{"mode":c.stop_mode,"minimum_operations_per_worker":c.operations_per_thread,
            "thresholds_reached":thresholds.load(Ordering::Acquire),"first_threshold_ns":first_threshold,
            "last_threshold_ns":last_threshold,"common_stop_ns":common_stop_ns,
            "common_stop_drain_ns":common_stop_ns.map(|ns|wall-ns),
            "common_stop_drain_fraction":common_stop_ns.map(|ns|(wall-ns)as f64/wall as f64),
            "aborted":false,"tail_kind":"last in-flight requests after common stop, not the interval after first threshold"},
        "worker_cpu_ns":worker_cpu,"cpu_ns_op":cpu as f64/operations as f64,"worker_cpu_ns_op":worker_cpu as f64/operations as f64,
        "ops_s":operations as f64*1e9/wall as f64,"mean_cpu_cores":cpu as f64/wall_cpu_window as f64,
        "memory_before":before,"memory_after":after,"sampled_peak":peak,"memory_sample_count":samples,
        "memory_sample_interval_ms":20,"memory_samples_bounds_ns":sample_bounds,
        "memory_samples":sample_values,
        "memory_first_sample_ns":sample_bounds.first().map(|x|x[0]),
        "memory_last_sample_ns":sample_bounds.last().map(|x|x[1]),
        "memory_max_interval_ns":sample_bounds.windows(2).map(|w|w[1][0]-w[0][0]).max(),
        "checksum":checksum,"roles":per_role,"wal_bytes":wal_bytes,"allocated_bytes":allocated_bytes,
        "recovery_ns":recovery_ns,
        "oracle":{"live_full_payload_keys":c.keys,"recovered_full_payload_keys":c.keys,
            "exact_version_counters":true,"logical_mutation_count":logical_mutations,"clean_reopen":true,"sigkill":false},
        "measurement":{"cpu_scope":"whole process from barrier release through joins; includes caller generation, verification headers, histograms and 20ms resource sampling",
            "request_latency":"key choice + shared request-buffer fill/stamp + public API adapter including required ownership clone, callback and Drop; excludes histogram/ledger bookkeeping",
            "api_latency":"public API adapter including required ownership clone, callback and Drop; shared request-buffer generation excluded for direct writes",
            "closed_loop":true,"fixed_work_scope":if c.stop_mode=="fixed" {"total fixed work divided by last worker completion; concurrency decreases after the first worker finishes"}
                else {"all callers keep issuing real requests after N until every caller reached N; total actual completed work divided by last completion; final in-flight drain retained"},
            "latency_population":if c.stop_mode=="fixed" {"all actual requests in fixed per-worker work"}
                else {"all actual requests, including extra requests after individual threshold; faster callers contribute more samples; no equal-caller weighting"},
            "memory_peak_scope":"samples after go and before CPU end, including final joined-worker sample; memory_before is separate and excluded from peak",
            "warmup":"preload plus full live validation; no separate timed warmup",
            "hash":"default RandomState per store; runtime seed and shard collisions are not forced identical",
            "transaction_routing":"two distinct keys with default sharding; benchmark does not expose or force shard IDs",
            "read_checks":"identity, version, payload length and final byte inside API; every byte checked outside timing before and after reopen",
            "payload_input":"same reused mutable request buffer generated for both; Nazo required ownership clone charged, Kevy shortest borrowed set retains its internal copy"},
        "cleanup":"own newly created data directory removed after full recovery verification","data_valid":true});
    fs::remove_dir_all(&c.directory).map_err(err)?;
    Ok(report)
}

fn file_bytes(path: &std::path::Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let (mut logical, mut allocated) = (0, 0);
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        let (bytes, blocks) = if metadata.is_dir() {
            file_bytes(&entry.path())?
        } else {
            (metadata.len(), metadata.blocks() * 512)
        };
        logical += bytes;
        allocated += blocks;
    }
    Ok((logical, allocated))
}
fn route_study_marker() -> Option<unsafe extern "C" fn(libc::c_int)> {
    let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_cnext_probe".as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe {
            std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::c_int)>(ptr)
        })
    }
}

fn main() {
    let result = (|| {
        let c = Config::parse()?;
        let d = Data::new(&c);
        match c.engine.as_str() {
            "nazo" | "nazo_parallel" | "nazo_aof" | "nazo_parallel_aof" => run::<Nazo>(&c, &d),
            "kevy" => run::<Kevy>(&c, &d),
            _ => unreachable!(),
        }
    })();
    match result {
        Ok(r) => println!("{}", serde_json::to_string(&r).unwrap()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
