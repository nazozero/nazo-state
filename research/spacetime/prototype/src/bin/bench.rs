//! Sequential component timings. No wall-clock sampling in the store API.
#![forbid(unsafe_code)]

use spacetime_prototype::{
    FlatStore, GlobalFlatStore, HeapStore, Partition, ScanStore, StateStore, StoreConfig,
    SweepStats, TreeStore, cell_for,
};
use std::hint::black_box;
use std::time::Instant;

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

struct Args {
    engine: String,
    scenario: String,
    n: usize,
    ops: usize,
    cells: usize,
    seed: u64,
    trial: usize,
    cycles: usize,
    partition: Partition,
    partition_name: String,
}

fn arguments() -> Args {
    let mut args = Args {
        engine: "tree".into(),
        scenario: "sparse_sweep".into(),
        n: 65_536,
        ops: 1_000_000,
        cells: 256,
        seed: 0x5eed,
        trial: 0,
        cycles: 16,
        partition: Partition::Uniform,
        partition_name: "uniform".into(),
    };
    let mut input = std::env::args().skip(1);
    while let Some(name) = input.next() {
        let value = input.next().expect("each flag requires a value");
        match name.as_str() {
            "--engine" => args.engine = value,
            "--scenario" => args.scenario = value,
            "--n" => args.n = value.parse().unwrap(),
            "--ops" => args.ops = value.parse().unwrap(),
            "--cells" => args.cells = value.parse().unwrap(),
            "--seed" => args.seed = value.parse().unwrap(),
            "--trial" => args.trial = value.parse().unwrap(),
            "--cycles" => args.cycles = value.parse().unwrap(),
            "--partition" => {
                args.partition = match value.as_str() {
                    "uniform" => Partition::Uniform,
                    "concentrated" => Partition::Concentrated,
                    "colliding" => Partition::Colliding,
                    _ => panic!("unknown partition"),
                };
                args.partition_name = value;
            }
            _ => panic!("unknown flag: {name}"),
        }
    }
    assert!(args.n > 0 && args.ops > 0 && args.cycles > 0);
    args
}

fn add_stats(total: &mut SweepStats, current: SweepStats) {
    total.examined += current.examined;
    total.removed += current.removed;
    total.cells += current.cells;
    total.summary_writes += current.summary_writes;
    total.summary_reads += current.summary_reads;
}

fn resident_high_water_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmHWM:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

fn run<S: StateStore>(mut store: S, args: &Args, config: StoreConfig) {
    let keys: Vec<u64> = (0..args.n).map(|i| mix(i as u64 ^ args.seed)).collect();
    let needs_order = matches!(
        args.scenario.as_str(),
        "read_no_ttl" | "read_ttl" | "renew_extend" | "renew_shorten" | "renew_extend_lifecycle"
    );
    let order: Vec<usize> = (0..if needs_order { args.ops } else { 0 })
        .map(|i| (mix((i as u64).wrapping_add(args.seed)) % args.n as u64) as usize)
        .collect();
    let scenario = args.scenario.as_str();
    let mut markers = vec![None; config.cells];
    for (i, key) in keys.iter().copied().enumerate() {
        let deadline = match scenario {
            "read_no_ttl" | "renew_min_sweep" => None,
            "read_ttl" => Some(if i % 8 == 0 { 1 } else { 1_000_000 }),
            "renew_extend" | "renew_extend_lifecycle" | "no_due_sweep" => Some(1_000_000),
            "renew_shorten" => Some(1_000_000_000_000),
            "one_due_sweep" => (i == 0).then_some(10),
            "sparse_sweep" => (i % 1024 == 0).then_some(10),
            "dense_sweep" => Some(10),
            _ => panic!("unknown scenario"),
        };
        store.put(key, i as u64 + 1, deadline);
        markers[cell_for(key, config)].get_or_insert(key);
    }
    let markers: Vec<u64> = markers.into_iter().flatten().collect();
    if scenario == "renew_min_sweep" {
        for &key in &markers {
            assert!(store.renew(key, Some(10), 0));
        }
    }
    // Identical warm read pass; do not repair intentionally stale certificates.
    for &key in keys.iter().take(4096) {
        black_box(store.get(key, 0));
    }
    store.reset_metrics();

    let mut checksum = 0_u64;
    let mut stats = SweepStats::default();
    let mut sweep_ns = Vec::with_capacity(args.cycles);
    let start = Instant::now();
    let timed_ops = match scenario {
        "read_no_ttl" | "read_ttl" => {
            for &index in &order {
                checksum = checksum.wrapping_add(
                    black_box(store.get(black_box(keys[index]), 1))
                        .copied()
                        .unwrap_or(0),
                );
            }
            order.len()
        }
        "renew_extend" | "renew_shorten" | "renew_extend_lifecycle" => {
            for (i, &index) in order.iter().enumerate() {
                let deadline = if scenario != "renew_shorten" {
                    1_000_001 + i as u64
                } else {
                    1_000_000_000 + (order.len() - i) as u64
                };
                checksum += u64::from(black_box(store.renew(
                    black_box(keys[index]),
                    Some(deadline),
                    1,
                )));
            }
            if scenario == "renew_extend_lifecycle" {
                for now in [1_000_000, 1_000_001 + order.len() as u64] {
                    let sweep_start = Instant::now();
                    add_stats(&mut stats, black_box(store.sweep(black_box(now))));
                    sweep_ns.push(sweep_start.elapsed().as_nanos());
                }
                order.len() + 2
            } else {
                order.len()
            }
        }
        "one_due_sweep" | "sparse_sweep" | "dense_sweep" => {
            let sweep_start = Instant::now();
            add_stats(&mut stats, black_box(store.sweep(black_box(10))));
            sweep_ns.push(sweep_start.elapsed().as_nanos());
            1
        }
        "no_due_sweep" => {
            // Same number of fully defined cleanup operations for every engine.
            // Cap scan-oracle experiments in the runner, not inside an engine.
            for _ in 0..args.cycles {
                add_stats(&mut stats, black_box(store.sweep(black_box(1))));
            }
            args.cycles
        }
        "renew_min_sweep" => {
            for cycle in 0..args.cycles {
                let now = 10 + cycle as u64;
                for &key in &markers {
                    checksum += u64::from(black_box(store.renew(key, Some(now + 1), now - 1)));
                }
                let sweep_start = Instant::now();
                add_stats(&mut stats, black_box(store.sweep(black_box(now))));
                sweep_ns.push(sweep_start.elapsed().as_nanos());
            }
            (markers.len() + 1) * args.cycles
        }
        _ => unreachable!(),
    };
    let elapsed_ns = start.elapsed().as_nanos();

    // Semantic verification stays outside the timing interval.
    match scenario {
        "read_no_ttl" | "read_ttl" => {
            let expected: u64 = order
                .iter()
                .map(|&i| {
                    if scenario == "read_ttl" && i % 8 == 0 {
                        0
                    } else {
                        i as u64 + 1
                    }
                })
                .sum();
            assert_eq!(checksum, expected);
            assert_eq!(store.len(), args.n);
        }
        "renew_extend" | "renew_shorten" => {
            assert_eq!(checksum, order.len() as u64);
            assert_eq!(store.len(), args.n);
        }
        "renew_extend_lifecycle" => {
            assert_eq!(checksum, order.len() as u64);
            assert_eq!(stats.removed, args.n);
            assert_eq!(store.len(), 0);
        }
        "one_due_sweep" => {
            assert_eq!(stats.removed, 1);
            assert_eq!(store.len(), args.n - 1);
        }
        "sparse_sweep" => {
            assert_eq!(stats.removed, args.n.div_ceil(1024));
            assert_eq!(store.len(), args.n - stats.removed);
        }
        "dense_sweep" => {
            assert_eq!(stats.removed, args.n);
            assert_eq!(store.len(), 0);
        }
        "no_due_sweep" => {
            assert_eq!(stats.removed, 0);
            assert_eq!(store.len(), args.n);
        }
        "renew_min_sweep" => {
            assert_eq!(stats.removed, 0);
            assert_eq!(store.len(), args.n);
            assert_eq!(checksum, (markers.len() * args.cycles) as u64);
        }
        _ => unreachable!(),
    }
    let end_now = if scenario == "renew_min_sweep" {
        9 + args.cycles as u64
    } else {
        1
    };
    if matches!(
        scenario,
        "renew_min_sweep" | "renew_extend" | "renew_shorten"
    ) {
        for (i, &key) in keys.iter().enumerate() {
            assert_eq!(store.get(key, end_now).copied(), Some(i as u64 + 1));
        }
    }
    let metrics = store.metrics();
    let rss = resident_high_water_kib().map_or("null".to_string(), |v| v.to_string());
    // All strings are enumerated command-line names, not arbitrary user content.
    println!(
        "{{\"schema\":1,\"engine\":\"{}\",\"scenario\":\"{}\",\"partition\":\"{}\",\"n\":{},\"cells\":{},\"seed\":{},\"trial\":{},\"requested_ops\":{},\"cycles\":{},\"timed_ops\":{},\"elapsed_ns\":{},\"ns_per_op\":{:.4},\"checksum\":{},\"examined\":{},\"removed\":{},\"cell_visits\":{},\"summary_reads\":{},\"summary_writes\":{},\"summary_nodes\":{},\"table_capacity\":{},\"resident\":{},\"timer_nodes\":{},\"sweep_ns\":{:?},\"process_high_water_kib\":{}}}",
        args.engine,
        args.scenario,
        args.partition_name,
        args.n,
        args.cells,
        args.seed,
        args.trial,
        args.ops,
        args.cycles,
        timed_ops,
        elapsed_ns,
        elapsed_ns as f64 / timed_ops as f64,
        checksum,
        stats.examined,
        stats.removed,
        stats.cells,
        stats.summary_reads,
        metrics.summary_writes,
        metrics.summary_nodes,
        metrics.table_capacity,
        metrics.resident,
        metrics.timer_nodes,
        sweep_ns,
        rss,
    );
}

fn main() {
    let args = arguments();
    let config = StoreConfig {
        cells: args.cells,
        partition: args.partition,
    };
    match args.engine.as_str() {
        "scan" => run(ScanStore::new(config), &args, config),
        "flat" => run(FlatStore::new(config), &args, config),
        "global" => run(GlobalFlatStore::new(config), &args, config),
        "tree" => run(TreeStore::new(config), &args, config),
        "heap" => run(HeapStore::new(config), &args, config),
        _ => panic!("unknown engine"),
    }
}
