//! Retained native objects, real touched pressure, and allocator RSS/PSS.
//! This is a lifecycle experiment, not a lookup-throughput comparison.
use arc_swap::ArcSwap;
use native_lifetime_research::{Change, Domain, SnapshotGuard, ValueGuard};
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const N: usize = 64;
const BYTES: usize = 16 * 1024;
const VERSIONS: usize = 32;
const BORROWS: usize = 4;

#[derive(Default)]
struct Counts {
    created: AtomicUsize,
    dropped: AtomicUsize,
}
struct Native {
    version: usize,
    bytes: Box<[u8]>,
    counts: Arc<Counts>,
}
impl Native {
    fn new(version: usize, counts: &Arc<Counts>) -> Self {
        counts.created.fetch_add(1, SeqCst);
        Self {
            version,
            bytes: vec![version as u8; BYTES].into_boxed_slice(),
            counts: Arc::clone(counts),
        }
    }
    fn check(&self, version: usize) {
        assert_eq!(self.version, version);
        for &byte in self.bytes.iter().step_by(4096) {
            assert_eq!(byte, version as u8);
        }
        black_box(&self.bytes);
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.counts.dropped.fetch_add(1, SeqCst);
    }
}

fn rss_pss() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let number = |name: &str| -> u64 {
        text.lines()
            .find_map(|line| {
                line.strip_prefix(name)?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
            .unwrap()
    };
    (number("Rss:"), number("Pss:"))
}

fn record(backend: &str, mode: &str, phase: &str, counts: &Counts, expected: usize) {
    let created = counts.created.load(SeqCst);
    let dropped = counts.dropped.load(SeqCst);
    let live = created - dropped;
    assert_eq!(live, expected, "exact native support at {phase}");
    let (rss, pss) = rss_pss();
    println!(
        "{{\"backend\":\"{backend}\",\"mode\":\"{mode}\",\"phase\":\"{phase}\",\"created\":{created},\"dropped\":{dropped},\"live\":{live},\"live_payload_bytes\":{},\"rss_kib\":{rss},\"pss_kib\":{pss}}}",
        live * BYTES
    );
}

fn pressure() -> Vec<u8> {
    let mut pressure = vec![0; 64 * 1024 * 1024];
    black_box(&mut pressure).fill(0x5a);
    assert_eq!(
        pressure
            .iter()
            .step_by(4096)
            .map(|&v| u64::from(v))
            .sum::<u64>(),
        90 * 16384
    );
    pressure
}

enum Held<'a> {
    Points(Vec<ValueGuard<'a, usize, Native>>),
    Root(SnapshotGuard<'a, usize, Native>),
}
impl Held<'_> {
    fn check(&self) {
        match self {
            Self::Points(values) => values.iter().for_each(|v| v.check(0)),
            Self::Root(root) => root.iter().for_each(|(_, v)| v.check(0)),
        }
    }
}

fn cut(mode: &str) {
    let counts = Arc::new(Counts::default());
    let domain = Domain::new(
        (0..N).map(|key| (key, Native::new(0, &counts))).collect(),
        BORROWS + 1,
    );
    let mut readers: Vec<_> = (0..BORROWS).map(|id| domain.participant(id)).collect();
    let mut writer = domain.participant(BORROWS);
    let mut collector = domain.collector();
    let held = if mode == "point" {
        Held::Points(
            readers
                .iter_mut()
                .enumerate()
                .map(|(key, p)| p.get(&key).unwrap())
                .collect(),
        )
    } else {
        Held::Root(readers[0].snapshot())
    };
    record("cut", mode, "initial", &counts, N);
    for version in 1..=VERSIONS {
        writer
            .snapshot()
            .commit(
                (0..N)
                    .map(|key| Change::Put(key, Native::new(version, &counts)))
                    .collect(),
            )
            .unwrap();
        collector.collect();
        held.check();
    }
    let retained = if mode == "point" { BORROWS } else { N };
    record("cut", mode, "held_after_updates", &counts, N + retained);
    let pressure = pressure();
    held.check();
    record("cut", mode, "touched_64MiB_pressure", &counts, N + retained);
    drop(held);
    collector.collect();
    record("cut", mode, "released_guards", &counts, N);
    drop(collector);
    drop(writer);
    drop(readers);
    drop(domain);
    record("cut", mode, "dropped_domain_pressure_live", &counts, 0);
    drop(pressure);
    record("cut", mode, "all_released", &counts, 0);
    assert_eq!(counts.dropped.load(SeqCst), (VERSIONS + 1) * N);
}

fn arc(mode: &str) {
    let counts = Arc::new(Counts::default());
    let initial: Vec<_> = (0..N).map(|_| Arc::new(Native::new(0, &counts))).collect();
    let root = ArcSwap::from_pointee(initial);
    // These controls have the same returned permission: an independently held
    // point, or a whole old snapshot allowing arbitrary subsequent selection.
    let points: Option<Vec<_>> = (mode == "point").then(|| {
        let view = root.load();
        (0..BORROWS).map(|i| Arc::clone(&view[i])).collect()
    });
    let whole = (mode == "root").then(|| root.load_full());
    let check = || {
        if let Some(points) = &points {
            points.iter().for_each(|v| v.check(0));
        }
        if let Some(whole) = &whole {
            whole.iter().for_each(|v| v.check(0));
        }
    };
    record("arc_swap", mode, "initial", &counts, N);
    for version in 1..=VERSIONS {
        root.store(Arc::new(
            (0..N)
                .map(|_| Arc::new(Native::new(version, &counts)))
                .collect(),
        ));
        check();
    }
    let retained = if mode == "point" { BORROWS } else { N };
    record(
        "arc_swap",
        mode,
        "held_after_updates",
        &counts,
        N + retained,
    );
    let pressure = pressure();
    check();
    record(
        "arc_swap",
        mode,
        "touched_64MiB_pressure",
        &counts,
        N + retained,
    );
    drop(points);
    drop(whole);
    record("arc_swap", mode, "released_guards", &counts, N);
    drop(root);
    record("arc_swap", mode, "dropped_domain_pressure_live", &counts, 0);
    drop(pressure);
    record("arc_swap", mode, "all_released", &counts, 0);
    assert_eq!(counts.dropped.load(SeqCst), (VERSIONS + 1) * N);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 3, "lifecycle cut|arc_swap point|root");
    assert!(matches!(args[2].as_str(), "point" | "root"));
    match args[1].as_str() {
        "cut" => cut(&args[2]),
        "arc_swap" => arc(&args[2]),
        _ => panic!("unknown backend"),
    }
}
