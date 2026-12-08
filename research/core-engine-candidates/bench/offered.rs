//! Fixed-rate embedded arrivals, four independent FIFO lanes feeding one shared key.
//! Latency distributions contain every scheduled operation, including backlog.
//! The load generator busy-waits. Its process CPU is intentionally unreported.
use super::adapter::Memory;
use std::hint::{black_box, spin_loop};
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const WORKERS: usize = 4;
const OFFER_NS: u64 = 320_000_000;
const KEY: &[u8] = b"offered-counter";

fn quantiles(values: &mut [u64]) -> (u64, u64) {
    values.sort_unstable();
    let at = |n: usize| values[(values.len() * n).div_ceil(1000) - 1];
    (at(990), at(999))
}

pub(super) fn run(rate: u64) {
    assert!(matches!(rate, 500_000 | 2_000_000));
    let interval_ns = 1_000_000_000 / rate;
    let total = (OFFER_NS / interval_ns) as usize;
    assert_eq!(total % WORKERS, 0);
    let db = Memory::new();
    let ready = Barrier::new(WORKERS + 1);
    let go = Barrier::new(WORKERS + 1);
    let clock = OnceLock::<Instant>::new();
    db.put(KEY, &0u64.to_le_bytes());

    let (origin, results) = thread::scope(|scope| {
        let mut workers = Vec::with_capacity(WORKERS);
        for lane in 0..WORKERS {
            let (db, ready, go, clock) = (&db, &ready, &go, &clock);
            workers.push(scope.spawn(move || {
                // Allocate and dirty the measurement arrays before the first arrival.
                let mut samples = vec![(u64::MAX, u64::MAX); total / WORKERS];
                black_box(&mut samples);
                for _ in 0..256 { db.increment(KEY); }
                ready.wait();
                go.wait();
                let origin = *clock.get().unwrap();
                let offered_end = origin + Duration::from_nanos(OFFER_NS);
                let mut finish = origin;
                let mut after_window = 0usize;
                for (position, sample) in samples.iter_mut().enumerate() {
                    // Derive each deadline from its global sequence irrespective
                    // of when the previous request finished. Overdue requests run.
                    let seq = position * WORKERS + lane;
                    let scheduled = origin + Duration::from_nanos(seq as u64 * interval_ns);
                    let started = loop {
                        let now = Instant::now();
                        if now >= scheduled { break now; }
                        spin_loop();
                    };
                    db.increment(KEY);
                    finish = Instant::now();
                    sample.0 = finish.duration_since(started).as_nanos() as u64;
                    sample.1 = finish.duration_since(scheduled).as_nanos() as u64;
                    after_window += usize::from(finish > offered_end);
                }
                (finish, samples, after_window)
            }));
        }
        ready.wait();
        db.put(KEY, &0u64.to_le_bytes());
        // Release the barrier before the first scheduled arrival.
        let origin = Instant::now() + Duration::from_millis(15);
        clock.set(origin).unwrap();
        go.wait();
        let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        (origin, results)
    });
    assert_eq!(db.read(KEY), total as u64);
    let mut service = Vec::with_capacity(total);
    let mut response = Vec::with_capacity(total);
    let mut late_start = Vec::with_capacity(total);
    let mut finish = origin;
    let mut after_window = 0;
    for (last, samples, after) in results {
        finish = finish.max(last);
        after_window += after;
        for (operation, end_to_end) in samples {
            service.push(operation);
            response.push(end_to_end);
            late_start.push(end_to_end - operation);
        }
    }
    assert_eq!(service.len(), total);
    let elapsed_ns = finish.duration_since(origin).as_nanos() as u64;
    let drain_ns = elapsed_ns.saturating_sub(OFFER_NS);
    let achieved = total as f64 * 1e9 / elapsed_ns as f64;
    let (s99, s999) = quantiles(&mut service);
    let (r99, r999) = quantiles(&mut response);
    let (q99, q999) = quantiles(&mut late_start);
    println!("{rate},{WORKERS},{total},{},{OFFER_NS},{elapsed_ns},{achieved:.2},{drain_ns},{after_window},{s99},{s999},{r99},{r999},{q99},{q999}", service.len());
}
