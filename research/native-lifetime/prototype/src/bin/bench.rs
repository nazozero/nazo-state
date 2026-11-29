//! Frozen native lifetime experiment. This is not a production-engine benchmark.
use arc_swap::ArcSwap;
use native_lifetime_research::{Collector, Domain, Participant};
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, RwLock};
use std::time::{Duration, Instant};

struct Payload {
    version: u64,
    bytes: Box<[u8]>,
}

impl Payload {
    fn new(version: u64, bytes: usize) -> Self {
        Self {
            version,
            bytes: vec![version as u8; bytes].into_boxed_slice(),
        }
    }

    #[inline]
    fn sample(&self, probe: usize) -> u64 {
        let byte = self.bytes[probe % self.bytes.len()];
        assert_eq!(byte, self.version as u8, "inconsistent native payload");
        self.version.wrapping_add(u64::from(byte))
    }
}

struct Entry {
    key: usize,
    value: Payload,
    #[allow(dead_code)]
    deadline: Option<u64>,
}

struct Descriptor {
    hash: u64,
    entry: Arc<Entry>,
}

impl Clone for Descriptor {
    fn clone(&self) -> Self {
        Self {
            hash: self.hash,
            entry: Arc::clone(&self.entry),
        }
    }
}

type View = Vec<Descriptor>;

fn initial(n: usize, bytes: usize, hash: &RandomState) -> View {
    let mut view: Vec<_> = (0..n)
        .map(|key| Descriptor {
            hash: hash.hash_one(key),
            entry: Arc::new(Entry {
                key,
                value: Payload::new(0, bytes),
                deadline: None,
            }),
        })
        .collect();
    view.sort_unstable_by_key(|d| d.hash);
    view
}

fn locate<'a>(view: &'a View, hash: &RandomState, key: usize) -> &'a Arc<Entry> {
    let hash = hash.hash_one(key);
    let begin = view.partition_point(|d| d.hash < hash);
    &view[begin..]
        .iter()
        .take_while(|d| d.hash == hash)
        .find(|d| d.entry.key == key)
        .unwrap()
        .entry
}

fn staged(base: &View, key: usize, bytes: usize, hash: &RandomState) -> View {
    let version = locate(base, hash, key).value.version + 1;
    let value = Payload::new(version, bytes);
    let mut next = base.clone();
    let hash = hash.hash_one(key);
    next.retain(|d| d.hash != hash || d.entry.key != key);
    next.push(Descriptor {
        hash,
        entry: Arc::new(Entry {
            key,
            value,
            deadline: None,
        }),
    });
    next.sort_unstable_by_key(|d| d.hash);
    next
}

trait Client {
    fn point(&mut self, key: usize, probe: usize) -> u64;
    fn snapshot(&mut self, probe: usize) -> u64;
    fn update(&mut self, key: usize, bytes: usize) -> bool;
    fn total_versions(&mut self) -> u64;
}

#[derive(Default)]
struct Reclaim {
    roots: usize,
    entries: usize,
    pending_roots: usize,
    pending_entries: usize,
    detached_roots: usize,
}

trait Reclaimer {
    fn collect(&mut self) -> Reclaim;
}

struct Nothing;
impl Reclaimer for Nothing {
    fn collect(&mut self) -> Reclaim {
        Reclaim::default()
    }
}

trait Backend: Sync {
    type Client<'a>: Client
    where
        Self: 'a;
    type Collector<'a>: Reclaimer
    where
        Self: 'a;
    fn client(&self, id: usize) -> Self::Client<'_>;
    fn collector(&self) -> Self::Collector<'_>;
    fn label(&self) -> &'static str;
}

struct ArcBackend {
    root: ArcSwap<View>,
    hash: RandomState,
}
struct ArcClient<'a>(&'a ArcBackend);
impl Client for ArcClient<'_> {
    #[inline]
    fn point(&mut self, key: usize, probe: usize) -> u64 {
        let root = black_box(&self.0.root).load();
        let value = Arc::clone(locate(&root, &self.0.hash, key));
        drop(root);
        black_box(&value.value).sample(probe)
    }
    #[inline]
    fn snapshot(&mut self, probe: usize) -> u64 {
        let root = black_box(&self.0.root).load();
        root.iter().fold(0u64, |sum, d| {
            sum.wrapping_add(black_box(&d.entry.value).sample(probe))
        })
    }
    fn update(&mut self, key: usize, bytes: usize) -> bool {
        let root = black_box(&self.0.root).load();
        let next = Arc::new(staged(&root, key, bytes, &self.0.hash));
        let old = black_box(&self.0.root).compare_and_swap(&root, next);
        Arc::ptr_eq(&root, &old)
    }
    fn total_versions(&mut self) -> u64 {
        self.0
            .root
            .load()
            .iter()
            .map(|d| d.entry.value.version)
            .sum()
    }
}
impl Backend for ArcBackend {
    type Client<'a> = ArcClient<'a>;
    type Collector<'a> = Nothing;
    fn client(&self, _: usize) -> Self::Client<'_> {
        ArcClient(self)
    }
    fn collector(&self) -> Nothing {
        Nothing
    }
    fn label(&self) -> &'static str {
        "arc_swap"
    }
}

struct LockBackend {
    root: RwLock<Arc<View>>,
    hash: RandomState,
}
struct LockClient<'a>(&'a LockBackend);
impl Client for LockClient<'_> {
    #[inline]
    fn point(&mut self, key: usize, probe: usize) -> u64 {
        let root = black_box(&self.0.root).read().unwrap();
        let value = Arc::clone(locate(&root, &self.0.hash, key));
        drop(root);
        black_box(&value.value).sample(probe)
    }
    #[inline]
    fn snapshot(&mut self, probe: usize) -> u64 {
        let root = Arc::clone(&black_box(&self.0.root).read().unwrap());
        root.iter().fold(0u64, |sum, d| {
            sum.wrapping_add(black_box(&d.entry.value).sample(probe))
        })
    }
    fn update(&mut self, key: usize, bytes: usize) -> bool {
        let base = Arc::clone(&black_box(&self.0.root).read().unwrap());
        let next = Arc::new(staged(&base, key, bytes, &self.0.hash));
        let mut guard = black_box(&self.0.root).write().unwrap();
        if Arc::ptr_eq(&guard, &base) {
            let old = std::mem::replace(&mut *guard, next);
            drop(guard);
            drop(old);
            true
        } else {
            drop(guard);
            false
        }
    }
    fn total_versions(&mut self) -> u64 {
        self.0
            .root
            .read()
            .unwrap()
            .iter()
            .map(|d| d.entry.value.version)
            .sum()
    }
}
impl Backend for LockBackend {
    type Client<'a> = LockClient<'a>;
    type Collector<'a> = Nothing;
    fn client(&self, _: usize) -> Self::Client<'_> {
        LockClient(self)
    }
    fn collector(&self) -> Nothing {
        Nothing
    }
    fn label(&self) -> &'static str {
        "rwlock_arc"
    }
}

struct CutBackend(Domain<usize, Payload>);
struct CutClient<'a>(Participant<'a, usize, Payload>);
struct CutCollector<'a>(Collector<'a, usize, Payload>);

impl Client for CutClient<'_> {
    #[inline]
    fn point(&mut self, key: usize, probe: usize) -> u64 {
        let value = black_box(&mut self.0).get(black_box(&key)).unwrap();
        black_box(&*value).sample(probe)
    }
    #[inline]
    fn snapshot(&mut self, probe: usize) -> u64 {
        let root = black_box(&mut self.0).snapshot();
        root.iter().fold(0u64, |sum, (_, v)| {
            sum.wrapping_add(black_box(v).sample(probe))
        })
    }
    fn update(&mut self, key: usize, bytes: usize) -> bool {
        let root = black_box(&mut self.0).snapshot();
        let version = root.get(&key).unwrap().version + 1;
        root.try_replace(key, Payload::new(version, bytes)).is_ok()
    }
    fn total_versions(&mut self) -> u64 {
        self.0.snapshot().iter().map(|(_, v)| v.version).sum()
    }
}
impl Reclaimer for CutCollector<'_> {
    fn collect(&mut self) -> Reclaim {
        let collection = self.0.collect();
        Reclaim {
            roots: collection.reclaimed_views,
            entries: collection.reclaimed_objects,
            pending_roots: collection.retained_views,
            pending_entries: collection.retained_objects,
            detached_roots: collection.detached_views,
        }
    }
}
impl Backend for CutBackend {
    type Client<'a> = CutClient<'a>;
    type Collector<'a> = CutCollector<'a>;
    fn client(&self, id: usize) -> CutClient<'_> {
        CutClient(self.0.participant(id))
    }
    fn collector(&self) -> CutCollector<'_> {
        CutCollector(self.0.collector())
    }
    fn label(&self) -> &'static str {
        if cfg!(all(
            feature = "edge-ownership",
            feature = "release-narrowing"
        )) {
            "cut_partition_release"
        } else if cfg!(feature = "edge-ownership") {
            "cut_partition"
        } else if cfg!(all(feature = "edge-support", feature = "release-narrowing")) {
            "cut_edge_release"
        } else if cfg!(feature = "edge-support") {
            "cut_edge"
        } else if cfg!(feature = "release-narrowing") {
            "cut_release"
        } else {
            "cut"
        }
    }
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

#[derive(Default)]
struct Stats {
    operations: u64,
    attempts: u64,
    failed: u64,
    elapsed_ns: u64,
    checksum: u64,
    pin_ok: bool,
    samples: Vec<u64>,
    collector_passes: usize,
    collector_ns: u64,
    reclaimed_roots: usize,
    reclaimed_entries: usize,
    final_pending_roots: usize,
    final_pending_entries: usize,
    final_drain_ns: u64,
    max_pending_roots_observed: usize,
    max_retained_roots_observed: usize,
    max_retained_entries_observed: usize,
    pacing_skipped: u64,
    phase_wall_ns: u64,
    domain_drop_ns: u64,
    lifecycle_wall_ns: u64,
}

impl Stats {
    fn merge(&mut self, mut other: Self) {
        self.operations += other.operations;
        self.attempts += other.attempts;
        self.failed += other.failed;
        self.elapsed_ns = self.elapsed_ns.max(other.elapsed_ns);
        self.checksum = self.checksum.wrapping_add(other.checksum);
        self.pin_ok &= other.pin_ok;
        self.samples.append(&mut other.samples);
        self.pacing_skipped += other.pacing_skipped;
        self.absorb_collection(&other);
    }

    fn absorb_collection(&mut self, other: &Self) {
        self.collector_passes += other.collector_passes;
        self.collector_ns += other.collector_ns;
        self.reclaimed_roots += other.reclaimed_roots;
        self.reclaimed_entries += other.reclaimed_entries;
        self.final_drain_ns += other.final_drain_ns;
        if other.collector_passes != 0 || other.final_drain_ns != 0 {
            self.final_pending_roots = other.final_pending_roots;
            self.final_pending_entries = other.final_pending_entries;
        }
        self.max_pending_roots_observed = self
            .max_pending_roots_observed
            .max(other.max_pending_roots_observed);
        self.max_retained_roots_observed = self
            .max_retained_roots_observed
            .max(other.max_retained_roots_observed);
        self.max_retained_entries_observed = self
            .max_retained_entries_observed
            .max(other.max_retained_entries_observed);
    }

    fn take_collection(&mut self) -> Self {
        Self {
            collector_passes: std::mem::take(&mut self.collector_passes),
            collector_ns: std::mem::take(&mut self.collector_ns),
            reclaimed_roots: std::mem::take(&mut self.reclaimed_roots),
            reclaimed_entries: std::mem::take(&mut self.reclaimed_entries),
            final_pending_roots: std::mem::take(&mut self.final_pending_roots),
            final_pending_entries: std::mem::take(&mut self.final_pending_entries),
            final_drain_ns: std::mem::take(&mut self.final_drain_ns),
            max_pending_roots_observed: std::mem::take(&mut self.max_pending_roots_observed),
            max_retained_roots_observed: std::mem::take(&mut self.max_retained_roots_observed),
            max_retained_entries_observed: std::mem::take(&mut self.max_retained_entries_observed),
            ..Self::default()
        }
    }

    fn print(&mut self, args: &Args, backend: &str, role: &str, correct: bool) {
        self.samples.sort_unstable();
        let quantile = |num: usize, den: usize| {
            self.samples
                .get(self.samples.len().saturating_sub(1) * num / den)
                .map_or_else(|| "null".to_string(), |x| x.to_string())
        };
        let rate = if self.elapsed_ns == 0 {
            0.0
        } else {
            self.operations as f64 * 1e9 / self.elapsed_ns as f64
        };
        println!(
            concat!(
                "{{\"backend\":\"{}\",\"keys\":{},\"payload_bytes\":{},",
                "\"readers\":{},\"writers\":{},\"query\":\"{}\",\"write_pattern\":\"same_key\",\"mode\":\"{}\",\"role\":\"{}\",",
                "\"operations\":{},\"ops_per_s\":{:.6},\"elapsed_ns\":{},\"attempts\":{},\"failed\":{},",
                "\"samples\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},",
                "\"checksum\":{},\"pin_ok\":{},\"correct\":{},",
                "\"collector_passes\":{},\"collector_ns\":{},\"reclaimed_roots\":{},\"reclaimed_entries\":{},",
                "\"final_pending_roots\":{},\"final_pending_entries\":{},\"final_drain_ns\":{},",
                "\"max_pending_roots_observed\":{},\"max_retained_roots_observed\":{},\"max_retained_entries_observed\":{},",
                "\"offered_writes_per_s\":{},\"collector_policy\":\"{}\",\"pacing_skipped\":{},",
                "\"phase_wall_ns\":{},\"domain_drop_ns\":{},\"lifecycle_wall_ns\":{}}}"
            ),
            backend,
            args.keys,
            args.bytes,
            args.readers,
            args.writers,
            args.query,
            args.mode,
            role,
            self.operations,
            rate,
            self.elapsed_ns,
            self.attempts,
            self.failed,
            self.samples.len(),
            quantile(1, 2),
            quantile(95, 100),
            quantile(99, 100),
            quantile(999, 1000),
            self.checksum,
            self.pin_ok,
            correct,
            self.collector_passes,
            self.collector_ns,
            self.reclaimed_roots,
            self.reclaimed_entries,
            self.final_pending_roots,
            self.final_pending_entries,
            self.final_drain_ns,
            self.max_pending_roots_observed,
            self.max_retained_roots_observed,
            self.max_retained_entries_observed,
            args.offered_writes_per_s,
            args.collector_policy,
            self.pacing_skipped,
            self.phase_wall_ns,
            self.domain_drop_ns,
            self.lifecycle_wall_ns
        );
    }
}

struct Args {
    keys: usize,
    bytes: usize,
    readers: usize,
    writers: usize,
    query: String,
    mode: String,
    duration: Duration,
    offered_writes_per_s: u64,
    collector_policy: String,
}

fn reader_loop(client: &mut impl Client, args: &Args, tid: usize, barrier: &Barrier) -> Stats {
    let pin_ok = pin(tid + 1);
    // Warm thread-local mechanisms without racing the measured writers.
    for op in 0..256 {
        black_box(client.point(op % args.keys, op));
    }
    barrier.wait();
    let start = Instant::now();
    let latency = args.mode == "latency";
    let sample_interval = if args.query == "snapshot" { 1 } else { 64 };
    let mut stats = Stats {
        pin_ok,
        ..Stats::default()
    };
    while start.elapsed() < args.duration {
        for _ in 0..64 {
            let op = stats.operations as usize;
            let key = op.wrapping_mul(104729).wrapping_add(tid * 17) % args.keys;
            let sampled = latency && op.is_multiple_of(sample_interval);
            let before = sampled.then(Instant::now);
            let value = if args.query == "point" {
                client.point(black_box(key), black_box(op))
            } else {
                client.snapshot(black_box(op))
            };
            if let Some(before) = before {
                stats.samples.push(before.elapsed().as_nanos() as u64);
            }
            stats.checksum = stats.checksum.wrapping_add(value);
            stats.operations += 1;
        }
    }
    stats.elapsed_ns = start.elapsed().as_nanos() as u64;
    black_box(stats.checksum);
    stats
}

fn collect_step(stats: &mut Stats, collector: &mut dyn Reclaimer, final_drain: bool) {
    let start = Instant::now();
    let reclaimed = collector.collect();
    let ns = start.elapsed().as_nanos() as u64;
    if final_drain {
        stats.final_drain_ns += ns;
    } else {
        stats.collector_ns += ns;
        stats.collector_passes += 1;
    }
    stats.max_pending_roots_observed = stats
        .max_pending_roots_observed
        .max(stats.final_pending_roots + reclaimed.detached_roots);
    stats.max_retained_roots_observed = stats
        .max_retained_roots_observed
        .max(reclaimed.pending_roots);
    stats.max_retained_entries_observed = stats
        .max_retained_entries_observed
        .max(reclaimed.pending_entries);
    stats.reclaimed_roots += reclaimed.roots;
    stats.reclaimed_entries += reclaimed.entries;
    stats.final_pending_roots = reclaimed.pending_roots;
    stats.final_pending_entries = reclaimed.pending_entries;
}

fn writer_loop(
    client: &mut impl Client,
    args: &Args,
    tid: usize,
    barrier: &Barrier,
    mut collector: Option<&mut dyn Reclaimer>,
) -> Stats {
    let pin_ok = pin(tid + 1);
    black_box(client.point(tid % args.keys, tid));
    barrier.wait();
    let start = Instant::now();
    let latency = args.mode == "latency";
    let period = (1_000_000_000 * args.writers as u64)
        .checked_div(args.offered_writes_per_s)
        .map(|ns| Duration::from_nanos(ns.max(1)))
        .unwrap_or(Duration::ZERO);
    let mut next_start = start;
    let mut stats = Stats {
        pin_ok,
        ..Stats::default()
    };
    while start.elapsed() < args.duration {
        for _ in 0..16 {
            if !period.is_zero() {
                while Instant::now() < next_start {
                    std::hint::spin_loop();
                }
                let actual_start = Instant::now();
                stats.pacing_skipped += (actual_start
                    .saturating_duration_since(next_start)
                    .as_nanos()
                    / period.as_nanos()) as u64;
                // Reschedule from the actual start: never catch up after a pause.
                next_start = actual_start + period;
            }
            let key = 0usize;
            // Every latency-pass write is sampled; a 1/4 periodic sampler could
            // systematically miss or oversample the 64th inline collection.
            let before = latency.then(Instant::now);
            loop {
                stats.attempts += 1;
                if client.update(black_box(key), black_box(args.bytes)) {
                    break;
                }
                stats.failed += 1;
            }
            stats.operations += 1;
            if stats.operations.is_multiple_of(64)
                && let Some(collector) = collector.as_deref_mut()
            {
                collect_step(&mut stats, collector, false);
            }
            if let Some(before) = before {
                stats.samples.push(before.elapsed().as_nanos() as u64);
            }
        }
    }
    stats.elapsed_ns = start.elapsed().as_nanos() as u64;
    stats
}

fn run<B: Backend>(backend: B, args: &Args) {
    let main_pin = pin(0);
    let label = backend.label();
    let mut coordinator = backend.client(args.readers + args.writers);
    for op in 0..32 {
        while !coordinator.update(op % args.keys, args.bytes) {}
    }
    for op in 0..512 {
        black_box(coordinator.point(op % args.keys, op));
    }
    let before_versions = coordinator.total_versions();
    let barrier = Barrier::new(args.readers + args.writers + 2);
    let stop = AtomicBool::new(false);
    let readers_done = AtomicBool::new(false);
    let inline = args.collector_policy == "inline64";
    let (mut reader_stats, mut writer_stats, mut collect_stats, phase_start) =
        std::thread::scope(|scope| {
            let backend = &backend;
            let mut readers = Vec::new();
            let mut writers = Vec::new();
            for tid in 0..args.readers {
                let barrier = &barrier;
                readers.push(scope.spawn(move || {
                    let mut client = backend.client(tid);
                    reader_loop(&mut client, args, tid, barrier)
                }));
            }
            for index in 0..args.writers {
                let tid = args.readers + index;
                let barrier = &barrier;
                let readers_done = &readers_done;
                writers.push(scope.spawn(move || {
                    let mut client = backend.client(tid);
                    // Only one writer is admitted in inline64 mode. This sole
                    // capability is never simultaneously owned by the background worker.
                    let mut collector = inline.then(|| backend.collector());
                    if let Some(collector) = collector.as_mut() {
                        let _ = collector.collect();
                    }
                    let mut stats = writer_loop(
                        &mut client,
                        args,
                        tid,
                        barrier,
                        collector.as_mut().map(|c| c as &mut dyn Reclaimer),
                    );
                    if let Some(collector) = collector.as_mut() {
                        while !readers_done.load(Ordering::Acquire) {
                            std::thread::yield_now();
                        }
                        collect_step(&mut stats, collector, true);
                    }
                    stats
                }));
            }
            let collector_thread = scope.spawn(|| {
                let mut collector = (!inline).then(|| backend.collector());
                if let Some(collector) = collector.as_mut() {
                    let _ = collector.collect();
                }
                let mut stats = Stats {
                    pin_ok: pin(0),
                    ..Stats::default()
                };
                barrier.wait();
                let start = Instant::now();
                while !stop.load(Ordering::Acquire) {
                    if let Some(collector) = collector.as_mut() {
                        collect_step(&mut stats, collector, false);
                    }
                    std::thread::sleep(Duration::from_micros(200));
                }
                stats.elapsed_ns = start.elapsed().as_nanos() as u64;
                if let Some(collector) = collector.as_mut() {
                    collect_step(&mut stats, collector, true);
                }
                stats
            });
            // Start before releasing the common barrier so coordinator scheduling
            // cannot hide worker time. Any remaining setup wait is charged too.
            let phase_start = Instant::now();
            barrier.wait();
            let mut r = Stats {
                pin_ok: main_pin,
                ..Stats::default()
            };
            let mut w = Stats {
                pin_ok: main_pin,
                ..Stats::default()
            };
            for handle in readers {
                r.merge(handle.join().unwrap());
            }
            readers_done.store(true, Ordering::Release);
            for handle in writers {
                w.merge(handle.join().unwrap());
            }
            stop.store(true, Ordering::Release);
            (r, w, collector_thread.join().unwrap(), phase_start)
        });
    if inline {
        collect_stats.absorb_collection(&writer_stats.take_collection());
    }
    collect_stats.phase_wall_ns = phase_start.elapsed().as_nanos() as u64;
    let after_versions = coordinator.total_versions();
    let correct = after_versions == before_versions + writer_stats.operations;
    assert!(correct, "lost or duplicated logical update");
    drop(coordinator);
    let domain_drop_start = Instant::now();
    drop(backend);
    collect_stats.domain_drop_ns = domain_drop_start.elapsed().as_nanos() as u64;
    collect_stats.lifecycle_wall_ns = phase_start.elapsed().as_nanos() as u64;
    reader_stats.print(args, label, "reader", correct);
    writer_stats.print(args, label, "writer", correct);
    collect_stats.print(args, label, "collector", correct);
}

fn main() {
    let argv: Vec<_> = std::env::args().collect();
    assert!(
        (9..=11).contains(&argv.len()),
        "backend keys payload_bytes readers writers query mode milliseconds [total_writes_per_s] [background|inline64]"
    );
    let args = Args {
        keys: argv[2].parse().unwrap(),
        bytes: argv[3].parse().unwrap(),
        readers: argv[4].parse().unwrap(),
        writers: argv[5].parse().unwrap(),
        query: argv[6].clone(),
        mode: argv[7].clone(),
        duration: Duration::from_millis(argv[8].parse().unwrap()),
        offered_writes_per_s: argv.get(9).map_or(0, |s| s.parse().unwrap()),
        collector_policy: argv
            .get(10)
            .cloned()
            .unwrap_or_else(|| "background".to_string()),
    };
    assert!(args.keys > 0 && args.bytes > 0 && args.readers + args.writers > 0);
    assert!(args.readers + args.writers <= 8);
    assert!(matches!(args.query.as_str(), "point" | "snapshot"));
    assert!(matches!(args.mode.as_str(), "throughput" | "latency"));
    assert!(matches!(
        args.collector_policy.as_str(),
        "background" | "inline64"
    ));
    assert!(args.collector_policy != "inline64" || args.writers == 1);
    match argv[1].as_str() {
        "cut" => run(
            CutBackend(Domain::new(
                (0..args.keys)
                    .map(|key| (key, Payload::new(0, args.bytes)))
                    .collect(),
                args.readers + args.writers + 1,
            )),
            &args,
        ),
        "arc_swap" => {
            let hash = RandomState::new();
            let root = ArcSwap::from_pointee(initial(args.keys, args.bytes, &hash));
            run(ArcBackend { root, hash }, &args);
        }
        "rwlock_arc" => {
            let hash = RandomState::new();
            let root = RwLock::new(Arc::new(initial(args.keys, args.bytes, &hash)));
            run(LockBackend { root, hash }, &args);
        }
        _ => panic!("unknown backend"),
    }
}
