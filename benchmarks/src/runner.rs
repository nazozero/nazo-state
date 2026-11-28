use crate::backend::{Backend, BenchResult, Job, Key, Worker};
use crate::config::{Config, Mode, Rng, Workload};
use crate::resources::{self, Peaks, ProcessMetrics};
use hdrhistogram::Histogram;
use serde::Serialize;
use std::hint::black_box;
use std::sync::{Barrier, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

struct Counts {
    attempted: u64,
    successful: u64,
    errors: u64,
    claimed: u64,
    rejected: u64,
    checksum: u64,
    hist: Histogram<u64>,
    scheduled: Option<Histogram<u64>>,
    lateness: Option<Histogram<u64>>,
    first_error: Option<String>,
    finish: Instant,
}

impl Counts {
    fn new(fixed: bool) -> Self {
        Self {
            attempted: 0,
            successful: 0,
            errors: 0,
            claimed: 0,
            rejected: 0,
            checksum: 0,
            hist: Histogram::new(3).unwrap(),
            scheduled: fixed.then(|| Histogram::new(3).unwrap()),
            lateness: fixed.then(|| Histogram::new(3).unwrap()),
            first_error: None,
            finish: Instant::now(),
        }
    }
    fn merge(&mut self, other: Self) {
        self.attempted += other.attempted;
        self.successful += other.successful;
        self.errors += other.errors;
        self.claimed += other.claimed;
        self.rejected += other.rejected;
        self.checksum = self.checksum.wrapping_add(other.checksum);
        self.hist.add(other.hist).unwrap();
        if let (Some(a), Some(b)) = (&mut self.scheduled, other.scheduled) {
            a.add(b).unwrap();
        }
        if let (Some(a), Some(b)) = (&mut self.lateness, other.lateness) {
            a.add(b).unwrap();
        }
        if self.first_error.is_none() {
            self.first_error = other.first_error;
        }
        self.finish = self.finish.max(other.finish);
    }
}

#[derive(Serialize)]
pub struct Quantiles {
    pub samples: u64,
    pub p50_ns: u64,
    pub p95_ns: u64,
    pub p99_ns: u64,
    pub p999_ns: u64,
    pub max_sampled_ns: u64,
}
impl Quantiles {
    fn from(h: &Histogram<u64>) -> Self {
        Self {
            samples: h.len(),
            p50_ns: h.value_at_quantile(0.5),
            p95_ns: h.value_at_quantile(0.95),
            p99_ns: h.value_at_quantile(0.99),
            p999_ns: h.value_at_quantile(0.999),
            max_sampled_ns: h.max(),
        }
    }
}

#[derive(Serialize)]
pub struct Measurement {
    pub elapsed_seconds: f64,
    pub attempted_operations: u64,
    pub successful_operations: u64,
    pub errors: u64,
    pub first_error: Option<String>,
    pub successful_operations_per_second: f64,
    pub claimed: u64,
    pub rejected: u64,
    pub claimed_per_second: f64,
    pub rejected_per_second: f64,
    pub checksum: u64,
    pub latency_kind: &'static str,
    pub latency: Quantiles,
    pub scheduled_arrival_latency: Option<Quantiles>,
    pub scheduling_lateness: Option<Quantiles>,
    pub scheduled_arrivals: Option<u64>,
    pub unissued_arrivals: Option<u64>,
    pub client: ProcessMetrics,
    pub server: Option<ProcessMetrics>,
    pub total_mean_cpu_cores: Option<f64>,
    pub sampled_total_peak_rss_kib: Option<u64>,
    pub sampled_total_peak_pss_kib: Option<u64>,
    pub integer_sum_before: Option<i128>,
    pub integer_sum_after: Option<i128>,
    pub invariant_ok: bool,
}

struct StopOnDrop(Option<mpsc::Sender<()>>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

pub fn run<B: Backend>(
    backend: &B,
    c: &Config,
    keys: &[Key],
    payload: &[u8],
    repetition: usize,
    ticks: f64,
) -> BenchResult<Measurement> {
    thread::scope(|scope| {
        let (stop, receive) = mpsc::channel();
        let upkeep = StopOnDrop(Some(stop));
        let maintenance = if c.maintenance_ms > 0 && c.workload.ttl() {
            Some(scope.spawn(move || {
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    receive.recv_timeout(Duration::from_millis(c.maintenance_ms))
                {
                    backend.maintain()?;
                }
                Ok::<(), String>(())
            }))
        } else {
            None
        };

        if c.warmup > 0.0 {
            let warm = phase(
                backend, c, keys, payload, repetition, c.warmup, false, ticks,
            )?;
            if warm.errors > 0 {
                return Err(format!("warm-up failed: {:?}", warm.first_error));
            }
        }
        let initial = if c.workload.integers() {
            Some(backend.integer_sum(keys)?)
        } else {
            None
        };
        let mut measured = phase(
            backend, c, keys, payload, repetition, c.seconds, true, ticks,
        )?;
        drop(upkeep);
        if let Some(t) = maintenance {
            t.join().map_err(|_| "maintenance thread panicked")??;
        }
        let after = if c.workload.integers() {
            Some(backend.integer_sum(keys)?)
        } else {
            None
        };
        measured.integer_sum_before = initial;
        measured.integer_sum_after = after;
        measured.invariant_ok = match (c.workload, initial, after) {
            (Workload::Incr, Some(a), Some(b)) => {
                b - a == i128::from(measured.successful_operations)
            }
            (Workload::Txn, Some(a), Some(b)) => b == a,
            _ => measured.errors == 0,
        };
        Ok(measured)
    })
}

#[allow(clippy::too_many_arguments)]
fn phase<B: Backend>(
    backend: &B,
    c: &Config,
    keys: &[Key],
    payload: &[u8],
    repetition: usize,
    seconds: f64,
    measure: bool,
    ticks: f64,
) -> BenchResult<Measurement> {
    let mut workers = Vec::with_capacity(c.threads);
    for _ in 0..c.threads {
        workers.push(backend.worker()?);
    }
    let ready = Barrier::new(c.threads + 1);
    let go = Barrier::new(c.threads + 1);
    let begin = OnceLock::new();
    let (tx, rx) = mpsc::channel();
    let this_pid = std::process::id();
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(c.threads);
        for (index, mut worker) in workers.into_iter().enumerate() {
            let ready = &ready;
            let go = &go;
            let begin = &begin;
            let tx = tx.clone();
            handles.push(scope.spawn(move || {
                let seed = c
                    .seed
                    .wrapping_add((index as u64).wrapping_mul(0x9e3779b97f4a7c15))
                    .wrapping_add((repetition as u64) << 32);
                let mut key_rng = Rng::new(seed);
                let mut choice_rng = Rng::new(seed ^ 0x7265616477726974);
                let mut sample_rng = Rng::new(seed ^ 0x73616d706c657200);
                let mut result = Counts::new(c.target_rate.is_some());
                let mut batch = Vec::with_capacity(c.pipeline);
                let ttl = c.live_ttl();
                ready.wait();
                go.wait();
                let start: Instant = *begin.get().unwrap();
                let end = start + Duration::from_secs_f64(seconds);
                let mut iterations = 0u64;
                loop {
                    let scheduled = c.target_rate.map(|rate| {
                        let position = u128::from(iterations) * c.threads as u128 + index as u128;
                        let nanos = position * 1_000_000_000 / u128::from(rate);
                        start + Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
                    });
                    if let Some(at) = scheduled {
                        if at >= end {
                            break;
                        }
                        wait_until(at);
                        if Instant::now() >= end {
                            break;
                        }
                    } else if (c.mode == Mode::Durable
                        || c.engine == crate::config::Engine::Valkey
                        || iterations.is_multiple_of(64))
                        && Instant::now() >= end
                    {
                        break;
                    }
                    let i = key_rng.index(c);
                    let key = &keys[i];
                    let next = &keys[(i + 1) % keys.len()];
                    let write = choice_rng.next() & 1 != 0;
                    let sample = measure && sample_rng.next().is_multiple_of(c.sample_every);
                    if c.pipeline > 1 {
                        batch.clear();
                        batch.push(*key);
                        for _ in 1..c.pipeline {
                            batch.push(keys[key_rng.index(c)]);
                        }
                    }
                    let entered = (sample || scheduled.is_some()).then(Instant::now);
                    let outcome = if c.pipeline > 1 {
                        worker.batch(&batch, payload, c.workload == Workload::Write)
                    } else {
                        worker.apply(Job {
                            key,
                            next,
                            payload,
                            write,
                            workload: c.workload,
                            ttl,
                        })
                    };
                    if sample {
                        let finished = Instant::now();
                        let entered = entered.unwrap();
                        result
                            .hist
                            .record(nanos(finished.duration_since(entered)))
                            .unwrap();
                        if let Some(at) = scheduled {
                            result
                                .scheduled
                                .as_mut()
                                .unwrap()
                                .record(nanos(finished.duration_since(at)))
                                .unwrap();
                            result
                                .lateness
                                .as_mut()
                                .unwrap()
                                .record(nanos(entered.duration_since(at)))
                                .unwrap();
                        }
                    }
                    result.attempted += c.pipeline as u64;
                    match outcome {
                        Ok(out) => {
                            result.successful += c.pipeline as u64;
                            result.claimed += u64::from(out.claimed);
                            result.rejected += u64::from(out.rejected);
                            result.checksum = result.checksum.wrapping_add(black_box(out.checksum));
                        }
                        Err(error) => {
                            result.errors += c.pipeline as u64;
                            if result.first_error.is_none() {
                                result.first_error = Some(error);
                            }
                        }
                    }
                    iterations += 1;
                }
                result.finish = Instant::now();
                let _ = tx.send(result);
            }));
        }
        drop(tx);
        ready.wait();
        let before = resources::usage(this_pid, ticks);
        let server_before = backend.server_pid().map(|pid| resources::usage(pid, ticks));
        let mut client_peak = Peaks::default();
        let mut server_peak = Peaks::default();
        let mut total_peak = Peaks::default();
        client_peak.observe(before);
        if let Some(s) = server_before {
            server_peak.observe(s);
        }
        let start = Instant::now();
        begin.set(start).unwrap();
        go.wait();
        let mut combined = Counts::new(c.target_rate.is_some());
        combined.finish = start;
        let mut received = 0;
        while received < c.threads {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(counts) => {
                    combined.merge(counts);
                    received += 1;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let a = resources::usage(this_pid, ticks);
                    let b = backend.server_pid().map(|pid| resources::usage(pid, ticks));
                    client_peak.observe(a);
                    if let Some(b) = b {
                        server_peak.observe(b);
                    }
                    let mut total = a;
                    if let Some(b) = b {
                        total.rss_kib = a.rss_kib.zip(b.rss_kib).map(|(x, y)| x + y);
                        total.pss_kib = a.pss_kib.zip(b.pss_kib).map(|(x, y)| x + y);
                    }
                    total_peak.observe(total);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        for handle in handles {
            handle.join().map_err(|_| "load worker panicked")?;
        }
        if received != c.threads {
            return Err("worker exited without reporting counts".into());
        }
        // A sparse fixed-arrival schedule can finish its last request before
        // the observation window ends. Keep resource accounting alive for the
        // full requested window rather than dividing only the active prefix.
        if c.target_rate.is_some() {
            let nominal_end = start + Duration::from_secs_f64(seconds);
            while let Some(remaining) = nominal_end.checked_duration_since(Instant::now()) {
                thread::sleep(remaining.min(Duration::from_millis(100)));
                let a = resources::usage(this_pid, ticks);
                let b = backend.server_pid().map(|pid| resources::usage(pid, ticks));
                client_peak.observe(a);
                if let Some(b) = b {
                    server_peak.observe(b);
                }
                let mut total = a;
                if let Some(b) = b {
                    total.rss_kib = a.rss_kib.zip(b.rss_kib).map(|(x, y)| x + y);
                    total.pss_kib = a.pss_kib.zip(b.pss_kib).map(|(x, y)| x + y);
                }
                total_peak.observe(total);
            }
        }
        let elapsed = combined
            .finish
            .duration_since(start)
            .as_secs_f64()
            .max(seconds);
        let after = resources::usage(this_pid, ticks);
        let server_after = backend.server_pid().map(|pid| resources::usage(pid, ticks));
        let client = ProcessMetrics::new(before, after, client_peak, elapsed);
        let server = server_before
            .zip(server_after)
            .map(|(a, b)| ProcessMetrics::new(a, b, server_peak, elapsed));
        let total_cpu = match &server {
            Some(s) => client
                .mean_cpu_cores
                .zip(s.mean_cpu_cores)
                .map(|(a, b)| a + b),
            None => client.mean_cpu_cores,
        };
        for (a, b) in [(before, server_before), (after, server_after)] {
            let mut total = a;
            if let Some(b) = b {
                total.rss_kib = a.rss_kib.zip(b.rss_kib).map(|(x, y)| x + y);
                total.pss_kib = a.pss_kib.zip(b.pss_kib).map(|(x, y)| x + y);
            }
            total_peak.observe(total);
        }
        let offered = c
            .target_rate
            .map(|rate| (rate as f64 * seconds).ceil() as u64);
        Ok(Measurement {
            elapsed_seconds: elapsed,
            attempted_operations: combined.attempted,
            successful_operations: combined.successful,
            errors: combined.errors,
            first_error: combined.first_error,
            successful_operations_per_second: combined.successful as f64 / elapsed,
            claimed: combined.claimed,
            rejected: combined.rejected,
            claimed_per_second: combined.claimed as f64 / elapsed,
            rejected_per_second: combined.rejected as f64 / elapsed,
            checksum: combined.checksum,
            latency_kind: if c.pipeline > 1 {
                "closed_loop_batch_completion"
            } else if c.target_rate.is_some() {
                "paced_service_time_with_bounded_workers"
            } else {
                "closed_loop_service_time"
            },
            latency: Quantiles::from(&combined.hist),
            scheduled_arrival_latency: combined.scheduled.as_ref().map(Quantiles::from),
            scheduling_lateness: combined.lateness.as_ref().map(Quantiles::from),
            scheduled_arrivals: offered,
            unissued_arrivals: offered.map(|n| n.saturating_sub(combined.attempted)),
            client,
            server,
            total_mean_cpu_cores: total_cpu,
            sampled_total_peak_rss_kib: total_peak.rss_kib,
            sampled_total_peak_pss_kib: total_peak.pss_kib,
            integer_sum_before: None,
            integer_sum_after: None,
            invariant_ok: false,
        })
    })
}

fn nanos(d: Duration) -> u64 {
    d.as_nanos().min(u128::from(u64::MAX)) as u64
}

fn wait_until(at: Instant) {
    loop {
        let now = Instant::now();
        if now >= at {
            return;
        }
        let remaining = at - now;
        if remaining > Duration::from_micros(100) {
            thread::sleep(remaining - Duration::from_micros(50));
        } else {
            std::hint::spin_loop();
        }
    }
}
