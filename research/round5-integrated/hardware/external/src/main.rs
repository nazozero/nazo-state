//! Equal byte-operation screen using the baseline's existing reference adapters.
//! Finite operation counts and separate throughput/latency passes are explicit.
mod arena_candidate;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/backend.rs"]
mod backend;
mod baseline;
mod candidate;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/kevy_reference.rs"]
mod kevy_reference;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/resources.rs"]
mod resources;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/resp.rs"]
mod resp;

use backend::{Backend, BenchResult, Generator, Job, KevyBackend, Key, Valkey, Worker};
use config::{Config, Engine, Mode, Rng, Workload};
use serde_json::{Value, json};
use std::hint::black_box;
use std::path::PathBuf;
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn quantiles(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return json!(null);
    }
    values.sort_unstable();
    let n = values.len();
    let rank = |num: usize, den: usize| values[(n * num).div_ceil(den).saturating_sub(1)];
    json!({"samples": n, "p50_ns": rank(1, 2), "p95_ns": rank(95, 100),
           "p99_ns": rank(99, 100),
           "p999_ns": (n >= 100_000).then(|| rank(999, 1000)),
           "max_ns": values[n - 1], "method": "nearest rank, no timer subtraction"})
}

fn phase<B: Backend>(
    backend: &B,
    c: &Config,
    keys: &[Key],
    payload: &[u8],
    ops: usize,
    latency: bool,
    seed_offset: u64,
) -> BenchResult<Value> {
    let ready = Barrier::new(c.threads + 1);
    let go = Barrier::new(c.threads + 1);
    let done = Barrier::new(c.threads + 1);
    let origin = OnceLock::<Instant>::new();
    let ticks = resources::ticks_per_second()?;
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..c.threads {
            let mut worker = backend.worker()?;
            let ready = &ready;
            let go = &go;
            let done = &done;
            let origin = &origin;
            handles.push(scope.spawn(move || {
                let seed = c
                    .seed
                    .wrapping_add(seed_offset)
                    .wrapping_add((index as u64).wrapping_mul(0x9e3779b97f4a7c15));
                let mut key_rng = Rng::new(seed);
                let mut choice_rng = Rng::new(seed ^ 0x7265616477726974);
                let mut samples = Vec::with_capacity(if latency { ops } else { 0 });
                let mut checksum = 0_u64;
                let mut errors = 0_u64;
                let mut first_error = None;
                let ttl = c.live_ttl();
                ready.wait();
                go.wait();
                for _ in 0..ops {
                    let i = key_rng.index(c);
                    let write = choice_rng.next() & 1 != 0;
                    let start = latency.then(Instant::now);
                    let outcome = worker.apply(Job {
                        key: &keys[i],
                        next: &keys[(i + 1) % keys.len()],
                        payload,
                        write,
                        workload: c.workload,
                        ttl,
                    });
                    if let Some(start) = start {
                        samples.push(start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64);
                    }
                    match outcome {
                        Ok(outcome) => {
                            checksum = checksum.wrapping_add(black_box(outcome.checksum))
                        }
                        Err(error) => {
                            errors += 1;
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                }
                let finish_ns = origin.get().unwrap().elapsed().as_nanos() as u64;
                // Keep latency sorting and serialization outside the timed phase.
                done.wait();
                (index, checksum, errors, first_error, finish_ns, samples)
            }));
        }
        ready.wait();
        let before = resources::usage(std::process::id(), ticks);
        let server_before = backend.server_pid().map(|pid| resources::usage(pid, ticks));
        let start = Instant::now();
        origin.set(start).unwrap();
        go.wait();
        done.wait();
        let elapsed = start.elapsed().as_secs_f64();
        let after = resources::usage(std::process::id(), ticks);
        let server_after = backend.server_pid().map(|pid| resources::usage(pid, ticks));
        let mut worker_rows = Vec::new();
        let mut error_count = 0;
        let mut checksum = 0_u64;
        let mut all_samples = Vec::new();
        for handle in handles {
            let (index, sum, errors, first_error, finish, samples) =
                handle.join().map_err(|_| "worker panicked")?;
            error_count += errors;
            checksum = checksum.wrapping_add(sum);
            all_samples.extend_from_slice(&samples);
            worker_rows.push(json!({"worker": index, "attempted": ops, "errors": errors,
                "first_error": first_error, "checksum": sum, "finish_ns": finish,
                "latency": quantiles(samples)}));
        }
        let cpu = before
            .cpu_seconds
            .zip(after.cpu_seconds)
            .map(|(a, b)| b - a);
        let server_cpu = server_before
            .zip(server_after)
            .and_then(|(a, b)| a.cpu_seconds.zip(b.cpu_seconds).map(|(a, b)| b - a));
        let total_cpu = if backend.server_pid().is_some() {
            cpu.zip(server_cpu).map(|(a, b)| a + b)
        } else {
            cpu
        };
        let total_rss = |client: resources::Usage, server: Option<resources::Usage>| match server {
            Some(server) => client.rss_kib.zip(server.rss_kib).map(|(a, b)| a + b),
            None => client.rss_kib,
        };
        let total_pss = |client: resources::Usage, server: Option<resources::Usage>| match server {
            Some(server) => client.pss_kib.zip(server.pss_kib).map(|(a, b)| a + b),
            None => client.pss_kib,
        };
        let attempted = (c.threads * ops) as u64;
        Ok(
            json!({"elapsed_seconds": elapsed, "attempted_operations": attempted,
            "successful_operations": attempted - error_count,
            "errors": error_count, "checksum": checksum,
            "operations_per_second": (attempted - error_count) as f64 / elapsed,
            "latency": quantiles(all_samples), "workers": worker_rows,
            "client_cpu_seconds": cpu, "server_cpu_seconds": server_cpu,
            "total_cpu_seconds": total_cpu, "total_mean_cpu_cores": total_cpu.map(|x|x/elapsed),
            "resource_cpu_resolution_seconds": 1.0 / ticks,
            "client_before": before, "client_after": after,
            "server_before": server_before, "server_after": server_after,
            "server_pid": backend.server_pid(),
            "resource_scope": "explicit client and server endpoint observations; not peak memory; CPU tick resolution below",
            "total_endpoint_rss_kib": [total_rss(before,server_before),total_rss(after,server_after)],
            "total_endpoint_pss_kib": [total_pss(before,server_before),total_pss(after,server_after)],
            "throughput_includes_start_finish_barriers": true}),
        )
    })
}

fn run<B: Backend>(
    backend: &B,
    c: &Config,
    keys: &[Key],
    payload: &[u8],
    ops: usize,
    warmup: usize,
    latency: bool,
) -> BenchResult<Value> {
    if warmup > 0 {
        let warm = phase(backend, c, keys, payload, warmup, false, 0xabcdef)?;
        if warm["errors"].as_u64() != Some(0) {
            return Err("warmup failed".into());
        }
    }
    phase(backend, c, keys, payload, ops, latency, 0)
}

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn number(name: &str, default: usize) -> BenchResult<usize> {
    std::env::var(name).map_or(Ok(default), |v| {
        v.parse().map_err(|_| format!("invalid {name}"))
    })
}

fn execute() -> BenchResult<()> {
    let c = Config::parse()?;
    let variant = std::env::var("ROUND5_VARIANT").unwrap_or_else(|_| "baseline".into());
    if !matches!(
        variant.as_str(),
        "baseline"
            | "joint"
            | "joint-cached"
            | "route-cached"
            | "single"
            | "packed"
            | "inline-eager"
            | "inline-lazy"
            | "side-eager"
            | "side-lazy"
            | "arena-inline"
            | "arena-side"
    ) || (variant != "baseline" && c.engine != Engine::Nazo)
    {
        return Err(
            "unknown ROUND5_VARIANT or candidate variant used without --engine nazo".into(),
        );
    }
    if c.mode != Mode::Memory
        || c.pipeline != 1
        || c.target_rate.is_some()
        || !matches!(
            c.workload,
            Workload::Read | Workload::Mixed50 | Workload::Write | Workload::TtlRead
        )
    {
        return Err("external screen supports memory read/mixed50/write/live-ttl only, pipeline=1, no arrival pacing".into());
    }
    let ops = number("ROUND5_OPS", 100_000)?;
    let warmup = number("ROUND5_WARMUP_OPS", 10_000)?;
    let latency = number("ROUND5_LATENCY", 0)? == 1;
    if ops == 0 {
        return Err("operation count must be positive".into());
    }
    let keys = config::keys(c.keys);
    let payload = vec![b'x'; c.payload];
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let path = c
        .directory
        .join(format!("round5-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&c.directory).map_err(|e| e.to_string())?;
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    let dir = Directory(path);
    let measurement = match c.engine {
        Engine::Nazo => match variant.as_str() {
            "arena-inline" => run(
                &arena_candidate::Candidate::<2>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "arena-side" => run(
                &arena_candidate::Candidate::<4>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "inline-eager" => run(
                &candidate::Candidate::<false, false, false, false, 1>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "inline-lazy" => run(
                &candidate::Candidate::<false, false, false, false, 2>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "side-eager" => run(
                &candidate::Candidate::<false, false, false, false, 3>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "side-lazy" => run(
                &candidate::Candidate::<false, false, false, false, 4>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "single" => run(
                &candidate::Candidate::<true, false, true, false>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "packed" => run(
                &candidate::Candidate::<false, false, false, true>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "joint" => run(
                &candidate::Candidate::<true, false>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "joint-cached" => run(
                &candidate::Candidate::<true, true>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            "route-cached" => run(
                &candidate::Candidate::<false, true>::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
            _ => run(
                &baseline::Baseline::new(&c, &keys, &payload),
                &c,
                &keys,
                &payload,
                ops,
                warmup,
                latency,
            )?,
        },
        Engine::Kevy => run(
            &KevyBackend::new(&c, &dir.0, &keys, &payload)?,
            &c,
            &keys,
            &payload,
            ops,
            warmup,
            latency,
        )?,
        Engine::Valkey => run(
            &Valkey::new(&c, &dir.0, &keys, &payload)?,
            &c,
            &keys,
            &payload,
            ops,
            warmup,
            latency,
        )?,
        Engine::Generator => run(&Generator, &c, &keys, &payload, ops, warmup, latency)?,
        Engine::NazoInline => {
            return Err("native inline belongs to the integrated semantic stratum".into());
        }
    };
    let success = measurement["errors"].as_u64() == Some(0);
    println!(
        "{}",
        json!({"schema": 1, "config": c, "candidate_variant": variant, "measurement": measurement,
        "measurement_mode": if latency { "every-operation closed-loop service latency" } else { "throughput without operation timers" },
        "ops_per_worker": ops, "warmup_ops_per_worker": warmup,
        "contract": "read borrowed bytes or overwrite existing key with owned byte copy; read consumes length/first/last byte",
        "scope": "exploratory; live TTL only, no expiry/recovery/native-ownership equivalence claim",
        "valkey_note": "TCP depth one; deployment cost includes server; not isolated data-structure cost",
        "timer_overhead_subtracted": false,
        "baseline_wrapper": "monomorphic volatile byte adapter; C1 historical rows used original memory/durable enum adapter",
        "resource_scope": "use measurement explicit client+server endpoints; generic wrapper process-tree discovery is incomplete on this guest",
        "unused_config_options": ["seconds", "warmup", "repetitions", "sample_every"],
        "validation": "operation errors and checksums only; integrated semantic tests are separate"})
    );
    if success {
        Ok(())
    } else {
        Err("measured operations failed".into())
    }
}

fn main() {
    if let Err(error) = execute() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
