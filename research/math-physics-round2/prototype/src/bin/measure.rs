//! Shared-host diagnostics only. Raw samples are emitted; no dedicated-host or
//! whole-engine claim is made. All variants have the same fixed-slot contract.
use nazo_physics_lab::{SweepStats, inbox::InboxSlots, scan::ScanSlots, tree::TreeSlots};
use std::hint::black_box;
use std::sync::Barrier;
use std::time::Instant;

const FAR: u64 = 1_000_000_000_000;

trait Bench: Sync {
    fn set(&self, k: usize, d: u64);
    fn read(&self, k: usize) -> u64;
    fn present(&self, k: usize) -> bool;
    fn renew(&self, k: usize, d: u64) -> bool;
    fn sweep(&self, t: u64) -> SweepStats;
    fn layout(&self) -> usize;
    fn metadata(&self) -> usize;
}
macro_rules! bench {
    ($t:ident) => {
        impl Bench for $t<u64> {
            fn set(&self, k: usize, d: u64) {
                self.set_at(k, 0, k as u64, Some(d));
            }
            fn read(&self, k: usize) -> u64 {
                self.read_at(k, 0, |v| *v.unwrap())
            }
            fn present(&self, k: usize) -> bool {
                self.read_at(k, 0, |v| v.is_some())
            }
            fn renew(&self, k: usize, d: u64) -> bool {
                self.renew_at(k, 0, Some(d))
            }
            fn sweep(&self, t: u64) -> SweepStats {
                self.sweep_at(t)
            }
            fn layout(&self) -> usize {
                self.layout_bytes()
            }
            fn metadata(&self) -> usize {
                self.metadata_bytes()
            }
        }
    };
}
bench!(TreeSlots);
bench!(ScanSlots);
bench!(InboxSlots);

fn random(r: &mut u64) -> u64 {
    *r ^= *r << 13;
    *r ^= *r >> 7;
    *r ^= *r << 17;
    *r
}

#[derive(Default)]
struct ResultData {
    foreground_ns: u128,
    phase_ns: u128,
    excluded_reset_ns: u128,
    maintenance_ns: u128,
    notification_ns: u128,
    terminal_expiry_ns: u128,
    checksum: u64,
    successful: usize,
    removed: usize,
    examined: usize,
    probes: usize,
    notifications: usize,
    samples: Vec<u64>,
    maintenance_samples: Vec<u64>,
}

fn foreground<S: Bench>(
    s: &S,
    n: usize,
    workers: usize,
    ops: usize,
    seed: u64,
    workload: &str,
) -> ResultData {
    assert!(workers > 0 && n >= workers && ops > 0);
    let start = Barrier::new(workers + 1);
    let (duration, parts) = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for worker in 0..workers {
            let start = &start;
            threads.push(scope.spawn(move || {
                let begin = worker * n / workers;
                let end = (worker + 1) * n / workers;
                let mut r = seed.wrapping_add(worker as u64 + 1);
                let mut samples = Vec::with_capacity(ops.div_ceil(128));
                let mut checksum = 0_u64;
                let mut successful = 0;
                start.wait();
                let work_started = Instant::now();
                for i in 0..ops {
                    let r = random(&mut r);
                    let k = if workload.ends_with("hot") {
                        0
                    } else {
                        begin + r as usize % (end - begin)
                    };
                    // One in 128 operations has clock instrumentation in every
                    // comparator. The uninstrumented operations remain timed
                    // by the enclosing batch. No per-operation P99 is inferred
                    // from aggregate batch duration.
                    let before = if i % 128 == 0 {
                        Some(Instant::now())
                    } else {
                        None
                    };
                    if workload.starts_with("read") {
                        checksum = checksum.wrapping_add(black_box(s.read(k)));
                        successful += 1;
                    } else {
                        let deadline = if workload.starts_with("shorten") || workload == "reset_hot"
                        {
                            FAR - 1 - i as u64
                        } else {
                            FAR + 1 + i as u64
                        };
                        successful += usize::from(black_box(s.renew(k, deadline)));
                    }
                    if let Some(before) = before {
                        samples.push(before.elapsed().as_nanos() as u64);
                    }
                }
                let work_finished = Instant::now();
                (checksum, successful, samples, work_started, work_finished)
            }));
        }
        let before = Instant::now();
        start.wait();
        let parts: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        (before.elapsed().as_nanos(), parts)
    });
    let started = parts.iter().map(|p| p.3).min().unwrap();
    let finished = parts.iter().map(|p| p.4).max().unwrap();
    let mut result = ResultData {
        foreground_ns: finished.duration_since(started).as_nanos(),
        phase_ns: duration,
        ..ResultData::default()
    };
    for (checksum, successful, samples, _, _) in parts {
        result.checksum = result.checksum.wrapping_add(checksum);
        result.successful += successful;
        result.samples.extend(samples);
    }
    assert_eq!(result.successful, workers * ops);
    // First drain notifications. This does NOT settle extension-induced stale
    // minima, so a second common terminal expiry completes the full lifecycle.
    let before = Instant::now();
    let st = s.sweep(0);
    result.notification_ns = before.elapsed().as_nanos();
    result.removed = st.removed;
    result.examined = st.examined;
    result.probes = st.index_probes;
    result.notifications = st.notifications;
    result
        .maintenance_samples
        .push(result.notification_ns as u64);
    assert_eq!(st.removed, 0);
    // No unmeasured whole-store validation here: it would warm every leaf
    // between the foreground and terminal cleanup. Validate after both phases.
    let before = Instant::now();
    let terminal = s.sweep(FAR + ops as u64 + 1);
    result.terminal_expiry_ns = before.elapsed().as_nanos();
    result.maintenance_ns = result.notification_ns + result.terminal_expiry_ns;
    result
        .maintenance_samples
        .push(result.terminal_expiry_ns as u64);
    result.removed += terminal.removed;
    result.examined += terminal.examined;
    result.probes += terminal.index_probes;
    result.notifications += terminal.notifications;
    assert_eq!(terminal.removed, n);
    for k in 0..n {
        assert!(!s.present(k));
    }
    result
}

fn maintenance<S: Bench>(s: &S, n: usize, rounds: usize, workload: &str) -> ResultData {
    let mut r = ResultData::default();
    let phase = Instant::now();
    let expected = match workload {
        "quiet" | "stale" => 0,
        "sparse" => 1,
        "dense" => n,
        "dirty" => 0,
        _ => panic!("unknown maintenance workload"),
    };
    for round in 0..rounds {
        let before = Instant::now();
        match workload {
            "quiet" => {}
            "sparse" => {
                s.renew(round % n, 1);
            }
            "dense" | "stale" => {
                for k in 0..n {
                    s.renew(k, 1);
                }
            }
            "dirty" => {
                for k in 0..n {
                    s.renew(k, FAR - 1);
                }
            }
            _ => unreachable!(),
        }
        if workload == "stale" {
            // Install a low but still-live certificate at cutoff 0, then extend.
            let st = s.sweep(0);
            assert_eq!(st.removed, 0);
            r.examined += st.examined;
            r.probes += st.index_probes;
            r.notifications += st.notifications;
            for k in 0..n {
                s.renew(k, FAR);
            }
        }
        r.foreground_ns += before.elapsed().as_nanos();
        let before = Instant::now();
        let st = s.sweep(1);
        let ns = before.elapsed().as_nanos();
        r.maintenance_ns += ns;
        r.maintenance_samples.push(ns as u64);
        r.removed += st.removed;
        r.examined += st.examined;
        r.probes += st.index_probes;
        r.notifications += st.notifications;
        assert_eq!(st.removed, expected);
        r.successful += 1;
        // Explicitly excluded reset between rounds. The actual mutations that
        // create each measured debt are charged above, including stale setup.
        let reset = Instant::now();
        if expected > 0 {
            for k in 0..n {
                s.set(k, FAR);
            }
            assert_eq!(s.sweep(0).removed, 0);
        } else if workload == "dirty" {
            for k in 0..n {
                s.renew(k, FAR);
            }
            // Re-establish exact local lower bounds by a stale-key sweep.
            assert_eq!(s.sweep(FAR - 1).removed, 0);
        }
        r.excluded_reset_ns += reset.elapsed().as_nanos();
    }
    r.phase_ns = phase.elapsed().as_nanos();
    r
}

fn run<S: Bench>(
    s: S,
    n: usize,
    workers: usize,
    ops: usize,
    seed: u64,
    variant: &str,
    workload: &str,
) {
    let setup = Instant::now();
    for k in 0..n {
        s.set(k, FAR);
    }
    assert_eq!(s.sweep(0).removed, 0);
    let setup_ns = setup.elapsed().as_nanos();
    let r = if matches!(workload, "quiet" | "sparse" | "dense" | "stale" | "dirty") {
        maintenance(&s, n, ops, workload)
    } else {
        foreground(&s, n, workers, ops, seed, workload)
    };
    println!(
        "{{\"schema\":2,\"classification\":\"shared_host_diagnostic\",\"variant\":\"{variant}\",\"workload\":\"{workload}\",\"n\":{n},\"workers\":{workers},\"ops_per_worker_or_rounds\":{ops},\"seed\":{seed},\"population_ns\":{setup_ns},\"foreground_ns\":{},\"maintenance_ns\":{},\"phase_wall_ns\":{},\"excluded_reset_ns\":{},\"notification_maintenance_ns\":{},\"terminal_expiry_ns\":{},\"successful\":{},\"checksum\":{},\"removed\":{},\"examined\":{},\"index_probes\":{},\"notifications\":{},\"layout_bytes\":{},\"metadata_bytes\":{},\"latency_sample_stride\":128,\"latency_ns\":{:?},\"maintenance_latency_ns\":{:?}}}",
        r.foreground_ns,
        r.maintenance_ns,
        r.phase_ns,
        r.excluded_reset_ns,
        r.notification_ns,
        r.terminal_expiry_ns,
        r.successful,
        r.checksum,
        r.removed,
        r.examined,
        r.probes,
        r.notifications,
        s.layout(),
        s.metadata(),
        r.samples,
        r.maintenance_samples
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        7,
        "measure VARIANT WORKLOAD N WORKERS OPS_PER_WORKER_OR_ROUNDS SEED"
    );
    let (variant, workload) = (&args[1], &args[2]);
    let n = args[3].parse().unwrap();
    let workers = args[4].parse().unwrap();
    let ops = args[5].parse().unwrap();
    let seed = args[6].parse().unwrap();
    match variant.as_str() {
        "scan" => run(
            ScanSlots::<u64>::new(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "flat" => run(
            TreeSlots::<u64>::new_flat(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "tree" => run(
            TreeSlots::<u64>::new(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "inbox" => run(
            InboxSlots::<u64>::new(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "heap" => run(
            InboxSlots::<u64>::new_eager(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "inbox_bulk" => run(
            InboxSlots::<u64>::new_adaptive(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        "heap_bulk" => run(
            InboxSlots::<u64>::new_eager_adaptive(n),
            n,
            workers,
            ops,
            seed,
            variant,
            workload,
        ),
        _ => panic!("unknown variant"),
    }
}
