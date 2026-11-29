//! Hardware discriminators and semantic controls. None is claimed as novel.
use crate::{Config, RunResult, measure, mix64};
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

pub fn cases() -> &'static [&'static str] {
    &[
        "cal-noop",
        "cal-dependent8",
        "cal-independent8",
        "cal-key-eq",
        "cal-key-scalar",
        "cal-allocate",
        "cal-atomic-packed",
        "cal-atomic-padded",
        "native-read",
        "native-hot-read",
        "native-update",
        "native-ttl",
        "native-transaction",
    ]
}

#[repr(C, align(64))]
struct Node {
    next: usize,
    padding: [u8; 56],
}

fn memory(case: &str, cfg: &Config) -> RunResult {
    assert!(cfg.n >= 16);
    let mut permutation: Vec<usize> = (0..cfg.n).collect();
    let mut seed = cfg.seed;
    for i in (1..cfg.n).rev() {
        seed = mix64(seed);
        permutation.swap(i, seed as usize % (i + 1));
    }
    let mut nodes: Vec<Node> = (0..cfg.n)
        .map(|_| Node {
            next: 0,
            padding: [0; 56],
        })
        .collect();
    for i in 0..cfg.n {
        nodes[permutation[i]].next = permutation[(i + 1) % cfg.n];
    }
    let mut cursor = permutation[0];
    let mut cursors: [usize; 8] = std::array::from_fn(|i| permutation[i * cfg.n / 8]);
    let mut r = if case == "cal-dependent8" {
        measure(cfg, |_| {
            for _ in 0..8 {
                cursor = black_box(&nodes)[cursor].next;
            }
            cursor as u64
        })
    } else {
        measure(cfg, |_| {
            for cursor in &mut cursors {
                *cursor = black_box(&nodes)[*cursor].next;
            }
            cursors
                .iter()
                .fold(0_u64, |acc, &v| acc.wrapping_add(v as u64))
        })
    };
    r.semantics = "eight source loads per operation; one dependency chain versus eight streams; different address order";
    r.metrics.extend([
        ("source_word_loads", cfg.ops as u64 * 8),
        (
            "data_footprint_bytes",
            (cfg.n * std::mem::size_of::<Node>()) as u64,
        ),
        (
            "dependent_load_depth",
            if case == "cal-dependent8" { 8 } else { 1 },
        ),
    ]);
    r
}

fn keys(n: usize, bytes: usize) -> Vec<Vec<u8>> {
    assert!(bytes >= 8);
    (0..n)
        .map(|i| {
            let mut k = vec![0xa5; bytes];
            // Full identity intentionally resides at the end: long equal prefixes.
            k[bytes - 8..].copy_from_slice(&(i as u64).to_le_bytes());
            k
        })
        .collect()
}

fn key_eq(case: &str, cfg: &Config) -> RunResult {
    let left = keys(cfg.n, cfg.key_bytes);
    let right = keys(cfg.n, cfg.key_bytes);
    let mut r = measure(cfg, |i| {
        let j = mix64(i as u64 ^ cfg.seed) as usize % cfg.n;
        let (a, b) = (black_box(&left[j]), black_box(&right[j]));
        if case == "cal-key-eq" {
            u64::from(a == b)
        } else {
            let mut equal = true;
            for k in 0..a.len() {
                equal &= black_box(a[k]) == black_box(b[k]);
            }
            u64::from(equal)
        }
    });
    assert_eq!(r.checksum, cfg.ops as u64);
    r.semantics = "exact equal variable-length keys at prelocated slots; std equality may vectorize; scalar control inhibits vectorization";
    r.metrics
        .push(("input_key_bytes_compared", (cfg.ops * cfg.key_bytes) as u64));
    r
}

struct Native {
    payload: Box<[u8]>,
    amount: u64,
    deadline: Option<Instant>,
}
// Deliberately no Clone or Copy. The controls borrow native values.

fn native(case: &str, cfg: &Config) -> RunResult {
    assert!(cfg.n >= 2 && cfg.payload_bytes > 0);
    let queries = keys(cfg.n, cfg.key_bytes);
    let mut values = HashMap::with_capacity(cfg.n);
    for (i, key) in keys(cfg.n, cfg.key_bytes).into_iter().enumerate() {
        values.insert(
            key,
            Native {
                payload: vec![i as u8; cfg.payload_bytes].into_boxed_slice(),
                amount: 0,
                deadline: if case == "native-ttl" {
                    Some(Instant::now() + Duration::from_secs(3600))
                } else {
                    None
                },
            },
        );
    }
    let state = Mutex::new(values);
    let mut updates = 0_u64;
    let mut r = measure(cfg, |i| {
        let j = if case == "native-hot-read" {
            mix64(i as u64 ^ cfg.seed) as usize % cfg.n.min(8)
        } else {
            mix64(i as u64 ^ cfg.seed) as usize % cfg.n
        };
        let mut guard = state.lock().unwrap();
        if case == "native-transaction" {
            let other = (j + 1) % cfg.n;
            guard.get_mut(&queries[j]).unwrap().amount += 1;
            guard.get_mut(&queries[other]).unwrap().amount += 1;
            updates += 2;
            guard[&queries[j]].amount ^ guard[&queries[other]].amount
        } else if case == "native-update" && (i % 100) as u32 >= cfg.read_pct {
            let value = guard.get_mut(&queries[j]).unwrap();
            value.amount += 1;
            updates += 1;
            value.amount
        } else {
            let value = &guard[&queries[j]];
            // The observation follows acquiring protection. Nonexpiring values do not read a clock.
            if value.deadline.is_some_and(|d| Instant::now() >= d) {
                0
            } else {
                u64::from(black_box(value.payload[0])) ^ value.amount
            }
        }
    });
    assert_eq!(
        state
            .lock()
            .unwrap()
            .values()
            .map(|v| v.amount)
            .sum::<u64>(),
        updates
    );
    r.semantics = "control only: Mutex<HashMap>, exact owned variable keys, borrowed non-Clone values, clock after protection, two-key transaction under one lock; no persistence";
    r.metrics.extend([
        ("logical_updates", updates),
        ("payload_bytes_per_record", cfg.payload_bytes as u64),
        ("full_key_bytes", cfg.key_bytes as u64),
        (
            "read_clock_calls",
            if case == "native-ttl" {
                cfg.ops as u64
            } else {
                0
            },
        ),
    ]);
    r
}

#[repr(align(64))]
struct Padded(AtomicU64);

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn sched_setaffinity(pid: i32, size: usize, mask: *const std::ffi::c_void) -> i32;
    fn sched_getaffinity(pid: i32, size: usize, mask: *mut std::ffi::c_void) -> i32;
}

pub fn pin_worker(worker: usize) -> bool {
    let Some(cpus) = std::env::var("NAZO_CPUS").ok().and_then(|s| {
        s.split(',')
            .map(str::parse::<usize>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
    }) else {
        return false;
    };
    if cpus.is_empty() || worker >= cpus.len() || cpus[worker] >= 1024 {
        return false;
    }
    let mut mask = [0_u8; 128];
    mask[cpus[worker] / 8] |= 1 << (cpus[worker] % 8);
    #[cfg(target_os = "linux")]
    // SAFETY: both fixed buffers have the advertised size; pid 0 is this thread.
    unsafe {
        if sched_setaffinity(0, mask.len(), mask.as_ptr().cast()) != 0 {
            return false;
        }
        let mut observed = [0_u8; 128];
        return sched_getaffinity(0, observed.len(), observed.as_mut_ptr().cast()) == 0
            && observed == mask;
    }
    #[allow(unreachable_code)]
    false
}

fn atomic(case: &str, cfg: &Config) -> RunResult {
    let packed: Vec<AtomicU64> = (0..cfg.threads).map(|_| AtomicU64::new(0)).collect();
    let padded: Vec<Padded> = (0..cfg.threads)
        .map(|_| Padded(AtomicU64::new(0)))
        .collect();
    let barrier = Arc::new(Barrier::new(cfg.threads + 1));
    let (rows, elapsed_ns) = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..cfg.threads)
            .map(|worker| {
                let barrier = Arc::clone(&barrier);
                let packed = &packed;
                let padded = &padded;
                scope.spawn(move || {
                    let pinned = pin_worker(worker);
                    let cell = if case == "cal-atomic-packed" {
                        &packed[worker]
                    } else {
                        &padded[worker].0
                    };
                    barrier.wait();
                    let mut r = measure(cfg, |_| cell.fetch_add(1, Relaxed));
                    r.metrics
                        .push(("affinity_verified_workers", u64::from(pinned)));
                    r
                })
            })
            .collect();
        let start = Instant::now();
        barrier.wait();
        let rows: Vec<_> = jobs.into_iter().map(|job| job.join().unwrap()).collect();
        (rows, start.elapsed().as_nanos())
    });
    for worker in 0..cfg.threads {
        let value = if case == "cal-atomic-packed" {
            packed[worker].load(Relaxed)
        } else {
            padded[worker].0.load(Relaxed)
        };
        assert_eq!(value, cfg.ops as u64);
    }
    let mut result = RunResult {
        operations: (cfg.ops * cfg.threads) as u64,
        elapsed_ns,
        samples_ns: Vec::new(),
        checksum: 0,
        metrics: Vec::new(),
        semantics: "independent per-worker u64 increments, Relaxed RMW valid for this scalar-only contract; outer interval includes barrier/join; no publication protocol",
        pmu: crate::pmu::Observation::default(),
    };
    let mut merged = std::collections::BTreeMap::new();
    let mut pmus = std::collections::BTreeMap::new();
    let mut enabled = 0;
    let mut running = 0;
    let mut pmu_failed = false;
    for mut row in rows {
        result.checksum = result.checksum.wrapping_add(row.checksum);
        result.samples_ns.append(&mut row.samples_ns);
        for (name, value) in row.metrics {
            *merged.entry(name).or_insert(0_u64) += value;
        }
        if let Some(values) = row.pmu.values {
            for (name, value) in values {
                *pmus.entry(name).or_insert(0_u64) += value;
            }
        } else {
            pmu_failed = true;
            result.pmu.error = row.pmu.error;
        }
        enabled += row.pmu.enabled_ns.unwrap_or(0);
        running += row.pmu.running_ns.unwrap_or(0);
    }
    if !pmu_failed {
        result.pmu.values = Some(pmus.into_iter().collect());
        result.pmu.enabled_ns = Some(enabled);
        result.pmu.running_ns = Some(running);
    }
    result.metrics.extend(merged);
    result
        .metrics
        .push(("source_atomic_rmw", result.operations));
    result.metrics.push((
        "cell_stride_bytes",
        if case == "cal-atomic-packed" { 8 } else { 64 },
    ));
    result
}

pub fn run(case: &str, cfg: &Config) -> RunResult {
    if case.starts_with("cal-atomic-") {
        return atomic(case, cfg);
    }
    assert_eq!(
        cfg.threads, 1,
        "this kernel is sequential; use an explicit concurrency kernel"
    );
    match case {
        "cal-noop" => {
            let mut r = measure(cfg, |i| black_box(i as u64));
            r.semantics = "timer and harness control";
            r
        }
        "cal-dependent8" | "cal-independent8" => memory(case, cfg),
        "cal-key-eq" | "cal-key-scalar" => key_eq(case, cfg),
        "cal-allocate" => {
            let mut r = measure(cfg, |i| {
                let value = black_box(Native {
                    payload: vec![i as u8; cfg.payload_bytes].into_boxed_slice(),
                    amount: i as u64,
                    deadline: None,
                });
                black_box(value.payload.as_ptr());
                value.amount
            });
            r.semantics =
                "allocate, initialize and drop one native non-Clone boxed payload per operation";
            r
        }
        "native-read" | "native-hot-read" | "native-update" | "native-ttl"
        | "native-transaction" => native(case, cfg),
        _ => panic!("unknown calibration case: {case}"),
    }
}
