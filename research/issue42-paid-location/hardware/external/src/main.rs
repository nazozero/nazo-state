//! #42 fresh-key byte paths. Fixed-count closed-loop operation durations are
//! measured separately from throughput, with exact final byte validation.
mod adapters;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/config.rs"]
mod config;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/kevy_reference.rs"]
mod kevy_reference;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/resources.rs"]
mod resources;
use adapters::ByteEngine;
use config::{Config, Engine, Mode, Rng, Workload};
use serde_json::{Value, json};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::Instant;

type Key = [u8; 16];
type BenchResult<T> = Result<T, String>;

fn process_cpu_ns() -> Option<u64> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Initialized output pointer; the clock measures all threads of this process.
    (unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut value) } == 0)
        .then(|| value.tv_sec as u64 * 1_000_000_000 + value.tv_nsec as u64)
}

#[inline]
fn inspect(value: &[u8]) -> u64 {
    value.len() as u64 + u64::from(value[0]) + u64::from(value[value.len() - 1])
}

struct Payloads {
    bytes: Vec<u8>,
    width: usize,
}
impl Payloads {
    fn new(keys: usize, width: usize) -> Self {
        let mut bytes = vec![0; keys.checked_mul(width).expect("payload capacity overflow")];
        for (index, row) in bytes.chunks_exact_mut(width).enumerate() {
            for (offset, byte) in row.iter_mut().enumerate() {
                // A fixed, documented key/offset-derived byte family. This is
                // setup work, never a random value generator on a timed path.
                *byte = (index as u64)
                    .wrapping_mul(131)
                    .wrapping_add((offset as u64).wrapping_mul(17))
                    .wrapping_add((index as u64) >> 8) as u8;
            }
            // Full targets are injective in the key index. The eight identity
            // bytes exclude the mutation marker and both timed read endpoints.
            row[2..10].copy_from_slice(&(index as u64).to_le_bytes());
        }
        Self { bytes, width }
    }
    #[inline]
    fn target(&self, index: usize) -> &[u8] {
        &self.bytes[index * self.width..(index + 1) * self.width]
    }
    fn initial(&self, index: usize) -> Vec<u8> {
        let mut initial = self.target(index).to_vec();
        // The timed reader consumes unchanged endpoints. Full final validation
        // can still distinguish a completed overwrite from a missing/no-op one.
        initial[1] ^= 0x80;
        initial
    }
}

fn quantiles(mut values: Vec<u64>) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let n = values.len();
    let rank = |num: usize, den: usize| values[(n * num).div_ceil(den) - 1];
    json!({"samples":n,"p50_ns":rank(1,2),"p95_ns":rank(95,100),"p99_ns":rank(99,100),
        "p999_ns":(n>=100_000).then(||rank(999,1000)),"max_ns":values[n-1],
        "method":"nearest rank; no timer subtraction"})
}

fn phase<B: ByteEngine>(
    engine: &B,
    c: &Config,
    keys: &[Key],
    payloads: &Payloads,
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
                ready.wait();
                go.wait();
                for _ in 0..ops {
                    let i = key_rng.index(c);
                    let choice = choice_rng.next() & 1 != 0;
                    let write =
                        c.workload == Workload::Write || c.workload == Workload::Mixed50 && choice;
                    // Common exact trace inputs, including payload-table address
                    // selection, are paid by every engine in the same loop.
                    let start = latency.then(Instant::now);
                    let key = &keys[i];
                    let payload = payloads.target(i);
                    let outcome = if write {
                        engine.write(key, payload).map(|()| 0)
                    } else {
                        engine.read(key)
                    };
                    if let Some(start) = start {
                        samples.push(start.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64);
                    }
                    match outcome {
                        Ok(value) => checksum = checksum.wrapping_add(black_box(value)),
                        Err(error) => {
                            errors += 1;
                            if first_error.is_none() {
                                first_error = Some(error);
                            }
                        }
                    }
                }
                let finish_ns = origin.get().unwrap().elapsed().as_nanos() as u64;
                done.wait();
                (index, checksum, errors, first_error, finish_ns, samples)
            }));
        }
        ready.wait();
        let before = resources::usage(std::process::id(), ticks);
        let cpu_before = process_cpu_ns();
        let start = Instant::now();
        origin.set(start).unwrap();
        go.wait();
        done.wait();
        let elapsed = start.elapsed().as_secs_f64();
        let cpu_after = process_cpu_ns();
        let after = resources::usage(std::process::id(), ticks);
        let mut workers = Vec::new();
        let mut errors = 0_u64;
        let mut checksum = 0_u64;
        let mut all_samples = Vec::new();
        for handle in handles {
            let (index, sum, count, first_error, finish, samples) =
                handle.join().map_err(|_| "worker panicked")?;
            errors += count;
            checksum = checksum.wrapping_add(sum);
            all_samples.extend_from_slice(&samples);
            workers.push(json!({"worker":index,"attempted":ops,"errors":count,
                "first_error":first_error,"checksum":sum,"finish_ns":finish,"latency":quantiles(samples)}));
        }
        let coarse_cpu = before
            .cpu_seconds
            .zip(after.cpu_seconds)
            .map(|(a, b)| b - a);
        let cpu = cpu_before
            .zip(cpu_after)
            .map(|(a, b)| (b - a) as f64 * 1e-9);
        let attempted = c
            .threads
            .checked_mul(ops)
            .ok_or("operation count overflow")? as u64;
        Ok(
            json!({"elapsed_seconds":elapsed,"attempted_operations":attempted,
            "successful_operations":attempted-errors,"errors":errors,"checksum":checksum,
            "operations_per_second":(attempted-errors)as f64/elapsed,
            "latency":quantiles(all_samples),"workers":workers,
            "client_cpu_seconds":cpu,"total_cpu_seconds":cpu,
            "total_mean_cpu_cores":cpu.map(|x|x/elapsed),
            "cpu_clock":"CLOCK_PROCESS_CPUTIME_ID; procfs memory endpoint bookkeeping excluded",
            "procfs_enclosing_cpu_seconds":coarse_cpu,"procfs_cpu_tick_seconds":1.0/ticks,
            "client_before":before,"client_after":after,
            "total_endpoint_rss_kib":[before.rss_kib,after.rss_kib],
            "total_endpoint_pss_kib":[before.pss_kib,after.pss_kib],
            "resource_scope":"single engine process endpoints; no server; not peak memory",
            "throughput_includes_start_finish_barriers":true}),
        )
    })
}

// This second traversal is entirely outside both throughput and latency timing.
// It has no calls to an engine or to the measured operation branch.
fn shadow(
    c: &Config,
    payloads: &Payloads,
    ops: usize,
    seed_offset: u64,
    writes: &mut [bool],
) -> Value {
    let mut rows = Vec::new();
    let mut sum = 0_u64;
    for worker in 0..c.threads {
        let seed = c
            .seed
            .wrapping_add(seed_offset)
            .wrapping_add((worker as u64).wrapping_mul(0x9e3779b97f4a7c15));
        let mut locations = Rng::new(seed);
        let mut decisions = Rng::new(seed ^ 0x7265616477726974);
        let mut checksum = 0_u64;
        let mut reads = 0_u64;
        let mut write_count = 0_u64;
        let mut trace = 0xcbf29ce484222325_u64;
        for _ in 0..ops {
            let key = locations.index(c);
            let coin = decisions.next() & 1;
            let is_write = match c.workload {
                Workload::Write => true,
                Workload::Mixed50 => coin == 1,
                _ => false,
            };
            trace = (trace ^ key as u64).wrapping_mul(0x100000001b3);
            trace = (trace ^ u64::from(is_write)).wrapping_mul(0x100000001b3);
            if is_write {
                writes[key] = true;
                write_count += 1;
            } else {
                reads += 1;
                checksum = checksum.wrapping_add(inspect(payloads.target(key)));
            }
        }
        sum = sum.wrapping_add(checksum);
        rows.push(
            json!({"worker":worker,"expected_checksum":checksum,"reads":reads,
            "writes":write_count,"trace_digest":trace,"attempted":ops}),
        );
    }
    json!({"workers":rows,"expected_checksum":sum})
}
fn checksum_matches(actual: &Value, expected: &Value) -> bool {
    actual["errors"].as_u64() == Some(0)
        && actual["checksum"] == expected["expected_checksum"]
        && actual["workers"].as_array().unwrap().len()
            == expected["workers"].as_array().unwrap().len()
        && actual["workers"]
            .as_array()
            .unwrap()
            .iter()
            .zip(expected["workers"].as_array().unwrap())
            .all(|(a, b)| {
                a["worker"] == b["worker"]
                    && a["checksum"] == b["expected_checksum"]
                    && a["errors"].as_u64() == Some(0)
            })
}
fn final_state<B: ByteEngine>(
    engine: &B,
    c: &Config,
    keys: &[Key],
    payloads: &Payloads,
    writes: &[bool],
) -> BenchResult<Value> {
    let start = Instant::now();
    let mut expected = vec![0; c.payload];
    let mut digest = 0xcbf29ce484222325_u64;
    for (index, key) in keys.iter().enumerate() {
        expected.copy_from_slice(payloads.target(index));
        if !writes[index] {
            expected[1] ^= 0x80;
        }
        if !engine.check(key, &expected)? {
            return Err(format!("final full-byte state mismatch at key {index}"));
        }
        for byte in key.iter().chain(expected.iter()) {
            digest = (digest ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
    }
    let len = engine.resident_len();
    if len != keys.len() {
        return Err(format!("final resident count {len} != {}", keys.len()));
    }
    Ok(
        json!({"keys_checked":keys.len(),"bytes_per_key":c.payload,"all_bytes_equal":true,
        "resident_len":len,"written_keys":writes.iter().filter(|&&x|x).count(),
        "state_digest":digest,"validation_ns":start.elapsed().as_nanos()}),
    )
}

fn run<B: ByteEngine>(
    make: impl FnOnce() -> BenchResult<B>,
    c: &Config,
    keys: &[Key],
    payloads: &Payloads,
    ops: usize,
    warmup: usize,
    latency: bool,
) -> BenchResult<Value> {
    let ticks = resources::ticks_per_second()?;
    let setup = Instant::now();
    let engine = make()?;
    let setup_ns = setup.elapsed().as_nanos();
    let warm = if warmup > 0 {
        Some(phase(&engine, c, keys, payloads, warmup, false, 0xabcdef)?)
    } else {
        None
    };
    let measured = phase(&engine, c, keys, payloads, ops, latency, 0)?;
    let mut writes = vec![false; c.keys];
    let warm_shadow = shadow(c, payloads, warmup, 0xabcdef, &mut writes);
    let measured_shadow = shadow(c, payloads, ops, 0, &mut writes);
    let warm_ok = warm
        .as_ref()
        .is_none_or(|v| checksum_matches(v, &warm_shadow));
    let measured_ok = checksum_matches(&measured, &measured_shadow);
    let state = match final_state(&engine, c, keys, payloads, &writes) {
        Ok(state) => state,
        Err(error) => json!({"all_bytes_equal":false,"error":error}),
    };
    let before_drop = resources::usage(std::process::id(), ticks);
    let destruction = Instant::now();
    drop(engine);
    let destruction_ns = destruction.elapsed().as_nanos();
    let after_drop = resources::usage(std::process::id(), ticks);
    Ok(
        json!({"setup_ns":setup_ns,"warmup":warm,"measurement":measured,
        "shadow_warmup":warm_shadow,"shadow_measured":measured_shadow,
        "warmup_shadow_matches":warm_ok,"measured_shadow_matches":measured_ok,
        "final_state":state,"destruction_ns":destruction_ns,
        "before_drop":before_drop,"after_drop":after_drop,
        "setup_to_validation_seconds":setup.elapsed().as_secs_f64()}),
    )
}
fn number(name: &str, default: usize) -> BenchResult<usize> {
    std::env::var(name).map_or(Ok(default), |v| {
        v.parse().map_err(|_| format!("invalid {name}"))
    })
}
fn execute() -> BenchResult<()> {
    let c = Config::parse()?;
    let variant = std::env::var("ISSUE42_VARIANT").unwrap_or_else(|_| "baseline".into());
    if !matches!(
        variant.as_str(),
        "baseline" | "box-direct" | "arena-direct" | "direct-native" | "grouped-swiss" | "kevy"
    ) || (variant == "kevy") != (c.engine == Engine::Kevy)
        || !matches!(c.engine, Engine::Nazo | Engine::Kevy)
    {
        return Err("invalid variant/engine pair".into());
    }
    if c.mode != Mode::Memory
        || c.pipeline != 1
        || c.target_rate.is_some()
        || c.maintenance_ms != 0
        || c.payload < 11
        || !matches!(
            c.workload,
            Workload::Read | Workload::Mixed50 | Workload::Write | Workload::TtlRead
        )
    {
        return Err("memory byte screen requires payload>=11, no pacing/maintenance, pipeline1, read/mixed50/write/ttl_read".into());
    }
    let ops = number("ISSUE42_OPS", 3_000_000)?;
    let warmup = number("ISSUE42_WARMUP_OPS", 20_000)?;
    let latency = number("ISSUE42_LATENCY", 0)? == 1;
    if ops == 0 || ops > 3_000_000 {
        return Err("operation count outside 1..=3000000".into());
    }
    let input_start = Instant::now();
    let keys = config::keys(c.keys);
    let payloads = Payloads::new(c.keys, c.payload);
    let input_setup_ns = input_start.elapsed().as_nanos();
    let result = match variant.as_str() {
        "baseline" => run(
            || adapters::Baseline::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        "box-direct" => run(
            || adapters::Boxed::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        "arena-direct" => run(
            || adapters::Arena::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        "direct-native" => run(
            || adapters::Direct::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        "grouped-swiss" => run(
            || adapters::GroupedSwiss::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        "kevy" => run(
            || adapters::Kevy::new(&c, &keys, &payloads),
            &c,
            &keys,
            &payloads,
            ops,
            warmup,
            latency,
        )?,
        _ => unreachable!(),
    };
    let success = result["warmup_shadow_matches"].as_bool() == Some(true)
        && result["measured_shadow_matches"].as_bool() == Some(true)
        && result["final_state"]["all_bytes_equal"].as_bool() == Some(true);
    println!(
        "{}",
        json!({"schema":2,"config":c,"candidate_variant":variant,
        "measurement":result["measurement"],"validation":result,
        "input_setup_ns":input_setup_ns,"input_payload_bytes":payloads.bytes.len(),
        "ops_per_worker":ops,"warmup_ops_per_worker":warmup,
        "measurement_mode":if latency {"every-operation closed-loop duration; no arrival-process claim"}else{"throughput without per-operation timers"},
        "trace":"unique key index in target bytes2..10; initial byte1 XOR128; overwrite target; reads consume length/first/last",
        "validation_scope":"independent untimed shadow traversal per worker plus complete final key/byte state and resident count",
        "contract":"borrow byte read or owned overwrite; all engines share payload address work",
        "scope":"exploratory shared guest; live TTL never intentionally expires; no native ownership/durable equivalence",
        "live_ttl_seconds":c.live_ttl().as_secs_f64(),"timer_overhead_subtracted":false,
        "unused_config_options":["seconds (except TTL lifetime)","warmup (except TTL lifetime)","repetitions","sample_every","directory","io_threads"]})
    );
    if success {
        Ok(())
    } else {
        Err("shadow validation failed".into())
    }
}
fn main() {
    if let Err(error) = execute() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
