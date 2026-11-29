//! Exploratory sequential component screen. Never a formal hardware benchmark.
#![forbid(unsafe_code)]

use nazo_state_complexity_r2::{Direct, Eager, GroupParity, Lazy, PairParity, Shape, WordStore};
use std::hint::black_box;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Op {
    slot: usize,
    delta: u64,
    write: bool,
}

fn trace(n: usize, count: usize, read_pct: u64, mut state: u64) -> Vec<Op> {
    assert!(state != 0 && read_pct <= 100);
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            Op {
                slot: (state >> 8) as usize % n,
                delta: state.rotate_left(21),
                write: state % 100 >= read_pct,
            }
        })
        .collect()
}

fn execute<S: WordStore>(store: &mut S, op: Op) -> Option<u64> {
    if op.write {
        store.xor_update(black_box(op.slot), black_box(op.delta));
        None
    } else {
        Some(black_box(store.read(black_box(op.slot))))
    }
}

fn digest_add(digest: u64, value: u64, slot: usize) -> u64 {
    digest
        .wrapping_mul(0x9e3779b97f4a7c15)
        .wrapping_add(value.rotate_left((slot % 64) as u32))
}

/// One randomized offset per 32-operation block, on a separate SplitMix stream.
fn sampling_plan(count: usize, seed: u64) -> Vec<bool> {
    let mut sampled = vec![false; count];
    let mut state = seed;
    for base in (0..count).step_by(32) {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        sampled[base + z as usize % (count - base).min(32)] = true;
    }
    sampled
}

fn sample_json(mut values: Vec<u64>) -> String {
    values.sort_unstable();
    if values.is_empty() {
        return "{\"count\":0,\"p50_ns\":null,\"p95_ns\":null,\"p99_ns\":null,\"p999_ns\":null,\"max_ns\":null}".into();
    }
    let quantile = |numerator: usize, denominator: usize| {
        values[(values.len() * numerator).div_ceil(denominator) - 1]
    };
    format!(
        "{{\"count\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{}}}",
        values.len(),
        quantile(1, 2),
        quantile(95, 100),
        quantile(99, 100),
        quantile(999, 1000),
        values[values.len() - 1]
    )
}

struct Case<'a> {
    name: &'a str,
    k: u32,
    d: u32,
    read_pct: u64,
    count: usize,
    seed: u64,
    shape_ns: u64,
}

fn measure<S: WordStore>(case: &Case<'_>, shape: &Shape, build: impl Fn(Vec<u64>) -> S) {
    let initial: Vec<_> = (0..shape.len())
        .map(|i| (i as u64 + 1).wrapping_mul(0xd6e8feb86659fd93))
        .collect();
    let trace = trace(shape.len(), case.count, case.read_pct, case.seed);
    let mut expected = initial.clone();
    let mut expected_digest = 0_u64;
    let mut read_count = 0_u64;
    let mut write_count = 0_u64;
    for op in &trace {
        if op.write {
            expected[op.slot] ^= op.delta;
            write_count += 1;
        } else {
            expected_digest = digest_add(expected_digest, expected[op.slot], op.slot);
            read_count += 1;
        }
    }

    // Warm a separate object; recreate the same initial logical state afterwards.
    let mut warm = build(initial.clone());
    for &op in trace.iter().take(4096) {
        black_box(execute(&mut warm, op));
    }
    warm.drain();
    drop(warm);
    let setup = Instant::now();
    let mut store = build(initial.clone());
    let setup_ns = setup.elapsed().as_nanos() as u64;
    let owned = store
        .owned_capacity_bytes()
        .map_or("null".to_string(), |v| v.to_string());
    for (i, &v) in initial.iter().enumerate() {
        assert_eq!(store.read(i), v);
    }
    let mut read_samples = Vec::with_capacity(case.count / 32 + 1);
    let mut write_samples = Vec::with_capacity(case.count / 32 + 1);
    let mut raw_samples = Vec::with_capacity(case.count / 32 + 1);
    let sampling_seed = case.seed ^ 0xA0761D6478BD642F;
    let sampled = sampling_plan(case.count, sampling_seed);
    let mut digest = 0_u64;
    let started = Instant::now();
    for (i, &op) in trace.iter().enumerate() {
        let result = if sampled[i] {
            let stamp = Instant::now();
            let value = execute(&mut store, op);
            let ns = stamp.elapsed().as_nanos() as u64;
            raw_samples.push((i, ns));
            if op.write {
                write_samples.push(ns);
            } else {
                read_samples.push(ns);
            }
            value
        } else {
            execute(&mut store, op)
        };
        if let Some(v) = result {
            digest = digest_add(digest, v, op.slot);
        }
    }
    let active_ns = started.elapsed().as_nanos() as u64;
    let drain = Instant::now();
    store.drain();
    let drain_ns = drain.elapsed().as_nanos() as u64;
    assert_eq!(digest, expected_digest, "timed read digest");
    for (i, &v) in expected.iter().enumerate() {
        assert_eq!(store.read(i), v, "final exact slot {i}");
    }
    let final_digest = expected
        .iter()
        .enumerate()
        .fold(0, |h, (i, &v)| digest_add(h, v, i));

    // Independent of timing: trace/model counts, not measured CPU memory events.
    let limit = match case.name {
        "lazy8" => Some(8),
        "lazy64" => Some(64),
        _ => None,
    };
    let mut pending = 0;
    let mut pending_reads = 0_u64;
    let mut active_flushes = 0_u64;
    let mut sampled_flushes = 0_u64;
    if let Some(limit) = limit {
        for (i, op) in trace.iter().enumerate() {
            if op.write {
                if pending == limit {
                    active_flushes += 1;
                    sampled_flushes += u64::from(sampled[i]);
                    pending = 0;
                }
                pending += 1;
            } else {
                pending_reads += pending;
            }
        }
    }
    let is_rir = matches!(case.name, "eager" | "lazy8" | "lazy64");
    let hint_updates = if is_rir {
        Some(write_count * shape.writes[0].len() as u64)
    } else if matches!(case.name, "pair" | "group") {
        Some(write_count)
    } else if case.name == "direct" {
        Some(0)
    } else {
        None
    };
    let hint_updates = hint_updates.map_or("null".into(), |v| v.to_string());
    let shape_bytes = if is_rir {
        shape.owned_capacity_bytes()
    } else {
        0
    };
    let raw_samples = raw_samples
        .iter()
        .map(|(i, ns)| format!("[{i},{ns}]"))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "{{\"schema\":1,\"classification\":\"exploratory_shared_host\",\"variant\":\"{}\",\"k\":{},\"d\":{},\"slots\":{},\"read_pct\":{},\"operations\":{},\"seed\":{},\"reads\":{},\"writes\":{},\"active_ns\":{},\"drain_ns\":{},\"constructor_ns\":{},\"harness_shape_ns\":{},\"shape_capacity_bytes\":{},\"store_capacity_bytes\":{},\"trace_capacity_bytes\":{},\"hint_updates_including_drain_model_count\":{},\"pending_entries_examined_model_count\":{},\"read_digest\":\"{:016x}\",\"final_digest\":\"{:016x}\",\"all_final_slots_checked\":true,\"sampling_rule\":\"one_splitmix_offset_per_32\",\"sampling_seed\":\"{:016x}\",\"sampling_plan_capacity_bytes\":{},\"active_flushes_model_count\":{},\"sampled_flushes_model_count\":{},\"read_latency\":{},\"write_latency\":{},\"latency_samples\":[{}],\"pmu_cycles\":null,\"pmu_instructions\":null,\"pmu_cache_misses\":null,\"formal_hardware_admission\":false}}",
        case.name,
        case.k,
        case.d,
        shape.len(),
        case.read_pct,
        case.count,
        case.seed,
        read_count,
        write_count,
        active_ns,
        drain_ns,
        setup_ns,
        case.shape_ns,
        shape_bytes,
        owned,
        trace.capacity() * std::mem::size_of::<Op>(),
        hint_updates,
        pending_reads,
        digest,
        final_digest,
        sampling_seed,
        sampled.capacity(),
        active_flushes,
        sampled_flushes,
        sample_json(read_samples),
        sample_json(write_samples),
        raw_samples
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        8,
        "screen VARIANT K D READ_PCT OPS SEED exploratory"
    );
    assert_eq!(
        args[7], "exploratory",
        "this driver has no formal benchmark mode"
    );
    let k = args[2].parse().unwrap();
    let d = args[3].parse().unwrap();
    let stamp = Instant::now();
    let shape = Shape::new(k, d);
    let shape_ns = stamp.elapsed().as_nanos() as u64;
    let case = Case {
        name: &args[1],
        k,
        d,
        read_pct: args[4].parse().unwrap(),
        count: args[5].parse().unwrap(),
        seed: args[6].parse().unwrap(),
        shape_ns,
    };
    assert!((4096..=1_048_576).contains(&case.count));
    match case.name {
        "direct" => measure(&case, &shape, Direct::new),
        "eager" => measure(&case, &shape, |v| Eager::new(&shape, v)),
        "pair" => measure(&case, &shape, PairParity::new),
        "group" => measure(&case, &shape, |v| GroupParity::johnson_6_3(&shape, v)),
        "lazy8" => measure(&case, &shape, |v| Lazy::new(&shape, v, 8)),
        "lazy64" => measure(&case, &shape, |v| Lazy::new(&shape, v, 64)),
        #[cfg(feature = "engine-control")]
        "nazo" => measure(&case, &shape, nazo_state_complexity_r2::NazoControl::new),
        _ => panic!("unknown variant"),
    }
}
