//! Finite same-process mechanism diagnostic, not a final performance acceptance.
#[allow(dead_code)]
#[path = "../sources/baseline.rs"]
mod baseline_a;
#[allow(dead_code)]
#[path = "../sources/baseline.rs"]
mod baseline_c;
#[allow(dead_code)]
#[path = "../sources/candidate.rs"]
mod candidate_b;

use serde_json::json;
use std::collections::hash_map::RandomState;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Barrier,
    atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
};
use std::time::Instant;

type Key = [u8; 16];
type Value = [u64; 8];
const MIX: u64 = 0x9e3779b97f4a7c15;
const WRITE_BIT: u32 = 1 << 31;

fn key(index: usize) -> Key {
    let mut result = [0; 16];
    result[..8].copy_from_slice(&(index as u64).to_le_bytes());
    result[8..].copy_from_slice(&0x4e415a4f5f343243u64.to_le_bytes());
    result
}
fn value(index: usize, counter: u64) -> Value {
    let tag = (index as u64).wrapping_mul(MIX);
    [
        counter,
        index as u64,
        counter ^ tag,
        counter.rotate_left(17) ^ tag,
        counter.wrapping_add(tag),
        !counter ^ tag,
        counter.rotate_right(11) ^ tag,
        counter.wrapping_mul(MIX) ^ tag,
    ]
}
fn consume(v: &Value) -> u64 {
    v[0] ^ v[7]
}
fn fold(acc: u64, item: u64) -> u64 {
    acc.rotate_left(7) ^ item.wrapping_mul(MIX)
}
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(MIX);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

trait Engine: Sync {
    fn insert(&self, key: Key, value: Value) -> Option<Value>;
    fn get(&self, key: &Key) -> Value;
    fn read_word(&self, key: &Key) -> u64;
    fn tx2(&self, keys: [Key; 2], indices: [usize; 2]) -> u64;
    fn layout(&self) -> Vec<(usize, usize, usize, usize)>;
}
macro_rules! engine {
    ($name:ident, $module:ident) => {
        struct $name($module::Store<Key, Value>);
        impl $name {
            fn new(keys: usize, shards: usize, hasher: RandomState) -> Self {
                Self($module::Store::with_hasher_and_shards(keys, shards, hasher))
            }
        }
        impl Engine for $name {
            #[inline(always)]
            fn insert(&self, key: Key, value: Value) -> Option<Value> {
                self.0.insert(key, value)
            }
            #[inline(always)]
            fn get(&self, key: &Key) -> Value {
                self.0.read(key, |v| *v.expect("present key"))
            }
            #[inline(always)]
            fn read_word(&self, key: &Key) -> u64 {
                self.0.read(key, |v| consume(v.expect("present key")))
            }
            #[inline(always)]
            fn tx2(&self, keys: [Key; 2], indices: [usize; 2]) -> u64 {
                self.0
                    .transaction(keys, |entries| {
                        let a = entries[0].expect("first key").value[0];
                        let b = entries[1].expect("second key").value[0];
                        (
                            [
                                $module::Change::set(value(indices[0], a.wrapping_add(1))),
                                $module::Change::set(value(indices[1], b.wrapping_sub(1))),
                            ],
                            a ^ b.rotate_left(13),
                        )
                    })
                    .expect("distinct keys")
            }
            fn layout(&self) -> Vec<(usize, usize, usize, usize)> {
                let mut out = Vec::new();
                for (shard_id, shard) in self.0.shards.iter().enumerate() {
                    let table = shard.0.read();
                    for entry in table.entries.iter() {
                        let index = u64::from_le_bytes(entry.key[..8].try_into().unwrap()) as usize;
                        let bucket = table
                            .entries
                            .find_bucket_index(entry.hash, |e| e.key == entry.key)
                            .unwrap();
                        out.push((index, shard_id, bucket, table.entries.capacity()));
                    }
                }
                out.sort_unstable();
                out
            }
        }
    };
}
engine!(A, baseline_a);
engine!(C, baseline_c);
engine!(B, candidate_b);
struct Stores {
    a: A,
    c: C,
    b: B,
}

#[derive(Clone, Copy, Debug)]
enum Workload {
    Read,
    Write,
    Mixed50,
    Tx2,
}
impl Workload {
    fn label(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "changing_write",
            Self::Mixed50 => "mixed50",
            Self::Tx2 => "tx2",
        }
    }
}
#[derive(Clone, Copy)]
struct Phase {
    workload: Workload,
    block: usize,
    pair: &'static str,
    slot: usize,
    engine: char,
    measured: bool,
    ops: usize,
}
struct Config {
    threads: usize,
    pin_workers: Option<Vec<usize>>,
    round_start: usize,
    ops: usize,
    warmup: usize,
    rounds: usize,
    keys: usize,
    shards: usize,
    seed: u64,
    workloads: Vec<Workload>,
}
impl Config {
    fn parse() -> Result<Self, String> {
        let mut c = Self {
            threads: 4,
            pin_workers: None,
            round_start: 0,
            ops: 262_144,
            warmup: 4096,
            rounds: 3,
            keys: 16_384,
            shards: 256,
            seed: 42,
            workloads: vec![
                Workload::Read,
                Workload::Write,
                Workload::Mixed50,
                Workload::Tx2,
            ],
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            if flag == "--help" {
                println!(
                    "transaction-clock-control --pin-workers 0,1,2,3 --round-start 0 --threads 4 --ops 262144 --warmup 4096 --rounds 3 --keys 16384 --shards 256 --seed 42 --workloads read,changing_write,mixed50,tx2"
                );
                std::process::exit(0);
            }
            let arg = args
                .next()
                .ok_or_else(|| format!("missing value: {flag}"))?;
            if flag == "--pin-workers" {
                c.pin_workers = Some(
                    arg.split(',')
                        .map(|s| s.parse::<usize>().map_err(|_| "invalid CPU id".to_string()))
                        .collect::<Result<Vec<_>, _>>()?,
                );
                continue;
            }
            if flag == "--workloads" {
                c.workloads = arg
                    .split(',')
                    .map(|s| match s {
                        "read" => Ok(Workload::Read),
                        "changing_write" => Ok(Workload::Write),
                        "mixed50" => Ok(Workload::Mixed50),
                        "tx2" => Ok(Workload::Tx2),
                        _ => Err(format!("unknown workload: {s}")),
                    })
                    .collect::<Result<_, _>>()?;
                continue;
            }
            let n = arg
                .parse::<usize>()
                .map_err(|_| format!("invalid number: {flag}"))?;
            match flag.as_str() {
                "--threads" => c.threads = n,
                "--round-start" => c.round_start = n,
                "--ops" => c.ops = n,
                "--warmup" => c.warmup = n,
                "--rounds" => c.rounds = n,
                "--keys" => c.keys = n,
                "--shards" => c.shards = n,
                "--seed" => c.seed = n as u64,
                _ => return Err(format!("unknown option: {flag}")),
            }
        }
        if !c.threads.is_power_of_two()
            || c.threads > 64
            || c.ops == 0
            || c.rounds == 0
            || c.workloads.is_empty()
            || !c.keys.is_power_of_two()
            || c.keys < c.threads * 2
            || c.keys >= WRITE_BIT as usize
            || !c.shards.is_power_of_two()
            || c.shards > 65_536
        {
            return Err("invalid workload dimensions".into());
        }
        if let Some(cpus) = &c.pin_workers {
            if cpus.len() != c.threads || cpus.iter().any(|&id| id >= libc::CPU_SETSIZE as usize) {
                return Err("--pin-workers requires exactly one valid CPU id per caller".into());
            }
        }
        Ok(c)
    }
}
fn plans(c: &Config) -> Vec<Vec<u32>> {
    let per_worker = c.keys / c.threads;
    (0..c.threads)
        .map(|worker| {
            let mut rng = c.seed ^ ((worker as u64 + 1).wrapping_mul(MIX));
            (0..c.ops.max(c.warmup))
                .map(|_| {
                    let r = splitmix(&mut rng);
                    ((r as usize & (per_worker - 1)) as u32)
                        | if r >> 63 != 0 { WRITE_BIT } else { 0 }
                })
                .collect()
        })
        .collect()
}
fn phases(c: &Config) -> Vec<Phase> {
    let mut phases = Vec::new();
    for local_round in 0..c.rounds {
        let block = c.round_start + local_round;
        for wi in 0..c.workloads.len() {
            let workload = c.workloads[(wi + block) % c.workloads.len()];
            let pairs = if block % 2 == 0 {
                [('B', "A_vs_B"), ('C', "A_vs_C")]
            } else {
                [('C', "A_vs_C"), ('B', "A_vs_B")]
            };
            for (other, pair) in pairs {
                let order = if block % 2 == 0 {
                    ['A', other, other, 'A']
                } else {
                    [other, 'A', 'A', other]
                };
                for (slot, engine) in order.into_iter().enumerate() {
                    if c.warmup != 0 {
                        phases.push(Phase {
                            workload,
                            block,
                            pair,
                            slot,
                            engine,
                            measured: false,
                            ops: c.warmup,
                        });
                    }
                    phases.push(Phase {
                        workload,
                        block,
                        pair,
                        slot,
                        engine,
                        measured: true,
                        ops: c.ops,
                    });
                }
            }
        }
    }
    phases
}
fn reset<E: Engine>(store: &E, keys: &[Key]) {
    for (index, key) in keys.iter().copied().enumerate() {
        black_box(store.insert(key, value(index, 0)));
    }
}
fn execute<E: Engine>(
    store: &E,
    work: Workload,
    worker: usize,
    c: &Config,
    keys: &[Key],
    plan: &[u32],
    ops: usize,
) -> u64 {
    let per_worker = c.keys / c.threads;
    let offset = worker * per_worker;
    let mut checksum = 0;
    match work {
        Workload::Read => {
            for token in &plan[..ops] {
                let index = offset + (token & !WRITE_BIT) as usize;
                checksum = fold(
                    checksum,
                    black_box(store.read_word(black_box(&keys[index]))),
                );
            }
        }
        Workload::Write => {
            for (step, token) in plan[..ops].iter().enumerate() {
                let index = offset + (token & !WRITE_BIT) as usize;
                let previous = store
                    .insert(
                        black_box(keys[index]),
                        black_box(value(index, step as u64 + 1)),
                    )
                    .unwrap();
                checksum = fold(checksum, black_box(consume(&previous)));
            }
        }
        Workload::Mixed50 => {
            for (step, token) in plan[..ops].iter().enumerate() {
                let index = offset + (token & !WRITE_BIT) as usize;
                let observed = if token & WRITE_BIT != 0 {
                    consume(
                        &store
                            .insert(
                                black_box(keys[index]),
                                black_box(value(index, step as u64 + 1)),
                            )
                            .unwrap(),
                    )
                } else {
                    store.read_word(black_box(&keys[index]))
                };
                checksum = fold(checksum, black_box(observed));
            }
        }
        Workload::Tx2 => {
            for token in &plan[..ops] {
                let a = offset + (((token & !WRITE_BIT) as usize & (per_worker / 2 - 1)) * 2);
                checksum = fold(
                    checksum,
                    black_box(store.tx2(black_box([keys[a], keys[a + 1]]), [a, a + 1])),
                );
            }
        }
    }
    black_box(checksum)
}
fn oracle(c: &Config, work: Workload, plans: &[Vec<u32>], ops: usize) -> (Vec<Value>, Vec<u64>) {
    let mut values: Vec<Value> = (0..c.keys).map(|i| value(i, 0)).collect();
    let per_worker = c.keys / c.threads;
    let checksums = plans
        .iter()
        .enumerate()
        .map(|(worker, plan)| {
            let mut checksum = 0;
            for (step, token) in plan[..ops].iter().enumerate() {
                let index = worker * per_worker + (token & !WRITE_BIT) as usize;
                let observed = match work {
                    Workload::Read => consume(&values[index]),
                    Workload::Write | Workload::Mixed50 => {
                        let previous = consume(&values[index]);
                        if matches!(work, Workload::Write) || token & WRITE_BIT != 0 {
                            values[index] = value(index, step as u64 + 1);
                        }
                        previous
                    }
                    Workload::Tx2 => {
                        let a = worker * per_worker
                            + (((token & !WRITE_BIT) as usize & (per_worker / 2 - 1)) * 2);
                        let old_a = values[a][0];
                        let old_b = values[a + 1][0];
                        values[a] = value(a, old_a.wrapping_add(1));
                        values[a + 1] = value(a + 1, old_b.wrapping_sub(1));
                        old_a ^ old_b.rotate_left(13)
                    }
                };
                checksum = fold(checksum, observed);
            }
            checksum
        })
        .collect();
    (values, checksums)
}
fn verify<E: Engine>(store: &E, keys: &[Key], expected: &[Value]) -> Option<usize> {
    keys.iter()
        .zip(expected)
        .position(|(key, value)| store.get(key) != *value)
}
fn fingerprint(layout: &[(usize, usize, usize, usize)], include_bucket: bool) -> String {
    let mut f = 0xcbf29ce484222325u64;
    for &(key, shard, bucket, capacity) in layout {
        for part in [
            key,
            shard,
            if include_bucket { bucket } else { 0 },
            if include_bucket { capacity } else { 0 },
        ] {
            for byte in (part as u64).to_le_bytes() {
                f = (f ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
    }
    format!("{f:016x}")
}
fn pin_this_worker(cpu: usize) -> Result<(), String> {
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_ZERO(&mut mask);
        libc::CPU_SET(cpu, &mut mask);
    }
    let error = unsafe {
        libc::pthread_setaffinity_np(
            libc::pthread_self(),
            std::mem::size_of::<libc::cpu_set_t>(),
            &mask,
        )
    };
    if error != 0 {
        return Err(std::io::Error::from_raw_os_error(error).to_string());
    }
    let mut actual: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    let error = unsafe {
        libc::pthread_getaffinity_np(
            libc::pthread_self(),
            std::mem::size_of::<libc::cpu_set_t>(),
            &mut actual,
        )
    };
    if error != 0 {
        return Err(std::io::Error::from_raw_os_error(error).to_string());
    }
    if unsafe { libc::CPU_COUNT(&actual) } != 1 || !unsafe { libc::CPU_ISSET(cpu, &actual) } {
        return Err("kernel affinity readback did not match the single requested CPU".into());
    }
    Ok(())
}
fn cpu_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Linux process CPU time: all threads, no per-operation instrumentation.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) } != 0 {
        eprintln!(
            "CLOCK_PROCESS_CPUTIME_ID failed: {}",
            std::io::Error::last_os_error()
        );
        std::process::exit(3);
    }
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}
#[repr(align(128))]
struct Checksum(AtomicU64);
fn main() -> Result<(), String> {
    let c = Config::parse()?;
    let hasher = RandomState::new();
    let stores = Stores {
        a: A::new(c.keys, c.shards, hasher.clone()),
        c: C::new(c.keys, c.shards, hasher.clone()),
        b: B::new(c.keys, c.shards, hasher.clone()),
    };
    let keys: Vec<Key> = (0..c.keys).map(key).collect();
    reset(&stores.a, &keys);
    reset(&stores.c, &keys);
    reset(&stores.b, &keys);
    let layout = stores.a.layout();
    if layout != stores.c.layout() || layout != stores.b.layout() {
        return Err(
            "cloned hasher did not produce identical actual shard/bucket/capacity layout".into(),
        );
    }
    let route = fingerprint(&layout, false);
    let bucket = fingerprint(&layout, true);
    let plans = plans(&c);
    let phases = phases(&c);
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../source-manifest.json")).unwrap();
    let affinity = std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with("Cpus_allowed_list:"))
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "{}",
        json!({"type":"metadata", "schema":1, "pid":std::process::id(), "source_manifest":manifest,
        "threads":c.threads,"ops_per_worker":c.ops,"warmup_ops_per_worker":c.warmup,"rounds":c.rounds,"round_start":c.round_start,"requested_worker_cpus":c.pin_workers,"keys":c.keys,"shards":c.shards,"request_seed":c.seed,
        "value":"native [u64;8], 64 bytes", "key":"[u8;16]", "route_fingerprint_fnv64":route,"bucket_fingerprint_fnv64":bucket,"actual_layout_equal":true,
        "affinity":affinity,"per_op_timing":false,"clock":"CLOCK_PROCESS_CPUTIME_ID", "logical_keys":"disjoint caller partitions; shared physical shards",
        "timing_boundary":"coordinator before release of start barrier to completion barrier; process CPU includes phase barrier overhead", "retained_stores":3,
        "scope":"same-PID memory-source mechanism diagnostic; no final throughput, memory footprint, durability, or tail claim"})
    );
    let ready = Barrier::new(c.threads + 1);
    let start = Barrier::new(c.threads + 1);
    let done = Barrier::new(c.threads + 1);
    let verified = Barrier::new(c.threads + 1);
    let failed = AtomicBool::new(false);
    let checksums: Vec<_> = (0..c.threads)
        .map(|_| Checksum(AtomicU64::new(0)))
        .collect();
    let worker_cpus: Vec<_> = (0..c.threads).map(|_| AtomicI32::new(-1)).collect();
    let mut failure = None;
    std::thread::scope(|scope| {
        for worker in 0..c.threads {
            let (
                c,
                stores,
                keys,
                plans,
                phases,
                start,
                done,
                verified,
                failed,
                checksums,
                ready,
                worker_cpus,
            ) = (
                &c,
                &stores,
                &keys,
                &plans,
                &phases,
                &start,
                &done,
                &verified,
                &failed,
                &checksums,
                &ready,
                &worker_cpus,
            );
            scope.spawn(move || {
                if let Some(cpus) = &c.pin_workers {
                    if let Err(error) = pin_this_worker(cpus[worker]) {
                        eprintln!("worker {worker} affinity error: {error}");
                        failed.store(true, Ordering::Relaxed);
                    }
                }
                let actual_cpu = unsafe { libc::sched_getcpu() };
                worker_cpus[worker].store(actual_cpu, Ordering::Relaxed);
                ready.wait();
                if failed.load(Ordering::Relaxed) {
                    return;
                }
                for phase in phases {
                    start.wait();
                    let result = catch_unwind(AssertUnwindSafe(|| match phase.engine {
                        'A' => execute(
                            &stores.a,
                            phase.workload,
                            worker,
                            c,
                            keys,
                            &plans[worker],
                            phase.ops,
                        ),
                        'C' => execute(
                            &stores.c,
                            phase.workload,
                            worker,
                            c,
                            keys,
                            &plans[worker],
                            phase.ops,
                        ),
                        'B' => execute(
                            &stores.b,
                            phase.workload,
                            worker,
                            c,
                            keys,
                            &plans[worker],
                            phase.ops,
                        ),
                        _ => unreachable!(),
                    }));
                    match result {
                        Ok(checksum) => checksums[worker].0.store(checksum, Ordering::Relaxed),
                        Err(_) => failed.store(true, Ordering::Relaxed),
                    }
                    done.wait();
                    verified.wait();
                    if failed.load(Ordering::Relaxed) {
                        break;
                    }
                }
            });
        }
        ready.wait();
        if failed.load(Ordering::Relaxed) {
            failure = Some("worker affinity setup failed; no phases started".into());
            return;
        }
        println!(
            "{}",
            json!({"type":"worker_affinity", "requested":c.pin_workers,
            "observed_cpu_after_setup":worker_cpus.iter().map(|x|x.load(Ordering::Relaxed)).collect::<Vec<_>>(),
            "applied":c.pin_workers.is_some(), "exclusive_hardware":false})
        );
        for (phase_id, phase) in phases.iter().enumerate() {
            match phase.engine {
                'A' => reset(&stores.a, &keys),
                'C' => reset(&stores.c, &keys),
                'B' => reset(&stores.b, &keys),
                _ => unreachable!(),
            }
            let cpu_start = cpu_ns();
            let wall_start = Instant::now();
            start.wait();
            done.wait();
            let wall_ns = wall_start.elapsed().as_nanos() as u64;
            let process_cpu_ns = cpu_ns() - cpu_start;
            let (expected, expected_checksums) = oracle(&c, phase.workload, &plans, phase.ops);
            let actual_checksums: Vec<_> = checksums
                .iter()
                .map(|x| x.0.load(Ordering::Relaxed))
                .collect();
            let mismatch = if failed.load(Ordering::Relaxed) {
                Some("worker panic".to_string())
            } else if actual_checksums != expected_checksums {
                Some("operation-return checksum mismatch".to_string())
            } else {
                match phase.engine {
                    'A' => verify(&stores.a, &keys, &expected),
                    'C' => verify(&stores.c, &keys, &expected),
                    'B' => verify(&stores.b, &keys, &expected),
                    _ => unreachable!(),
                }
                .map(|i| format!("full-state mismatch at key {i}"))
            };
            if let Some(reason) = mismatch {
                failed.store(true, Ordering::Relaxed);
                failure = Some(format!("phase {phase_id}: {reason}"));
            }
            if phase.measured || failed.load(Ordering::Relaxed) {
                let operations = phase.ops * c.threads;
                println!(
                    "{}",
                    json!({"type":"phase","phase_id":phase_id,"measured":phase.measured,"workload":phase.workload.label(),"block":phase.block,
                    "pair":phase.pair,"slot":phase.slot,"engine":phase.engine.to_string(),"threads":c.threads,"operations":operations,"wall_ns":wall_ns,
                    "process_cpu_ns":process_cpu_ns,"throughput_ops_s":operations as f64 * 1e9 / wall_ns as f64,"cpu_ns_per_op":process_cpu_ns as f64 / operations as f64,
                    "oracle_ok":!failed.load(Ordering::Relaxed),"worker_checksums":actual_checksums,"full_state_keys_checked":c.keys,
                    "route_fingerprint_fnv64":route,"bucket_fingerprint_fnv64":bucket})
                );
            }
            verified.wait();
            if failed.load(Ordering::Relaxed) {
                break;
            }
        }
    });
    if let Some(failure) = failure {
        return Err(failure);
    }
    println!(
        "{}",
        json!({"type":"complete","ok":true,"measured_phases":phases.iter().filter(|p|p.measured).count(),"warmup_phases":phases.iter().filter(|p|!p.measured).count(),"persistent_workers":c.threads})
    );
    Ok(())
}
