//! Frozen round-six workload with a minimal inline-store backend adapter.
//! Derived from e6365ab504eba8e254b7bf10d09a447700c22b2b; timings remain exploratory.
use local_frontier_inline::{Client as InlineClient, Store as InlineStore};
use local_frontier_research::{Change, Client as LocalClient, Mode, Store as LocalStore};
use nazo_state::Store as BaselineStore;
use std::hash::{BuildHasher, Hasher};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::{Duration, Instant};

const SHARDS: usize = 16;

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

// No Clone and no globally shared diagnostic counter. Each operation genuinely
// allocates, initializes, reads and destroys its Vec and String storage.
struct Payload {
    version: u64,
    bytes: Vec<u8>,
    label: String,
}

impl Payload {
    fn new(version: u64, bytes: usize) -> Self {
        Self {
            version,
            // Always nonzero: the complete payload is physically written by
            // memset, including initial values and every 256th update.
            bytes: vec![(version as u8) | 1; bytes],
            label: String::from("native-state-payload"),
        }
    }
    #[inline]
    fn sample(&self, probe: usize) -> u64 {
        let selected = self.bytes[probe & (self.bytes.len() - 1)];
        assert_eq!(
            selected,
            (self.version as u8) | 1,
            "native bytes/version mismatch"
        );
        let label_byte = self.label.as_bytes()[0];
        assert_eq!(label_byte, b'n');
        self.version
            .wrapping_add(u64::from(selected))
            .wrapping_add(u64::from(label_byte))
    }
}

enum Backend {
    Inline(InlineStore<u64, Payload, ExperimentHash>),
    Local(LocalStore<u64, Payload, ExperimentHash>),
    Baseline(BaselineStore<u64, Payload, ExperimentHash>),
}

enum Client<'a> {
    Inline(InlineClient<'a, u64, Payload, ExperimentHash>),
    Local(LocalClient<'a, u64, Payload, ExperimentHash>),
    Baseline(&'a BaselineStore<u64, Payload, ExperimentHash>),
}

impl Backend {
    fn new(label: &str, n: usize, participants: usize) -> Self {
        match label {
            "baseline" => Self::Baseline(BaselineStore::with_hasher_and_shards(
                n,
                SHARDS,
                ExperimentHash,
            )),
            "scoped" => Self::Local(LocalStore::with_hasher_and_shards(
                n,
                SHARDS,
                participants,
                ExperimentHash,
                Mode::Scoped,
            )),
            "inline" => Self::Inline(InlineStore::with_hasher_and_shards(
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
            Self::Inline(store) => Client::Inline(store.participant(index)),
            Self::Local(store) => Client::Local(store.participant(index)),
            Self::Baseline(store) => Client::Baseline(store),
        }
    }
}

impl Client<'_> {
    fn insert(&mut self, key: u64, value: Payload) {
        match self {
            Self::Inline(client) => {
                drop(client.insert(key, value));
            }
            Self::Local(client) => {
                drop(client.insert(key, value));
            }
            Self::Baseline(store) => {
                drop(store.insert(key, value));
            }
        }
    }
    #[inline]
    fn point(&mut self, key: &u64, probe: usize) -> u64 {
        match self {
            Self::Inline(client) => client.read(key, |p| black_box(p.unwrap()).sample(probe)),
            Self::Local(client) => client.read(key, |p| black_box(p.unwrap()).sample(probe)),
            Self::Baseline(store) => store.read(key, |p| black_box(p.unwrap()).sample(probe)),
        }
    }
    #[inline]
    fn version(&mut self, key: &u64) -> u64 {
        match self {
            Self::Inline(client) => client.read(key, |p| p.unwrap().version),
            Self::Local(client) => client.read(key, |p| p.unwrap().version),
            Self::Baseline(store) => store.read(key, |p| p.unwrap().version),
        }
    }
    #[inline]
    fn update(&mut self, key: u64, bytes: usize) -> u64 {
        let callback = |entry: Option<nazo_state::EntryRef<'_, Payload>>| {
            let next = entry.unwrap().value.version + 1;
            (Change::set(Payload::new(next, bytes)), next)
        };
        match self {
            Self::Inline(client) => client.update(key, callback),
            Self::Local(client) => client.update(key, callback),
            Self::Baseline(store) => store.update(key, callback),
        }
    }
    #[inline]
    fn pair_read(&mut self, keys: [u64; 2], probe: usize) -> u64 {
        let callback = |entries: [Option<nazo_state::EntryRef<'_, Payload>>; 2]| {
            let [left, right] = entries.map(|e| e.unwrap().value);
            assert_eq!(left.version, right.version, "fractured transaction read");
            let checksum = black_box(left)
                .sample(probe)
                .wrapping_add(black_box(right).sample(probe));
            ([Change::Keep, Change::Keep], checksum)
        };
        match self {
            Self::Inline(client) => client.transaction(keys, callback).unwrap(),
            Self::Local(client) => client.transaction(keys, callback).unwrap(),
            Self::Baseline(store) => store.transaction(keys, callback).unwrap(),
        }
    }
    #[inline]
    fn pair_update(&mut self, keys: [u64; 2], bytes: usize) -> u64 {
        let callback = |entries: [Option<nazo_state::EntryRef<'_, Payload>>; 2]| {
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
        match self {
            Self::Inline(client) => client.transaction(keys, callback).unwrap(),
            Self::Local(client) => client.transaction(keys, callback).unwrap(),
            Self::Baseline(store) => store.transaction(keys, callback).unwrap(),
        }
    }
    fn total(&mut self, keys: &[u64]) -> u64 {
        keys.iter().map(|key| self.version(key)).sum()
    }
}

fn shard(key: u64) -> usize {
    ((ExperimentHash.hash_one(key) >> 32) as usize) & (SHARDS - 1)
}

fn keys(n: usize) -> Vec<u64> {
    assert!(n.is_multiple_of(SHARDS) && n >= SHARDS);
    let per_shard = n / SHARDS;
    let mut groups: Vec<Vec<u64>> = (0..SHARDS).map(|_| Vec::new()).collect();
    let mut next = 0u64;
    let mut remaining = n;
    while remaining != 0 {
        let home = shard(next);
        if groups[home].len() < per_shard {
            groups[home].push(next);
            remaining -= 1;
        }
        next += 1;
    }
    let keys: Vec<_> = groups.into_iter().flatten().collect();
    for (i, key) in keys.iter().copied().enumerate() {
        assert_eq!(shard(key), i / per_shard);
    }
    keys
}

fn pin(cpu: usize) -> bool {
    let Ok(path) = std::fs::read_link("/proc/thread-self") else {
        return false;
    };
    let Some(tid) = path.file_name() else {
        return false;
    };
    std::process::Command::new("taskset")
        .args(["-pc", &cpu.to_string(), &tid.to_string_lossy()])
        .output()
        .is_ok_and(|out| out.status.success())
}

struct Args {
    backend: String,
    n: usize,
    bytes: usize,
    readers: usize,
    writers: usize,
    pattern: String,
    pair: bool,
    mode: String,
    duration: Duration,
}

impl Args {
    fn write_pair(&self, keys: &[u64], writer: usize, op: u64) -> [u64; 2] {
        let group = match self.pattern.as_str() {
            "hot" => 0,
            "mixed" if !op.is_multiple_of(10) => 0,
            "mixed" => writer + 1,
            "disjoint" => writer,
            _ => unreachable!(),
        };
        let per = self.n / SHARDS;
        [keys[group * 2 * per], keys[(group * 2 + 1) * per]]
    }
    fn read(&self, client: &mut Client<'_>, keys: &[u64], tid: usize, op: u64) -> u64 {
        if self.pair {
            let group = (op as usize + tid) % self.writers.max(1);
            client.pair_read(self.write_pair(keys, group, op), op as usize)
        } else {
            let index = match self.pattern.as_str() {
                "hot" => 0,
                "mixed" if !op.is_multiple_of(10) => 0,
                _ => (op as usize).wrapping_mul(104729).wrapping_add(tid * 17) & (self.n - 1),
            };
            client.point(black_box(&keys[index]), black_box(op as usize))
        }
    }
    fn write(&self, client: &mut Client<'_>, keys: &[u64], tid: usize, op: u64) -> u64 {
        let pair = self.write_pair(keys, tid, op);
        if self.pair {
            client.pair_update(black_box(pair), black_box(self.bytes))
        } else {
            client.update(black_box(pair[0]), black_box(self.bytes))
        }
    }
}

#[derive(Default)]
struct Stats {
    operations: u64,
    elapsed_ns: u64,
    checksum: u64,
    pin_ok: bool,
    samples: Vec<u64>,
    phase_ns: u64,
    validation_ns: u64,
    drop_ns: u64,
    lifecycle_ns: u64,
    before_versions: u64,
    after_versions: u64,
    completed_writes: u64,
    start_lag_ns: u64,
}

impl Stats {
    fn absorb(&mut self, mut other: Self) {
        self.operations += other.operations;
        self.elapsed_ns = self.elapsed_ns.max(other.elapsed_ns);
        self.checksum = self.checksum.wrapping_add(other.checksum);
        self.pin_ok &= other.pin_ok;
        self.start_lag_ns = self.start_lag_ns.max(other.start_lag_ns);
        self.samples.append(&mut other.samples);
    }
    fn print(&mut self, args: &Args, role: &str, correct: bool) {
        self.samples.sort_unstable();
        let quantile = |numerator: usize, denominator: usize| {
            self.samples
                .get(self.samples.len().saturating_sub(1) * numerator / denominator)
                .map_or_else(|| "null".into(), u64::to_string)
        };
        let rate = if self.elapsed_ns == 0 {
            0.0
        } else {
            self.operations as f64 * 1e9 / self.elapsed_ns as f64
        };
        let completed_rate = if self.lifecycle_ns == 0 {
            0.0
        } else {
            self.completed_writes as f64 * 1e9 / self.lifecycle_ns as f64
        };
        println!(
            concat!(
                "{{\"backend\":\"{}\",\"mode\":\"{}\",\"role\":\"{}\",",
                "\"keys\":{},\"shards\":{},\"payload_bytes\":{},\"readers\":{},\"writers\":{},",
                "\"pattern\":\"{}\",\"operation\":\"{}\",",
                "\"operations\":{},\"elapsed_ns\":{},\"ops_per_s\":{:.6},\"checksum\":{},",
                "\"samples\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},",
                "\"phase_ns\":{},\"validation_ns\":{},\"drop_ns\":{},\"lifecycle_ns\":{},",
                "\"before_versions\":{},\"after_versions\":{},\"completed_writes\":{},",
                "\"completed_writes_per_lifecycle_s\":{:.6},\"start_lag_ns\":{},\"pin_ok\":{},\"correct\":{}}}"
            ),
            args.backend,
            args.mode,
            role,
            args.n,
            SHARDS,
            args.bytes,
            args.readers,
            args.writers,
            args.pattern,
            if args.pair { "pair" } else { "point" },
            self.operations,
            self.elapsed_ns,
            rate,
            self.checksum,
            self.samples.len(),
            quantile(1, 2),
            quantile(95, 100),
            quantile(99, 100),
            quantile(999, 1000),
            quantile(1, 1),
            self.phase_ns,
            self.validation_ns,
            self.drop_ns,
            self.lifecycle_ns,
            self.before_versions,
            self.after_versions,
            self.completed_writes,
            completed_rate,
            self.start_lag_ns,
            self.pin_ok,
            correct
        );
    }
}

struct Start {
    ready: Barrier,
    go: Barrier,
    epoch: OnceLock<Instant>,
}

fn worker(
    backend: &Backend,
    args: &Args,
    keys: &[u64],
    role: &str,
    worker: usize,
    start: &Start,
) -> Stats {
    let participant = if role == "reader" {
        worker + 1
    } else {
        args.readers + worker + 1
    };
    let pin_ok = pin(participant);
    let mut client = backend.client(participant);
    for op in 0..32 {
        black_box(if role == "reader" {
            args.read(&mut client, keys, worker, op)
        } else {
            args.write(&mut client, keys, worker, op)
        });
    }
    start.ready.wait();
    start.go.wait();
    let began = *start
        .epoch
        .get()
        .expect("coordinator establishes the common window");
    let mut stats = Stats {
        pin_ok,
        start_lag_ns: began.elapsed().as_nanos() as u64,
        ..Stats::default()
    };
    let latency = args.mode == "latency";
    let block = if role == "reader" { 64 } else { 16 };
    let mut sampler = 0x9e37_79b9_7f4a_7c15_u64 ^ participant as u64;
    while began.elapsed() < args.duration {
        for _ in 0..block {
            let sampled = latency
                && if role == "writer" {
                    true
                } else {
                    // Pseudorandom admission avoids aliasing the 90/10 hot/private
                    // schedule or a periodic maintenance operation.
                    sampler ^= sampler << 13;
                    sampler ^= sampler >> 7;
                    sampler ^= sampler << 17;
                    sampler & 15 == 0
                };
            let before = sampled.then(Instant::now);
            let value = if role == "reader" {
                args.read(&mut client, keys, worker, stats.operations)
            } else {
                args.write(&mut client, keys, worker, stats.operations)
            };
            if let Some(before) = before {
                stats.samples.push(before.elapsed().as_nanos() as u64);
            }
            stats.checksum = stats.checksum.wrapping_add(value);
            stats.operations += 1;
        }
    }
    stats.elapsed_ns = began.elapsed().as_nanos() as u64;
    black_box(stats.checksum);
    stats
}

fn run(args: &Args) {
    let main_pin = pin(0);
    let keys = keys(args.n);
    let backend = Backend::new(&args.backend, args.n, args.readers + args.writers + 1);
    {
        let mut client = backend.client(0);
        for key in &keys {
            client.insert(*key, Payload::new(0, args.bytes));
        }
    }
    let start = Start {
        ready: Barrier::new(args.readers + args.writers + 1),
        go: Barrier::new(args.readers + args.writers + 1),
        epoch: OnceLock::new(),
    };
    let (mut reads, mut writes, before_versions, began) = std::thread::scope(|scope| {
        let mut readers = Vec::new();
        let mut writers = Vec::new();
        for tid in 0..args.readers {
            let (backend, keys, start) = (&backend, &keys, &start);
            readers.push(scope.spawn(move || worker(backend, args, keys, "reader", tid, start)));
        }
        for tid in 0..args.writers {
            let (backend, keys, start) = (&backend, &keys, &start);
            writers.push(scope.spawn(move || worker(backend, args, keys, "writer", tid, start)));
        }
        start.ready.wait();
        let before = backend.client(0).total(&keys);
        let began = Instant::now();
        start.epoch.set(began).unwrap();
        start.go.wait();
        let mut reads = Stats {
            pin_ok: main_pin,
            ..Stats::default()
        };
        let mut writes = Stats {
            pin_ok: main_pin,
            ..Stats::default()
        };
        for thread in readers {
            reads.absorb(thread.join().unwrap());
        }
        for thread in writers {
            writes.absorb(thread.join().unwrap());
        }
        (reads, writes, before, began)
    });
    let phase_ns = began.elapsed().as_nanos() as u64;
    let validation_start = Instant::now();
    let after_versions = backend.client(0).total(&keys);
    let increments = writes.operations * if args.pair { 2 } else { 1 };
    assert_eq!(
        after_versions,
        before_versions + increments,
        "lost or duplicated updates"
    );
    let validation_ns = validation_start.elapsed().as_nanos() as u64;
    let before_drop = Instant::now();
    drop(backend);
    let drop_ns = before_drop.elapsed().as_nanos() as u64;
    let mut lifecycle = Stats {
        pin_ok: reads.pin_ok && writes.pin_ok,
        phase_ns,
        validation_ns,
        drop_ns,
        lifecycle_ns: began.elapsed().as_nanos() as u64,
        before_versions,
        after_versions,
        completed_writes: writes.operations,
        ..Stats::default()
    };
    reads.print(args, "reader", true);
    writes.print(args, "writer", true);
    lifecycle.print(args, "lifecycle", true);
}

fn main() {
    let input: Vec<_> = std::env::args().collect();
    assert_eq!(
        input.len(),
        10,
        "backend keys bytes readers writers pattern point|pair throughput|latency milliseconds"
    );
    let args = Args {
        backend: input[1].clone(),
        n: input[2].parse().unwrap(),
        bytes: input[3].parse().unwrap(),
        readers: input[4].parse().unwrap(),
        writers: input[5].parse().unwrap(),
        pattern: input[6].clone(),
        pair: input[7] == "pair",
        mode: input[8].clone(),
        duration: Duration::from_millis(input[9].parse().unwrap()),
    };
    assert!(args.bytes.is_power_of_two() && args.n.is_power_of_two());
    assert!(args.writers <= 4 && args.readers + args.writers <= 8);
    assert!(matches!(
        args.pattern.as_str(),
        "disjoint" | "hot" | "mixed"
    ));
    assert!(matches!(args.mode.as_str(), "throughput" | "latency"));
    assert!(matches!(input[7].as_str(), "point" | "pair"));
    run(&args);
}
