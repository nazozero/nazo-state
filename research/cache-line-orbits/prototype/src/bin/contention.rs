//! An identical external-lock adapter, not an original concurrent publication algorithm.
//! Run with a multi-CPU guest affinity; do NOT use the single-CPU run_pinned launcher.
#![forbid(unsafe_code)]

use hashbrown::HashMap;
use line_orbits::word_map::WordMap;
use parking_lot::RwLock;
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::sync::{Arc, Barrier, mpsc};
use std::time::Instant;

type Builder = BuildHasherDefault<DefaultHasher>;

// Native non-Clone value; identical 32-byte payload for all structures.
struct Value {
    counter: u64,
    id: u64,
    padding: [u8; 16],
}
impl Value {
    fn new(id: usize) -> Self {
        Self {
            counter: 0,
            id: id as u64,
            padding: [0xa5; 16],
        }
    }
    fn incremented(&self) -> Self {
        Self {
            counter: self.counter + 1,
            id: self.id,
            padding: self.padding,
        }
    }
    fn word(&self) -> u64 {
        self.counter
            .wrapping_add(self.id)
            .wrapping_add(self.padding[0] as u64)
    }
}

trait Map: Send + Sync + 'static {
    const NAME: &'static str;
    fn new(n: usize) -> Self;
    fn get(&self, key: &u64) -> Option<&Value>;
    fn insert(&mut self, key: u64, value: Value) -> Option<Value>;
    fn len(&self) -> usize;
}

impl<const ORBIT: bool> Map for WordMap<Value, Builder, ORBIT> {
    const NAME: &'static str = if ORBIT { "word_orbit" } else { "word_explicit" };
    fn new(n: usize) -> Self {
        Self::with_capacity_and_hasher(n, Builder::default())
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.get(key)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        self.insert(key, value)
    }
    fn len(&self) -> usize {
        self.len()
    }
}

struct Boxed(HashMap<u64, Box<Value>, Builder>);
impl Map for Boxed {
    const NAME: &'static str = "hashbrown_boxed";
    fn new(n: usize) -> Self {
        Self(HashMap::with_capacity_and_hasher(n, Builder::default()))
    }
    #[inline]
    fn get(&self, key: &u64) -> Option<&Value> {
        self.0.get(key).map(Box::as_ref)
    }
    #[inline]
    fn insert(&mut self, key: u64, value: Value) -> Option<Value> {
        match self.0.entry(key) {
            hashbrown::hash_map::Entry::Occupied(mut entry) => {
                Some(std::mem::replace(entry.get_mut().as_mut(), value))
            }
            hashbrown::hash_map::Entry::Vacant(entry) => {
                entry.insert(Box::new(value));
                None
            }
        }
    }
    fn len(&self) -> usize {
        self.0.len()
    }
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}
fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    mix(*seed)
}

#[derive(Clone, Copy)]
struct Operation {
    key: u64,
    id_and_write: usize,
}
impl Operation {
    fn write(self) -> bool {
        self.id_and_write & 1 != 0
    }
}

struct Input {
    keys: Vec<u64>,
    traces: Vec<Vec<Operation>>,
    increments: Vec<u64>,
    readonly_checksum: u64,
}
impl Input {
    fn new(keys: usize, threads: usize, operations: usize, hot: bool, round: usize) -> Self {
        let key_words: Vec<_> = (0..keys).map(|i| mix(i as u64)).collect();
        let mut increments = vec![0_u64; keys];
        let mut readonly_checksum = 0_u64;
        let traces = (0..threads)
            .map(|thread| {
                let mut seed =
                    0x34c20261129 ^ (thread as u64).wrapping_mul(0x9e3779b97f4a7c15) ^ round as u64;
                let mut trace: Vec<_> = (0..operations)
                    .map(|i| {
                        let id = if hot {
                            0
                        } else {
                            random(&mut seed) as usize % keys
                        };
                        let write = i < operations / 10;
                        if write {
                            increments[id] += 1;
                        }
                        readonly_checksum = readonly_checksum.wrapping_add(id as u64 + 0xa5);
                        Operation {
                            key: key_words[id],
                            id_and_write: (id << 1) | usize::from(write),
                        }
                    })
                    .collect();
                // Exactly floor(operations/10) writes per worker, randomly interleaved.
                for i in (1..trace.len()).rev() {
                    let j = random(&mut seed) as usize % (i + 1);
                    trace.swap(i, j);
                }
                trace
            })
            .collect();
        Self {
            keys: key_words,
            traces,
            increments,
            readonly_checksum,
        }
    }
}

struct Options {
    threads: Vec<usize>,
    operations: usize,
    keys: usize,
    rounds: usize,
    sample_every: usize,
    filter: String,
}
impl Options {
    fn parse() -> Self {
        let mut o = Self {
            threads: vec![1, 4, 8],
            operations: 131_072,
            keys: 16_384,
            rounds: 3,
            sample_every: 0,
            filter: String::new(),
        };
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            if name == "--help" {
                eprintln!(
                    "contention --threads 1,4,8 --ops-per-thread 131072 --keys 16384 --rounds 3 --sample-every 0 --filter word_orbit,word_explicit,hashbrown_boxed"
                );
                std::process::exit(0);
            }
            let value = args.next().expect("missing option value");
            match name.as_str() {
                "--threads" => {
                    o.threads = value
                        .split(',')
                        .map(|x| x.parse().expect("thread count"))
                        .collect()
                }
                "--ops-per-thread" => o.operations = value.parse().expect("operation count"),
                "--keys" => o.keys = value.parse().expect("key count"),
                "--rounds" => o.rounds = value.parse().expect("round count"),
                "--sample-every" => o.sample_every = value.parse().expect("sample interval"),
                "--filter" => o.filter = value,
                _ => panic!("unknown option {name}"),
            }
        }
        assert!(o.operations > 0 && o.keys > 0 && o.rounds > 0 && o.threads.iter().all(|&n| n > 0));
        o
    }
}

// Coarse Linux per-thread CPU ticks. Failure produces an absent field, never a
// wall-clock substitute. The system CLK_TCK is read once outside timed regions.
fn thread_cpu_ticks() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/thread-self/stat").ok()?;
    let end = text.rfind(')')?;
    let fields: Vec<_> = text.get(end + 1..)?.split_whitespace().collect();
    let user: u64 = fields.get(11)?.parse().ok()?;
    let system: u64 = fields.get(12)?.parse().ok()?;
    user.checked_add(system)
}
fn clock_ticks_per_second() -> Option<u64> {
    let output = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let result = std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()?;
    if result == 0 { None } else { Some(result) }
}

#[derive(Default)]
struct Stats {
    checksum: u64,
    increments: u64,
    cpu_ticks: Option<u64>,
    read_samples: u64,
    read_wait_ns: u128,
    read_hold_ns: u128,
    write_samples: u64,
    write_wait_ns: u128,
    write_hold_ns: u128,
}

fn mixed_worker<M: Map>(map: &RwLock<M>, trace: &[Operation], sample_every: usize) -> Stats {
    let mut out = Stats::default();
    for (index, &operation) in trace.iter().enumerate() {
        let sampled = sample_every != 0 && index.is_multiple_of(sample_every);
        if operation.write() {
            let waiting = sampled.then(Instant::now);
            let mut guard = map.write();
            let acquired = sampled.then(Instant::now);
            let next = guard
                .get(&operation.key)
                .expect("existing write key")
                .incremented();
            let previous = guard
                .insert(operation.key, next)
                .expect("replace existing value");
            out.checksum = out.checksum.wrapping_add(previous.word());
            let held_ns = acquired.map(|time| time.elapsed().as_nanos());
            drop(guard);
            if let (Some(waiting), Some(acquired), Some(held_ns)) = (waiting, acquired, held_ns) {
                out.write_samples += 1;
                out.write_wait_ns += acquired.duration_since(waiting).as_nanos();
                out.write_hold_ns += held_ns;
            }
            out.increments += 1;
        } else {
            let waiting = sampled.then(Instant::now);
            let guard = map.read();
            let acquired = sampled.then(Instant::now);
            out.checksum = out
                .checksum
                .wrapping_add(guard.get(&operation.key).expect("existing read key").word());
            let held_ns = acquired.map(|time| time.elapsed().as_nanos());
            drop(guard);
            if let (Some(waiting), Some(acquired), Some(held_ns)) = (waiting, acquired, held_ns) {
                out.read_samples += 1;
                out.read_wait_ns += acquired.duration_since(waiting).as_nanos();
                out.read_hold_ns += held_ns;
            }
        }
    }
    black_box(out.checksum);
    out
}

fn readonly_worker<M: Map>(map: &M, trace: &[Operation]) -> Stats {
    let mut out = Stats::default();
    for operation in trace {
        out.checksum = out.checksum.wrapping_add(
            map.get(black_box(&operation.key))
                .expect("existing read key")
                .word(),
        );
    }
    black_box(out.checksum);
    out
}

fn workers(
    input: &Input,
    cpu_available: bool,
    work: impl Fn(usize) -> Stats + Sync,
) -> (u128, Vec<Stats>) {
    let n = input.traces.len();
    let ready = Barrier::new(n + 1);
    let start = Barrier::new(n + 1);
    let (sender, receiver) = mpsc::channel();
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(n);
        for worker in 0..n {
            let sender = sender.clone();
            let (ready, start, work) = (&ready, &start, &work);
            handles.push(scope.spawn(move || {
                let before = if cpu_available {
                    thread_cpu_ticks()
                } else {
                    None
                };
                ready.wait();
                start.wait();
                let mut result = work(worker);
                result.cpu_ticks = before
                    .zip(if cpu_available {
                        thread_cpu_ticks()
                    } else {
                        None
                    })
                    .and_then(|(before, after)| after.checked_sub(before));
                sender.send(result).expect("result receiver");
            }));
        }
        drop(sender);
        ready.wait();
        let before = Instant::now();
        start.wait();
        // A panicking worker disconnects its sender. No completion barrier can
        // strand the parent forever after a correctness failure in the workload.
        let results: Vec<_> = (0..n)
            .map(|_| receiver.recv().expect("worker completed without panic"))
            .collect();
        let elapsed = before.elapsed().as_nanos();
        for handle in handles {
            handle.join().expect("worker panic");
        }
        (elapsed, results)
    })
}

fn build<M: Map>(input: &Input) -> M {
    let mut map = M::new(input.keys.len());
    for (i, &key) in input.keys.iter().enumerate() {
        assert!(map.insert(key, Value::new(i)).is_none());
    }
    map
}
fn verify<M: Map>(map: &M, input: &Input, mixed: bool) -> u64 {
    assert_eq!(map.len(), input.keys.len());
    let mut total = 0_u64;
    for (i, &key) in input.keys.iter().enumerate() {
        let value = map.get(&key).expect("final exact key");
        assert_eq!(value.id, i as u64);
        assert_eq!(
            value.counter,
            if mixed { input.increments[i] } else { 0 },
            "counter for key index {i}"
        );
        total += value.counter;
    }
    total
}

#[allow(clippy::too_many_arguments)]
fn output<M: Map>(
    o: &Options,
    input: &Input,
    round: usize,
    hot: bool,
    mixed: bool,
    elapsed: u128,
    results: Vec<Stats>,
    actual: u64,
    hz: Option<u64>,
) {
    let mut sum = Stats::default();
    let ticks: Option<Vec<_>> = results.iter().map(|s| s.cpu_ticks).collect();
    for s in results {
        sum.checksum = sum.checksum.wrapping_add(s.checksum);
        sum.increments += s.increments;
        sum.read_samples += s.read_samples;
        sum.read_wait_ns += s.read_wait_ns;
        sum.read_hold_ns += s.read_hold_ns;
        sum.write_samples += s.write_samples;
        sum.write_wait_ns += s.write_wait_ns;
        sum.write_hold_ns += s.write_hold_ns;
    }
    let expected = if mixed {
        input.increments.iter().sum::<u64>()
    } else {
        0
    };
    assert_eq!(actual, expected);
    assert_eq!(sum.increments, expected);
    if !mixed {
        assert_eq!(sum.checksum, input.readonly_checksum);
    }
    let cpu_ns = ticks.zip(hz).map(|(ticks, hz)| {
        ticks.iter().map(|&t| u128::from(t)).sum::<u128>() * 1_000_000_000 / u128::from(hz)
    });
    let cpu_source = if cpu_ns.is_some() {
        "proc_thread_self_stat_ticks"
    } else {
        "unavailable"
    };
    let total = input.traces.len() * o.operations;
    println!(
        "{},{},{},{round},{},{},{},{total},{expected},{elapsed},{:.6},{:.3},{},{},{},{},{},{actual},{},{},{},{},{},{},{},{}",
        M::NAME,
        if mixed {
            "rwlock_mixed"
        } else {
            "immutable_arc"
        },
        if hot { "single_hot" } else { "uniform" },
        input.traces.len(),
        o.keys,
        o.operations,
        elapsed as f64 / total as f64,
        total as f64 * 1e9 / elapsed as f64,
        cpu_ns.map_or_else(String::new, |v| v.to_string()),
        cpu_source,
        hz.map_or_else(String::new, |v| v.to_string()),
        sum.checksum,
        expected,
        input.keys.len(),
        o.sample_every,
        sum.read_samples,
        sum.read_wait_ns,
        sum.read_hold_ns,
        sum.write_samples,
        sum.write_wait_ns,
        sum.write_hold_ns
    );
}

fn run<M: Map>(o: &Options, input: &Input, round: usize, hot: bool, hz: Option<u64>) {
    if !o.filter.is_empty() && !o.filter.split(',').any(|s| s == M::NAME) {
        return;
    }
    for offset in 0..2 {
        let mixed = (round + offset).is_multiple_of(2);
        if mixed {
            let map = Arc::new(RwLock::new(build::<M>(input)));
            let (elapsed, result) = workers(input, hz.is_some(), |worker| {
                mixed_worker(&map, &input.traces[worker], o.sample_every)
            });
            let actual = verify(&*map.read(), input, true);
            output::<M>(o, input, round, hot, true, elapsed, result, actual, hz);
        } else {
            let map = Arc::new(build::<M>(input));
            let (elapsed, result) = workers(input, hz.is_some(), |worker| {
                readonly_worker(&*map, &input.traces[worker])
            });
            let actual = verify(&*map, input, false);
            output::<M>(o, input, round, hot, false, elapsed, result, actual, hz);
        }
    }
}

fn main() {
    let o = Options::parse();
    let hz = clock_ticks_per_second();
    let affinity = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|line| line.starts_with("Cpus_allowed_list:"))
                .map(str::to_owned)
        });
    eprintln!(
        "guest affinity={:?}; CPU source=/proc/thread-self/stat, CLK_TCK={hz:?}; external RwLock adapter; immutable Arc is a stable snapshot, not a concurrent update protocol; no single-operation latency quantiles",
        affinity
    );
    println!(
        "structure,mode,distribution,round,threads,keys,ops_per_thread,total_operations,write_operations,wall_ns,wall_ns_per_operation,operations_per_second,thread_cpu_ns_sum,cpu_source,cpu_clock_ticks_per_second,checksum,expected_final_increments,actual_final_increments,verified_keys,sample_every,read_lock_samples,read_wait_ns_sum,read_hold_ns_sum,write_lock_samples,write_wait_ns_sum,write_hold_ns_sum"
    );
    for &threads in &o.threads {
        for hot in [false, true] {
            for round in 0..o.rounds {
                let input = Input::new(o.keys, threads, o.operations, hot, round);
                for offset in 0..3 {
                    match (round + offset) % 3 {
                        0 => run::<WordMap<Value, Builder, true>>(&o, &input, round, hot, hz),
                        1 => run::<WordMap<Value, Builder, false>>(&o, &input, round, hot, hz),
                        2 => run::<Boxed>(&o, &input, round, hot, hz),
                        _ => unreachable!(),
                    }
                }
            }
        }
    }
}
