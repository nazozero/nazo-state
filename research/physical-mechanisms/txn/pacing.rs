//! Fixed-arrival embedded requests. One independent, predeclared ordered stream per worker.
use super::{Counts, MeasuredStore, Work, gen_req, initial, mix};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::{Duration, Instant};

fn percentile(sorted: &[u64], pct: usize) -> u64 {
    sorted[(sorted.len() * pct).div_ceil(100) - 1]
}

pub(super) fn run<const MODE: u8>(store: &MeasuredStore, w: Work, n: usize, seed: u64, rate: u64) {
    assert!(rate > 0);
    let ready = Barrier::new(w.workers + 1);
    let go = Barrier::new(w.workers + 1);
    let epoch = OnceLock::<Instant>::new();
    let rows: Vec<_> = std::thread::scope(|scope| {
        let mut jobs = Vec::new();
        for t in 0..w.workers {
            let (ready, go, epoch) = (&ready, &go, &epoch);
            jobs.push(scope.spawn(move || {
                let mut rng = mix(seed ^ t as u64);
                let trace: Vec<_> = (0..n)
                    .map(|i| {
                        let offset =
                            (((i * w.workers + t) as u128) * 1_000_000_000 / rate as u128) as u64;
                        (Duration::from_nanos(offset), gen_req(w, &mut rng))
                    })
                    .collect();
                let mut latencies = Vec::with_capacity(n);
                let mut counts = Counts::default();
                ready.wait();
                go.wait();
                let origin = *epoch.get().unwrap();
                for (offset, req) in &trace {
                    let due = origin + *offset;
                    // Keep the arrival schedule fixed even when a previous call ran late.
                    // Sleep only for longer waits; pacing CPU is excluded from interpretation.
                    loop {
                        let now = Instant::now();
                        if now >= due {
                            break;
                        }
                        let left = due - now;
                        if left > Duration::from_micros(100) {
                            std::thread::sleep(left - Duration::from_micros(50));
                        } else {
                            std::hint::spin_loop();
                        }
                    }
                    black_box(store.apply::<MODE>(black_box(req), &mut counts));
                    latencies.push(due.elapsed().as_nanos() as u64);
                }
                let end = origin.elapsed();
                (latencies, end)
            }));
        }
        ready.wait();
        epoch
            .set(Instant::now() + Duration::from_millis(4))
            .unwrap();
        go.wait();
        jobs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let elapsed = rows.iter().map(|(_, d)| *d).max().unwrap().as_secs_f64();
    let mut lats: Vec<_> = rows.into_iter().flat_map(|(v, _)| v).collect();
    lats.sort_unstable();
    let misses = lats.len() - lats.partition_point(|&x| x <= 1_000_000);
    let balances = store.all(w.keys);
    assert_eq!(
        balances.iter().sum::<u64>(),
        (0..w.keys).map(initial).sum::<u64>()
    );
    println!(
        "{},{},{},{},{:.3}",
        lats.len(),
        percentile(&lats, 50),
        percentile(&lats, 99),
        misses,
        lats.len() as f64 / elapsed
    );
}
