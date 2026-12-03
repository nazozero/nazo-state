//! Linux benchmark for visible writes, background drain and verified reload.
use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

mod candidate;

enum Db {
    Memory(nazo_state::Store<Vec<u8>, Vec<u8>>),
    Write(nazo_state::WriteStore<Vec<u8>, Vec<u8>>),
    Candidate(candidate::Backend),
}

#[derive(Clone, Copy)]
struct Profile {
    keys: usize,
    bytes: usize,
    ops_per_writer: usize,
    shards: usize,
    rotation_bytes: u64,
}

impl Profile {
    fn named(s: &str) -> Self {
        match s {
            "hot" => Self {
                keys: 256,
                bytes: 64,
                ops_per_writer: 32_768,
                shards: 4,
                rotation_bytes: 256 << 10,
            },
            "rotate" => Self {
                keys: 4096,
                bytes: 4096,
                ops_per_writer: 8192,
                shards: 8,
                rotation_bytes: 4 << 20,
            },
            "sparse" => Self {
                keys: 4096,
                bytes: 4096,
                ops_per_writer: 128,
                shards: 8,
                rotation_bytes: 4 << 20,
            },
            "paced" => Self {
                keys: 512,
                bytes: 4096,
                ops_per_writer: 4096,
                shards: 8,
                rotation_bytes: 512 << 10,
            },
            "pressure" => Self {
                keys: 256,
                bytes: 4096,
                ops_per_writer: 8192,
                shards: 4,
                rotation_bytes: 256 << 10,
            },
            _ => panic!("unknown profile"),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct BackendStats {
    snapshots: u64,
    full: u64,
    wal_records: u64,
    wal_syncs: u64,
    pending: u64,
    peak_pending: u64,
    peak_pending_bytes: u64,
}

impl Db {
    fn open(path: &Path, arm: &str, p: Profile) -> Self {
        match arm {
            "memory" => Self::Memory(nazo_state::Store::with_shards(0, p.shards)),
            "write" => Self::Write(
                nazo_state::WriteStore::open_bytes_with_shards_and_clock(
                    path,
                    p.shards,
                    nazo_state::FixedClock::new(),
                )
                .unwrap(),
            ),
            _ => Self::Candidate(candidate::Backend::open(path, arm, p)),
        }
    }

    fn submit(&self, key: Vec<u8>, value: Vec<u8>) -> Result<(), ()> {
        match self {
            Self::Memory(db) => {
                db.insert(key, value);
                Ok(())
            }
            Self::Write(db) => {
                db.insert(key, value).unwrap();
                Ok(())
            }
            Self::Candidate(db) => db.submit(key, value),
        }
    }

    fn expect(&self, key: &[u8], expected: &[u8]) {
        let check = |v: Option<&Vec<u8>>| assert_eq!(v.map(Vec::as_slice), Some(expected));
        match self {
            Self::Memory(db) => db.read(key, check),
            Self::Write(db) => db.read(key, check).unwrap(),
            Self::Candidate(db) => db.expect(key, expected),
        }
    }

    fn os_drain(&self) {
        if let Self::Candidate(db) = self {
            db.os_drain();
        }
        // Production Write already passed the complete frame to the OS before returning.
    }

    fn fence(&self) {
        match self {
            Self::Memory(_) => (),
            Self::Write(db) => db.written_prefix().unwrap().sync().unwrap(),
            Self::Candidate(db) => db.fence(),
        }
    }

    fn persistent(&self) -> bool {
        match self {
            Self::Memory(_) => false,
            Self::Write(_) => true,
            Self::Candidate(db) => db.persistent(),
        }
    }

    fn shard(&self, _key: &[u8]) -> usize {
        match self {
            Self::Candidate(db) => db.shard(_key),
            _ => 0,
        }
    }

    fn stamp(&self, _shard: usize) -> u64 {
        match self {
            Self::Candidate(db) => db.stamp(_shard),
            _ => 0,
        }
    }

    fn close(self) {
        if let Self::Candidate(db) = self {
            db.close();
        }
    }

    fn stats(&self) -> BackendStats {
        match self {
            Self::Candidate(db) => db.stats(),
            _ => BackendStats::default(),
        }
    }
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
}
fn cpu_ns() -> u64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    (t.sec * 1_000_000_000 + t.nsec) as u64
}

fn proc_value(path: &str, key: &str) -> u64 {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn file_bytes(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    fs::read_dir(path)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            if e.file_type().unwrap().is_dir() {
                file_bytes(&e.path())
            } else {
                e.metadata().unwrap().len()
            }
        })
        .sum()
}

fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn key(k: usize) -> Vec<u8> {
    mix(k as u64).to_le_bytes().to_vec()
}
fn value(mut v: Vec<u8>, key: usize, revision: u64) -> Vec<u8> {
    v[..8].copy_from_slice(&(key as u64).to_le_bytes());
    v[8..16].copy_from_slice(&revision.to_le_bytes());
    v
}
fn index(seq: usize, writer: usize, seed: u64, p: Profile) -> usize {
    (mix((seq as u64) ^ seed.wrapping_add(writer as u64 * 1237)) as usize % (p.keys / WRITERS))
        * WRITERS
        + writer
}

const WRITERS: usize = 4;
#[derive(Default)]
struct Worker {
    attempts_full: u64,
    writes_retried: u64,
    thread_wchar: u64,
    thread_syscw: u64,
    logical: Vec<u64>,
    last_attempt: Vec<u64>,
    during: Vec<u64>,
    outside: Vec<u64>,
    scheduled: Vec<u64>,
    admission_lag: Vec<u64>,
}

fn latency(prefix: &str, mut v: Vec<u64>) {
    v.sort_unstable();
    println!("{prefix}_n\t{}", v.len());
    if !v.is_empty() {
        let q = |n: usize, d: usize| v[(v.len() * n).div_ceil(d) - 1];
        println!(
            "{prefix}_p95_ns\t{}\n{prefix}_p99_ns\t{}\n{prefix}_max_ns\t{}",
            q(95, 100),
            q(99, 100),
            v[v.len() - 1]
        );
        if v.len() >= 10_000 {
            println!("{prefix}_p999_ns\t{}", q(999, 1000));
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(args.len(), 5, "ARM PROFILE EMPTY_PATH SEED TIMED");
    let (arm, name, path) = (&args[0], &args[1], Path::new(&args[2]));
    assert!(!path.exists(), "fresh path required");
    let seed: u64 = args[3].parse().unwrap();
    let timed = args[4] == "yes";
    let p = Profile::named(name);
    let extra_sync = std::env::var_os("NAZO_BENCH_OS_ONLY").is_none();
    let all: Vec<Vec<u8>> = (0..256u64)
        .map(|t| {
            let mut bytes = Vec::with_capacity(p.bytes);
            for n in 0..p.bytes / 8 {
                bytes.extend_from_slice(&mix(seed ^ t.rotate_left(19) ^ n as u64).to_le_bytes());
            }
            bytes
        })
        .collect();
    let db = Db::open(path, arm, p);
    for k in 0..p.keys {
        while db
            .submit(key(k), value(all[k % all.len()].clone(), k, 0))
            .is_err()
        {
            thread::yield_now();
        }
    }
    if extra_sync {
        db.fence();
    } else {
        db.os_drain();
    }
    let initial_bytes = file_bytes(path);
    let before = db.stats();
    let gate = Barrier::new(WRITERS + 1);
    let started = Instant::now();
    let paced = name == "paced";
    let schedule_origin = started + Duration::from_millis(10);
    let cpu = cpu_ns();
    let io0 = proc_value("/proc/self/io", "write_bytes:");
    let wc0 = proc_value("/proc/self/io", "wchar:");
    let results = thread::scope(|scope| {
        let mut threads = Vec::new();
        for w in 0..WRITERS {
            let (db, all, gate) = (&db, &all, &gate);
            threads.push(
                thread::Builder::new()
                    .name(format!("app-write-{w}"))
                    .spawn_scoped(scope, move || {
                        let mut out = Worker::default();
                        if timed {
                            out.logical.reserve(p.ops_per_writer);
                            out.last_attempt.reserve(p.ops_per_writer);
                        }
                        let wc = proc_value("/proc/thread-self/io", "wchar:");
                        let sc = proc_value("/proc/thread-self/io", "syscw:");
                        gate.wait();
                        for seq in 0..p.ops_per_writer {
                            let due = if paced {
                                let t = schedule_origin
                                    + Duration::from_micros((seq * 100 + w * 25) as u64);
                                if let Some(wait) = t.checked_duration_since(Instant::now()) {
                                    thread::sleep(wait);
                                }
                                Some(t)
                            } else {
                                None
                            };
                            let k = index(seq, w, seed, p);
                            let build =
                                || (key(k), value(all[k % all.len()].clone(), k, seq as u64 + 1));
                            let (key, value) = build();
                            let id = if timed { db.shard(&key) } else { 0 };
                            let (mut owned, shared) = match (arm.as_str(), db) {
                                ("shared", Db::Candidate(engine)) => (
                                    None,
                                    Some((engine, Arc::<[u8]>::from(key), Arc::new(value))),
                                ),
                                _ => (Some((key, value)), None),
                            };
                            let before = if timed { db.stamp(id) } else { 0 };
                            let start = timed.then(Instant::now);
                            let mut attempt_start = start;
                            let mut retried = false;
                            loop {
                                let result = if let Some((engine, key, value)) = &shared {
                                    engine.submit_shared(key, value)
                                } else {
                                    let (key, value) = owned.take().unwrap();
                                    db.submit(key, value)
                                };
                                if result.is_ok() {
                                    break;
                                }
                                out.attempts_full += 1;
                                retried = true;
                                thread::yield_now();
                                if shared.is_none() {
                                    owned = Some(build());
                                }
                                attempt_start = timed.then(Instant::now);
                            }
                            if retried {
                                out.writes_retried += 1;
                            }
                            if let Some(start) = start {
                                let end = Instant::now();
                                let total = end.duration_since(start).as_nanos() as u64;
                                if let Some(due) = due {
                                    out.admission_lag
                                        .push(start.duration_since(due).as_nanos() as u64);
                                    out.scheduled
                                        .push(end.duration_since(due).as_nanos() as u64);
                                }
                                let accepted =
                                    end.duration_since(attempt_start.unwrap()).as_nanos() as u64;
                                let after = db.stamp(id);
                                out.logical.push(total);
                                out.last_attempt.push(accepted);
                                // Phase sampling brackets this interval by two cheap, per-shard probes.
                                // The comparison includes start/finish transitions and entire intervening saves.
                                if before & 1 != 0 || before != after {
                                    out.during.push(total);
                                } else {
                                    out.outside.push(total);
                                }
                            }
                        }
                        out.thread_wchar = proc_value("/proc/thread-self/io", "wchar:") - wc;
                        out.thread_syscw = proc_value("/proc/thread-self/io", "syscw:") - sc;
                        out
                    })
                    .unwrap(),
            );
        }
        gate.wait();
        threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    let writes = started.elapsed();
    let submitted_stats = db.stats();
    let drain = Instant::now();
    db.os_drain();
    let drain_ns = drain.elapsed().as_nanos() as u64;
    let total_ns = started.elapsed().as_nanos() as u64;
    let window_cpu_ns = cpu_ns() - cpu;
    let io = proc_value("/proc/self/io", "write_bytes:") - io0;
    let wc = proc_value("/proc/self/io", "wchar:") - wc0;
    let at_sync = Instant::now();
    if extra_sync {
        db.fence();
    }
    let sync_ns = at_sync.elapsed().as_nanos() as u64;
    let through_sync_ns = started.elapsed().as_nanos() as u64;
    let through_sync_cpu_ns = cpu_ns() - cpu;
    let through_sync_io = proc_value("/proc/self/io", "write_bytes:") - io0;
    let after = db.stats();
    let final_bytes = file_bytes(path);
    let mut expected = vec![0u64; p.keys];
    for w in 0..WRITERS {
        for seq in 0..p.ops_per_writer {
            expected[index(seq, w, seed, p)] = seq as u64 + 1;
        }
    }
    let check = |db: &Db| {
        for (k, v) in expected.iter().enumerate() {
            db.expect(&key(k), &value(all[k % all.len()].clone(), k, *v));
        }
    };
    check(&db);
    let persistent = db.persistent();
    let at_close = Instant::now();
    db.close();
    let close_ns = at_close.elapsed().as_nanos() as u64;
    let through_close_ns = started.elapsed().as_nanos() as u64;
    let through_close_cpu_ns = cpu_ns() - cpu;
    let closed_kernel_bytes = proc_value("/proc/self/io", "write_bytes:") - io0;
    let closed_file_bytes = file_bytes(path);
    let mut reopened = 0;
    if persistent {
        let start = Instant::now();
        let db = Db::open(path, arm, p);
        reopened = start.elapsed().as_nanos() as u64;
        check(&db);
        db.close();
    }
    let mut all_out = Worker::default();
    for w in results {
        all_out.attempts_full += w.attempts_full;
        all_out.writes_retried += w.writes_retried;
        all_out.thread_wchar += w.thread_wchar;
        all_out.thread_syscw += w.thread_syscw;
        all_out.logical.extend(w.logical);
        all_out.last_attempt.extend(w.last_attempt);
        all_out.during.extend(w.during);
        all_out.outside.extend(w.outside);
        all_out.scheduled.extend(w.scheduled);
        all_out.admission_lag.extend(w.admission_lag);
    }
    if arm != "write" {
        assert_eq!(all_out.thread_syscw, 0, "foreground thread issued writes");
        assert_eq!(all_out.thread_wchar, 0, "foreground thread wrote data");
    }
    assert_eq!(
        all_out.attempts_full,
        after.full - before.full,
        "queue rejection accounting"
    );
    if matches!(arm.as_str(), "default" | "rotate" | "pressure" | "shared") {
        assert_eq!(
            after.wal_records - before.wal_records,
            (WRITERS * p.ops_per_writer) as u64
        );
    }
    for (label, v) in [
        ("operations", (WRITERS * p.ops_per_writer) as u64),
        ("shards", p.shards as u64),
        ("timed", u64::from(timed)),
        ("completed_full_retries", all_out.attempts_full),
        ("logical_writes_retried", all_out.writes_retried),
        ("writer_wchar", all_out.thread_wchar),
        ("writer_syscw", all_out.thread_syscw),
        ("submit_ns", writes.as_nanos() as u64),
        ("drain_ns", drain_ns),
        ("through_drain_ns", total_ns),
        ("explicit_sync_ns", sync_ns),
        ("through_sync_ns", through_sync_ns),
        ("through_sync_cpu_ns", through_sync_cpu_ns),
        ("through_sync_kernel_bytes", through_sync_io),
        ("cpu_ns", window_cpu_ns),
        ("close_ns", close_ns),
        ("through_close_ns", through_close_ns),
        ("through_close_cpu_ns", through_close_cpu_ns),
        ("through_close_kernel_bytes", closed_kernel_bytes),
        ("closed_file_bytes", closed_file_bytes),
        ("kernel_write_bytes", io),
        ("wchar", wc),
        ("snapshots", after.snapshots - before.snapshots),
        (
            "snapshots_through_submit",
            submitted_stats.snapshots - before.snapshots,
        ),
        ("pending_sample_after_submit", submitted_stats.pending),
        ("wal_records", after.wal_records - before.wal_records),
        ("wal_syncs", after.wal_syncs - before.wal_syncs),
        ("max_shard_peak_pending", after.peak_pending),
        ("max_shard_peak_pending_bytes", after.peak_pending_bytes),
        ("initial_bytes", initial_bytes),
        ("final_bytes", final_bytes),
        ("reopen_ns", reopened),
        ("rss_kib", proc_value("/proc/self/status", "VmHWM:")),
        ("keys_checked", p.keys as u64),
        (
            "reopened_keys_checked",
            if persistent { p.keys as u64 } else { 0 },
        ),
        ("value_bytes", p.bytes as u64),
    ] {
        println!("{label}\t{v}");
    }
    if timed {
        latency("e2e", all_out.logical);
        latency("accepted", all_out.last_attempt);
        latency("snapshot", all_out.during);
        latency("outside", all_out.outside);
        if paced {
            latency("scheduled", all_out.scheduled);
            latency("admission_lag", all_out.admission_lag);
        }
    }
}
