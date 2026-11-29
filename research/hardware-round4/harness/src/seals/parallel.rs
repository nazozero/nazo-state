//! Fixed-budget workers, one common start, private counters and role-separated
//! samples. Thread setup and requested/verified affinity are outside timing.
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::Instant;

fn worker(
    cfg: &crate::Config,
    worker_id: usize,
    ready: &Barrier,
    go: &Barrier,
    origin: &OnceLock<Instant>,
    mut operation: impl FnMut(usize) -> u64,
) -> crate::RunResult {
    let expected = cfg.ops.checked_div(cfg.sample_every).unwrap_or(0);
    let mut samples = Vec::with_capacity(expected.saturating_add(expected / 2 + 128));
    let mut counters = crate::pmu::Group::open();
    let pinned = crate::calibration::pin_worker(worker_id);
    let mut checksum = 0_u64;
    ready.wait();
    go.wait();
    let resources_before = crate::resources::Usage::current();
    counters.start();
    if cfg.census {
        crate::allocations::start();
    }
    for i in 0..cfg.ops {
        let sampled = crate::sample_decision(i, cfg.seed, cfg.sample_every);
        if sampled {
            let start = Instant::now();
            let value = black_box(operation(black_box(i)));
            let ns = start.elapsed().as_nanos() as u64;
            checksum = checksum.wrapping_add(value);
            samples.push(ns);
        } else {
            checksum = checksum.wrapping_add(black_box(operation(black_box(i))));
        }
    }
    let elapsed_ns = origin.get().unwrap().elapsed().as_nanos();
    let mut metrics = if cfg.census {
        crate::allocations::stop()
    } else {
        Vec::new()
    };
    let pmu = counters.stop();
    metrics.push(("affinity_verified_workers", u64::from(pinned)));
    metrics.extend(crate::resources::Usage::delta(
        resources_before,
        crate::resources::Usage::current(),
    ));
    crate::RunResult {
        operations: cfg.ops as u64,
        elapsed_ns,
        samples_ns: samples,
        checksum,
        metrics,
        semantics: "fixed-budget worker",
        pmu,
    }
}

fn combine(mut workers: Vec<crate::RunResult>, has_writer: bool) -> crate::RunResult {
    let elapsed_ns = workers.iter().map(|w| w.elapsed_ns).max().unwrap();
    let first_completion = workers.iter().map(|w| w.elapsed_ns).min().unwrap();
    let operations = workers.iter().map(|w| w.operations).sum();
    let checksum = workers
        .iter()
        .fold(0_u64, |sum, w| sum.wrapping_add(w.checksum));
    let mut values = std::collections::BTreeMap::new();
    let mut metrics = std::collections::BTreeMap::new();
    let mut pmu_error = None;
    let mut enabled = 0_u64;
    let mut running = 0_u64;
    for w in &workers {
        for &(name, value) in &w.metrics {
            *metrics.entry(name).or_insert(0_u64) += value;
        }
        if let Some(observed) = &w.pmu.values {
            for &(name, value) in observed {
                *values.entry(name).or_insert(0_u64) += value;
            }
            enabled += w.pmu.enabled_ns.unwrap();
            running += w.pmu.running_ns.unwrap();
        } else if pmu_error.is_none() {
            pmu_error = Some(format!(
                "at least one worker PMU unavailable: {}",
                w.pmu.error.as_deref().unwrap_or("no values")
            ));
        }
    }
    let pmu = if let Some(error) = pmu_error {
        crate::pmu::Observation {
            error: Some(error),
            ..Default::default()
        }
    } else {
        crate::pmu::Observation {
            values: Some(values.into_iter().collect()),
            enabled_ns: Some(enabled),
            running_ns: Some(running),
            error: None,
        }
    };
    let mut samples = Vec::new();
    let mut writer_operations = 0;
    let mut reader_operations = 0;
    for (index, w) in workers.iter_mut().enumerate() {
        if has_writer && index == 0 {
            writer_operations = w.operations;
            w.samples_ns.sort_unstable();
            metrics.insert("writer_sample_count", w.samples_ns.len() as u64);
            metrics.insert("writer_completion_ns", w.elapsed_ns as u64);
            for (name, num, den) in [
                ("writer_sample_p50_ns", 50, 100),
                ("writer_sample_p95_ns", 95, 100),
                ("writer_sample_p99_ns", 99, 100),
                ("writer_sample_p999_ns", 999, 1000),
            ] {
                if let Some(value) = crate::nearest_rank(&w.samples_ns, num, den) {
                    metrics.insert(name, value);
                }
            }
        } else {
            reader_operations += w.operations;
            samples.append(&mut w.samples_ns);
        }
    }
    metrics.insert("writer_operations", writer_operations);
    metrics.insert("reader_operations", reader_operations);
    metrics.insert("first_worker_completion_ns", first_completion as u64);
    metrics.insert("worker_count", workers.len() as u64);
    crate::RunResult {
        operations,
        elapsed_ns,
        samples_ns: samples,
        checksum,
        metrics: metrics.into_iter().collect(),
        semantics: "fixed-budget parallel workers; common-origin last-completion throughput; samples_ns are readers only; writer samples have separate metrics; logical affinity requested and reported, physical exclusivity unverified; concurrency decreases after first completion",
        pmu,
    }
}

pub fn readers(cfg: &crate::Config, read: impl Fn(usize) -> (u64, u64) + Sync) -> crate::RunResult {
    assert!(cfg.threads > 0 && cfg.ops > 0);
    assert!(cfg.sample_every == 0 || cfg.sample_every.is_power_of_two());
    let ready = Barrier::new(cfg.threads + 1);
    let go = Barrier::new(cfg.threads + 1);
    let origin = OnceLock::new();
    let workers = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for id in 0..cfg.threads {
            let mut local = cfg.clone();
            local.seed ^= crate::mix64(id as u64 + 1);
            let read = &read;
            let (ready, go, origin) = (&ready, &go, &origin);
            handles.push(scope.spawn(move || {
                let mut loads = 0_u64;
                let mut result = worker(&local, id, ready, go, origin, |i| {
                    let index = crate::mix64(i as u64 ^ local.seed) as usize % local.n;
                    let (value, count) = read(index);
                    loads += count;
                    value
                });
                result.metrics.push(("source_atomic_loads", loads));
                result
            }));
        }
        ready.wait();
        origin.set(Instant::now()).unwrap();
        go.wait();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    combine(workers, false)
}

pub fn writer_readers(
    cfg: &crate::Config,
    mut write: impl FnMut(usize) -> (u64, u64, u64) + Send,
    read: impl Fn() -> (u64, u64) + Sync,
) -> crate::RunResult {
    assert!(cfg.threads >= 2 && cfg.ops > 0);
    assert!(cfg.sample_every == 0 || cfg.sample_every.is_power_of_two());
    let ready = Barrier::new(cfg.threads + 1);
    let go = Barrier::new(cfg.threads + 1);
    let origin = OnceLock::new();
    let workers = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        let (r, g, o) = (&ready, &go, &origin);
        handles.push(scope.spawn(move || {
            let mut loads = 0_u64;
            let mut stores = 0_u64;
            let mut result = worker(cfg, 0, r, g, o, |i| {
                let (value, l, s) = write(i);
                loads += l;
                stores += s;
                value
            });
            result.metrics.extend([
                ("source_atomic_loads", loads),
                ("source_seqcst_stores", stores),
                ("source_atomic_store_bytes", stores * 8),
            ]);
            result
        }));
        for id in 1..cfg.threads {
            let mut local = cfg.clone();
            local.seed ^= crate::mix64(id as u64 + 1);
            let read = &read;
            let (ready, go, origin) = (&ready, &go, &origin);
            handles.push(scope.spawn(move || {
                let mut loads = 0_u64;
                let mut result = worker(&local, id, ready, go, origin, |_| {
                    let (value, count) = read();
                    loads += count;
                    value
                });
                result.metrics.push(("source_atomic_loads", loads));
                result
            }));
        }
        ready.wait();
        origin.set(Instant::now()).unwrap();
        go.wait();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    combine(workers, true)
}
