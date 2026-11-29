//! Fixed completed-work native comparison. This is a research workload, not a server benchmark.
use local_frontier_inline as inline;
use minimum_coordination_controls::{fair, mutex, parked, stack};
use nazo_state::{Change, EntryRef, Store};
use std::hash::{BuildHasher, Hasher};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::Instant;

const SHARDS: usize = 16;
const LABEL: &str = "native-state-payload";

#[derive(Clone, Default)]
struct ExperimentHash;
#[derive(Default)]
struct ExperimentHasher(u64);
impl Hasher for ExperimentHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut value = self.0 ^ 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            value = (value ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        }
        self.0 = value;
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn finish(&self) -> u64 {
        let mut value = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }
}
impl BuildHasher for ExperimentHash {
    type Hasher = ExperimentHasher;
    fn build_hasher(&self) -> Self::Hasher {
        ExperimentHasher::default()
    }
}

// Non-Clone native ownership; instrumentation is absent from normal binaries.
struct Payload {
    version: u64,
    bytes: Vec<u8>,
    label: String,
}
impl Payload {
    fn new(version: u64, bytes: usize) -> Self {
        Self {
            version,
            bytes: vec![(version as u8) | 1; bytes],
            label: String::from(LABEL),
        }
    }
    #[inline]
    fn sample(&self, probe: usize) -> u64 {
        let byte = self.bytes[probe & (self.bytes.len() - 1)];
        assert_eq!(byte, (self.version as u8) | 1);
        assert_eq!(
            self.label.as_bytes()[probe % LABEL.len()],
            LABEL.as_bytes()[probe % LABEL.len()]
        );
        self.version.wrapping_add(u64::from(byte))
    }
    fn validate(&self, expected: u64, bytes: usize) {
        assert_eq!(self.version, expected, "wrong per-key final version");
        assert_eq!(self.bytes.len(), bytes);
        assert!(self.bytes.iter().all(|b| *b == (expected as u8) | 1));
        assert_eq!(self.label, LABEL);
    }
}

enum Backend {
    Baseline(Store<u64, Payload, ExperimentHash>),
    Stack(stack::Store<u64, Payload, ExperimentHash>),
    Fair(fair::Store<u64, Payload, ExperimentHash>),
    Mutex(mutex::Store<u64, Payload, ExperimentHash>),
    Inline(inline::Store<u64, Payload, ExperimentHash>),
    Parked(parked::Store<u64, Payload, ExperimentHash>),
}
enum Client<'a> {
    Baseline(&'a Store<u64, Payload, ExperimentHash>),
    Stack(&'a stack::Store<u64, Payload, ExperimentHash>),
    Fair(&'a fair::Store<u64, Payload, ExperimentHash>),
    Mutex(&'a mutex::Store<u64, Payload, ExperimentHash>),
    Inline(inline::Client<'a, u64, Payload, ExperimentHash>),
    Parked(parked::Client<'a, u64, Payload, ExperimentHash>),
}
macro_rules! dispatch {
    ($client:expr, $method:ident($($arg:expr),* $(,)?)) => {
        match $client {
            Client::Baseline(s) => s.$method($($arg),*),
            Client::Stack(s) => s.$method($($arg),*),
            Client::Fair(s) => s.$method($($arg),*),
            Client::Mutex(s) => s.$method($($arg),*),
            Client::Inline(s) => s.$method($($arg),*),
            Client::Parked(s) => s.$method($($arg),*),
        }
    };
}
impl Backend {
    fn new(label: &str, n: usize, participants: usize) -> Self {
        match label {
            "baseline" => Self::Baseline(Store::with_hasher_and_shards(n, SHARDS, ExperimentHash)),
            "stack" => Self::Stack(stack::Store::with_hasher_and_shards(
                n,
                SHARDS,
                ExperimentHash,
            )),
            "fair" => Self::Fair(fair::Store::with_hasher_and_shards(
                n,
                SHARDS,
                ExperimentHash,
            )),
            "mutex" => Self::Mutex(mutex::Store::with_hasher_and_shards(
                n,
                SHARDS,
                ExperimentHash,
            )),
            "inline" => Self::Inline(inline::Store::with_hasher_and_shards(
                n,
                SHARDS,
                participants,
                ExperimentHash,
            )),
            "parked" => Self::Parked(parked::Store::with_hasher_and_shards(
                n,
                SHARDS,
                participants,
                ExperimentHash,
            )),
            _ => panic!("unknown backend"),
        }
    }
    fn client(&self, index: usize) -> Client<'_> {
        match self {
            Self::Baseline(s) => Client::Baseline(s),
            Self::Stack(s) => Client::Stack(s),
            Self::Fair(s) => Client::Fair(s),
            Self::Mutex(s) => Client::Mutex(s),
            Self::Inline(s) => Client::Inline(s.participant(index)),
            Self::Parked(s) => Client::Parked(s.participant(index)),
        }
    }
}
impl Client<'_> {
    fn insert(&mut self, key: u64, value: Payload) {
        assert!(dispatch!(self, insert(key, value)).is_none());
    }
    #[inline]
    fn point(&mut self, key: &u64, probe: usize) -> u64 {
        dispatch!(self, read(key, |p| black_box(p.unwrap()).sample(probe)))
    }
    #[inline]
    fn update(&mut self, key: u64, bytes: usize) -> u64 {
        let callback = |entry: Option<EntryRef<'_, Payload>>| {
            let next = entry.unwrap().value.version + 1;
            (Change::set(Payload::new(next, bytes)), next)
        };
        dispatch!(self, update(key, callback))
    }
    #[inline]
    fn pair_read(&mut self, keys: [u64; 2], probe: usize) -> u64 {
        let callback = |entries: [Option<EntryRef<'_, Payload>>; 2]| {
            let [left, right] = entries.map(|e| e.unwrap().value);
            assert_eq!(left.version, right.version, "fractured transaction read");
            let value = black_box(left)
                .sample(probe)
                .wrapping_add(black_box(right).sample(probe));
            ([Change::Keep, Change::Keep], value)
        };
        dispatch!(self, transaction(keys, callback)).unwrap()
    }
    #[inline]
    fn pair_update(&mut self, keys: [u64; 2], bytes: usize) -> u64 {
        let callback = |entries: [Option<EntryRef<'_, Payload>>; 2]| {
            let [left, right] = entries.map(|e| e.unwrap().value);
            assert_eq!(left.version, right.version, "fractured transaction write");
            let next = left.version + 1;
            (
                [
                    Change::set(Payload::new(next, bytes)),
                    Change::set(Payload::new(next, bytes)),
                ],
                next,
            )
        };
        dispatch!(self, transaction(keys, callback)).unwrap()
    }
    #[inline]
    fn churn(&mut self, key: u64, bytes: usize, probe: usize) -> u64 {
        let old = dispatch!(self, remove(&key)).unwrap();
        let next = old.version + 1;
        black_box(old.sample(probe));
        let new = Payload::new(next, bytes);
        assert!(dispatch!(self, insert(key, new)).is_none());
        drop(old);
        next
    }
    fn validate(&mut self, keys: &[u64], expected: &[u64], bytes: usize) {
        for (key, expected) in keys.iter().zip(expected) {
            dispatch!(self, read(key, |p| p.unwrap().validate(*expected, bytes)));
        }
    }
}

fn shard(key: u64) -> usize {
    ((ExperimentHash.hash_one(key) >> 32) as usize) & (SHARDS - 1)
}
fn keys(n: usize) -> Vec<u64> {
    let per = n / SHARDS;
    let mut groups: Vec<Vec<u64>> = (0..SHARDS).map(|_| Vec::new()).collect();
    let mut next = 0;
    let mut remaining = n;
    while remaining != 0 {
        let group = &mut groups[shard(next)];
        if group.len() < per {
            group.push(next);
            remaining -= 1;
        }
        next += 1;
    }
    groups.into_iter().flatten().collect()
}
fn cpu_ns(clock: libc::clockid_t) -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: Valid writable timespec, one of the Linux CPU clocks used below.
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut time) }, 0);
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}
fn allowed_cpus() -> Vec<usize> {
    // SAFETY: cpu_set_t is POD and zero is an empty CPU set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    assert_eq!(
        // SAFETY: Valid current-thread pid, exact object size and writable CPU set.
        unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&set), &mut set) },
        0
    );
    (0..libc::CPU_SETSIZE as usize)
        // SAFETY: The loop bounds are the defined CPU set capacity.
        .filter(|cpu| unsafe { libc::CPU_ISSET(*cpu, &set) })
        .collect()
}
fn pin(cpu: usize) -> bool {
    // SAFETY: cpu_set_t is POD and zero is an empty CPU set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    // SAFETY: cpu came from allowed_cpus and is within CPU_SETSIZE.
    unsafe { libc::CPU_SET(cpu, &mut set) };
    // SAFETY: Exact readable set size and valid current-thread pid.
    unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) == 0 }
}
fn memory() -> String {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").expect("smaps_rollup");
    let get = |label: &str| {
        text.lines()
            .find_map(|line| {
                line.strip_prefix(label)?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
            .expect("memory counter")
    };
    format!(
        "{{\"rss_kib\":{},\"pss_kib\":{},\"private_dirty_kib\":{}}}",
        get("Rss:"),
        get("Pss:"),
        get("Private_Dirty:")
    )
}

struct Args {
    backend: String,
    operation: String,
    pattern: String,
    threads: usize,
    operations: usize,
    read_percent: usize,
    bytes: usize,
    pass: String,
    n: usize,
}
impl Args {
    #[inline]
    fn reading(&self, thread: usize, op: usize) -> bool {
        (op * 37 + thread * 17) % 100 < self.read_percent
    }
    #[inline]
    fn indexes(&self, thread: usize, op: usize) -> [usize; 2] {
        if self.operation == "churn" {
            let index = thread * (self.n / SHARDS);
            return [index, index];
        }
        let pair = self.operation == "pair";
        let count = if pair { self.n / 2 } else { self.n };
        let index = if self.pattern == "hot" {
            0
        } else {
            op.wrapping_mul(104729)
                .wrapping_add(op / 100)
                .wrapping_add(thread * 17)
                & (count - 1)
        };
        if pair {
            let per = self.n / SHARDS;
            let left = 2 * (index / per) * per + index % per;
            [left, left + per]
        } else {
            [index, index]
        }
    }
    #[inline]
    fn perform(
        &self,
        client: &mut Client<'_>,
        keys: &[u64],
        thread: usize,
        op: usize,
        read: bool,
    ) -> u64 {
        let indexes = self.indexes(thread, op);
        let key = black_box(keys[indexes[0]]);
        let probe = black_box(op);
        if self.operation == "pair" {
            let pair = [key, black_box(keys[indexes[1]])];
            if read {
                client.pair_read(pair, probe)
            } else {
                client.pair_update(pair, black_box(self.bytes))
            }
        } else if read {
            client.point(&key, probe)
        } else if self.operation == "churn" {
            client.churn(key, black_box(self.bytes), probe)
        } else {
            client.update(key, black_box(self.bytes))
        }
    }
    fn expected(&self) -> Vec<u64> {
        let mut counts = vec![0; self.n];
        for thread in 0..self.threads {
            for op in 0..self.operations {
                if !self.reading(thread, op) {
                    let indexes = self.indexes(thread, op);
                    counts[indexes[0]] += 1;
                    if self.operation == "pair" {
                        counts[indexes[1]] += 1;
                    }
                }
            }
        }
        counts
    }
}

struct Start {
    ready: Barrier,
    go: Barrier,
    epoch: OnceLock<Instant>,
}
struct Worker {
    thread: usize,
    pin_ok: bool,
    start_lag_ns: u64,
    finish_ns: u64,
    cpu_ns: u64,
    checksum: u64,
    reads: Vec<u64>,
    writes: Vec<u64>,
}
fn worker(
    backend: &Backend,
    args: &Args,
    keys: &[u64],
    thread: usize,
    cpu: usize,
    start: &Start,
) -> Worker {
    let pin_ok = pin(cpu);
    let mut client = backend.client(thread + 1);
    let latency = args.pass == "latency";
    let read_count = args.operations / 100 * args.read_percent;
    let write_count = args.operations - read_count;
    let mut result = Worker {
        thread,
        pin_ok,
        start_lag_ns: 0,
        finish_ns: 0,
        cpu_ns: 0,
        checksum: 0,
        reads: Vec::with_capacity(if latency { read_count } else { 0 }),
        writes: Vec::with_capacity(if latency { write_count } else { 0 }),
    };
    // Read-only warmup preserves the exact independently derived final versions.
    for op in 0..100 {
        black_box(args.perform(&mut client, keys, thread, op, true));
    }
    start.ready.wait();
    start.go.wait();
    let epoch = *start.epoch.get().unwrap();
    result.start_lag_ns = epoch.elapsed().as_nanos() as u64;
    let cpu_start = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
    for op in 0..args.operations {
        let read = args.reading(thread, op);
        let start = latency.then(Instant::now);
        let value = args.perform(&mut client, keys, thread, op, read);
        if let Some(start) = start {
            let elapsed = start.elapsed().as_nanos() as u64;
            if read {
                result.reads.push(elapsed);
            } else {
                result.writes.push(elapsed);
            }
        }
        result.checksum = result.checksum.wrapping_add(value);
    }
    result.cpu_ns = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID) - cpu_start;
    result.finish_ns = epoch.elapsed().as_nanos() as u64;
    black_box(result.checksum);
    result
}
fn distribution(samples: &mut [u64]) -> String {
    samples.sort_unstable();
    let q = |numerator: usize, denominator: usize| {
        samples
            .get(samples.len().saturating_sub(1) * numerator / denominator)
            .map_or_else(|| "null".into(), u64::to_string)
    };
    let mut histogram = String::from("[");
    let mut index = 0;
    while index < samples.len() {
        let value = samples[index];
        let mut end = index + 1;
        while end < samples.len() && samples[end] == value {
            end += 1;
        }
        if index != 0 {
            histogram.push(',');
        }
        histogram.push_str(&format!("[{value},{}]", end - index));
        index = end;
    }
    histogram.push(']');
    format!(
        "{{\"samples\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},\"histogram\":{histogram}}}",
        samples.len(),
        q(1, 2),
        q(95, 100),
        q(99, 100),
        q(999, 1000),
        q(1, 1)
    )
}
fn run(args: Args) {
    let cpus = allowed_cpus();
    assert!(
        args.threads < cpus.len(),
        "need workers plus coordinator CPUs"
    );
    let coordinator_pin_ok = pin(cpus[0]);
    // Harness oracle work is outside every engine lifecycle clock.
    let keys = keys(args.n);
    let expected = args.expected();
    let memory_before = memory();
    let full_cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
    let full_begin = Instant::now();
    let backend = Backend::new(&args.backend, args.n, args.threads + 1);
    {
        let mut client = backend.client(0);
        for key in &keys {
            client.insert(*key, Payload::new(0, args.bytes));
        }
    }
    let setup_ns = full_begin.elapsed().as_nanos() as u64;
    let begin_prepare = Instant::now();
    let start = Start {
        ready: Barrier::new(args.threads + 1),
        go: Barrier::new(args.threads + 1),
        epoch: OnceLock::new(),
    };
    let (mut workers, began, cpu_start, prepare_ns, memory_ready) = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for thread in 0..args.threads {
            let (args, backend, keys, start) = (&args, &backend, &keys, &start);
            let cpu = cpus[thread + 1];
            handles.push(scope.spawn(move || worker(backend, args, keys, thread, cpu, start)));
        }
        start.ready.wait();
        let memory_ready = memory();
        let prepare_ns = begin_prepare.elapsed().as_nanos() as u64;
        let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
        let began = Instant::now();
        start.epoch.set(began).unwrap();
        start.go.wait();
        let workers: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        (workers, began, cpu_start, prepare_ns, memory_ready)
    });
    let phase_ns = began.elapsed().as_nanos() as u64;
    let phase_cpu_ns = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID) - cpu_start;
    let validation_start = Instant::now();
    backend.client(0).validate(&keys, &expected, args.bytes);
    let validation_ns = validation_start.elapsed().as_nanos() as u64;
    let drop_start = Instant::now();
    drop(backend);
    let drop_ns = drop_start.elapsed().as_nanos() as u64;
    let finished = Instant::now();
    let finished_cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
    let lifecycle_ns = finished.duration_since(began).as_nanos() as u64;
    let lifecycle_cpu_ns = finished_cpu - cpu_start;
    let full_lifecycle_ns = finished.duration_since(full_begin).as_nanos() as u64;
    let full_lifecycle_cpu_ns = finished_cpu - full_cpu_start;
    let memory_after_drop = memory();
    let total_reads = (args.operations / 100 * args.read_percent * args.threads) as u64;
    let total_writes = (args.operations * args.threads) as u64 - total_reads;
    let mut read_samples = Vec::new();
    let mut write_samples = Vec::new();
    let mut worker_json = Vec::new();
    for result in &mut workers {
        worker_json.push(format!("{{\"thread\":{},\"pin_ok\":{},\"start_lag_ns\":{},\"finish_ns\":{},\"cpu_ns\":{},\"checksum\":{},\"operations\":{}}}", result.thread, result.pin_ok, result.start_lag_ns, result.finish_ns, result.cpu_ns, result.checksum, args.operations));
        read_samples.append(&mut result.reads);
        write_samples.append(&mut result.writes);
    }
    let reads = distribution(&mut read_samples);
    let writes = distribution(&mut write_samples);
    let count = total_reads + total_writes;
    println!(
        concat!(
            "{{\"backend\":\"{}\",\"operation\":\"{}\",\"pattern\":\"{}\",\"threads\":{},",
            "\"operations_per_thread\":{},\"read_percent\":{},\"payload_bytes\":{},\"pass\":\"{}\",\"keys\":{},\"shards\":{},",
            "\"completed_reads\":{},\"completed_writes\":{},\"setup_ns\":{},\"prepare_ns\":{},\"phase_ns\":{},\"phase_cpu_ns\":{},",
            "\"validation_ns\":{},\"drop_ns\":{},\"lifecycle_ns\":{},\"lifecycle_cpu_ns\":{},",
            "\"full_lifecycle_ns\":{},\"full_lifecycle_cpu_ns\":{},",
            "\"ops_per_s\":{:.6},\"lifecycle_ops_per_s\":{:.6},\"phase_cpu_ns_per_op\":{:.6},",
            "\"coordinator_pin_ok\":{},\"memory_before\":{},\"memory_ready\":{},\"memory_after_drop\":{},",
            "\"workers\":[{}],\"read_latency\":{},\"write_latency\":{},\"correct\":true}}"
        ),
        args.backend,
        args.operation,
        args.pattern,
        args.threads,
        args.operations,
        args.read_percent,
        args.bytes,
        args.pass,
        args.n,
        SHARDS,
        total_reads,
        total_writes,
        setup_ns,
        prepare_ns,
        phase_ns,
        phase_cpu_ns,
        validation_ns,
        drop_ns,
        lifecycle_ns,
        lifecycle_cpu_ns,
        full_lifecycle_ns,
        full_lifecycle_cpu_ns,
        count as f64 * 1e9 / phase_ns as f64,
        count as f64 * 1e9 / lifecycle_ns as f64,
        phase_cpu_ns as f64 / count as f64,
        coordinator_pin_ok,
        memory_before,
        memory_ready,
        memory_after_drop,
        worker_json.join(","),
        reads,
        writes
    );
}
fn main() {
    let input: Vec<_> = std::env::args().collect();
    assert!(
        matches!(input.len(), 9 | 10),
        "BACKEND point|pair|churn uniform|hot THREADS OPS_PER_THREAD READ_PERCENT BYTES throughput|latency [KEYS=1024]"
    );
    let args = Args {
        backend: input[1].clone(),
        operation: input[2].clone(),
        pattern: input[3].clone(),
        threads: input[4].parse().unwrap(),
        operations: input[5].parse().unwrap(),
        read_percent: input[6].parse().unwrap(),
        bytes: input[7].parse().unwrap(),
        pass: input[8].clone(),
        n: input.get(9).map_or(1024, |n| n.parse().unwrap()),
    };
    assert!(matches!(
        args.operation.as_str(),
        "point" | "pair" | "churn"
    ));
    assert!(matches!(args.pattern.as_str(), "uniform" | "hot"));
    assert!(matches!(args.pass.as_str(), "throughput" | "latency"));
    assert!(args.n.is_power_of_two() && args.n >= SHARDS && args.bytes.is_power_of_two());
    assert!((1..=8).contains(&args.threads) && args.threads <= SHARDS);
    assert!(args.operations > 0 && args.operations.is_multiple_of(100) && args.read_percent <= 100);
    assert!(
        args.operation != "churn" || args.pattern == "uniform",
        "churn uses distinct per-worker keys"
    );
    run(args);
}
