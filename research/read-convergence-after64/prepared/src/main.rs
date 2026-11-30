//! Public-API-only stable-key lifecycle diagnostic. No production changes.
//! A synthetic application model, not a captured application trace.
use nazo_state::{PreparedRead, Store};
use serde_json::{Value, json};
use std::hash::{BuildHasher, RandomState};
use std::hint::black_box;
use std::time::Instant;

type State = Store<Vec<u8>, Vec<u8>>;
type VecHandle<'a> = PreparedRead<'a, Vec<u8>, Vec<u8>, Vec<u8>>;
type SliceHandle<'a> = PreparedRead<'a, Vec<u8>, Vec<u8>, [u8]>;

#[derive(Clone, Copy, Debug)]
enum Mode {
    OrdinaryVec,
    OrdinarySlice,
    PreparedVec,
    PreparedSlice,
}
impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::OrdinaryVec => "ordinary_vec",
            Self::OrdinarySlice => "ordinary_slice",
            Self::PreparedVec => "prepared_vec",
            Self::PreparedSlice => "prepared_slice",
        }
    }
}

struct Config {
    keys: usize,
    key_bytes: usize,
    value_bytes: usize,
    shards: usize,
    reuse: usize,
    cycles: usize,
    blocks: usize,
    hit_percent: usize,
    seed: u64,
    components: bool,
}
impl Config {
    fn parse() -> Self {
        let mut c = Self {
            keys: 65536,
            key_bytes: 16,
            value_bytes: 64,
            shards: 256,
            reuse: 8,
            cycles: 1,
            blocks: 2,
            hit_percent: 100,
            seed: 42,
            components: true,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            let v = args.next().expect("each argument needs a value");
            match arg.as_str() {
                "--keys" => c.keys = v.parse().unwrap(),
                "--key-bytes" => c.key_bytes = v.parse().unwrap(),
                "--value-bytes" => c.value_bytes = v.parse().unwrap(),
                "--shards" => c.shards = v.parse().unwrap(),
                "--reuse" => c.reuse = v.parse().unwrap(),
                "--cycles" => c.cycles = v.parse().unwrap(),
                "--blocks" => c.blocks = v.parse().unwrap(),
                "--hit-percent" => c.hit_percent = v.parse().unwrap(),
                "--seed" => c.seed = v.parse().unwrap(),
                "--components" => c.components = v.parse::<u8>().unwrap() != 0,
                _ => panic!("unknown argument {arg}"),
            }
        }
        assert!(c.keys > 0 && c.key_bytes >= 8 && c.value_bytes > 0);
        assert!(c.reuse > 0 && c.cycles > 0 && c.blocks > 0);
        assert!(c.hit_percent <= 100);
        assert!(c.shards.is_power_of_two() && c.shards <= 65536);
        c
    }
}

#[derive(Default, Clone, Copy)]
struct Cost {
    wall_ns: u64,
    cpu_ns: u64,
}
impl Cost {
    fn plus(&mut self, other: Cost) {
        self.wall_ns += other.wall_ns;
        self.cpu_ns += other.cpu_ns;
    }
    fn json(self) -> Value {
        json!({"wall_ns": self.wall_ns, "cpu_ns": self.cpu_ns})
    }
}
fn cpu() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Diagnostic-only libc use. Production remains forbid(unsafe_code).
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn timed<T>(f: impl FnOnce() -> T) -> (T, Cost) {
    let wall = Instant::now();
    let begin = cpu();
    let value = black_box(f());
    let end = cpu();
    let cost = Cost {
        wall_ns: wall.elapsed().as_nanos() as u64,
        cpu_ns: end - begin,
    };
    (value, cost)
}

fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
fn key(id: u64, len: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; len];
    bytes[..8].copy_from_slice(&id.to_le_bytes());
    let mut r = id ^ 0x727573745f6b6579;
    for chunk in bytes[8..].chunks_mut(8) {
        let word = next(&mut r).to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
    bytes
}
fn value(id: usize, len: usize) -> Vec<u8> {
    let mut r = id as u64 ^ 0x7061796c6f61645f;
    let mut bytes = vec![0u8; len];
    for chunk in bytes.chunks_mut(8) {
        let word = next(&mut r).to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
    bytes
}

// Consume all payload bytes in every mode. No clone or allocation in a read.
#[inline]
fn consume(v: Option<&Vec<u8>>) -> u64 {
    match v {
        Some(v) => v.iter().fold(0x6a09e667f3bcc909_u64, |a, &b| {
            a.rotate_left(5) ^ u64::from(b)
        }),
        None => 0xbb67ae8584caa73b,
    }
}
#[inline(never)]
fn read_vec(s: &State, keys: &[Vec<u8>], trace: &[usize], reuse: usize) -> u64 {
    (0..reuse).fold(0u64, |sum, _| {
        trace.iter().fold(sum, |sum, &i| {
            sum.wrapping_add(s.read(black_box(&keys[i]), consume))
        })
    })
}
#[inline(never)]
fn read_slice(s: &State, keys: &[Vec<u8>], trace: &[usize], reuse: usize) -> u64 {
    (0..reuse).fold(0u64, |sum, _| {
        trace.iter().fold(sum, |sum, &i| {
            sum.wrapping_add(s.read(black_box(keys[i].as_slice()), consume))
        })
    })
}
#[inline(never)]
fn read_prepared_vec(handles: &[VecHandle<'_>], trace: &[usize], reuse: usize) -> u64 {
    (0..reuse).fold(0u64, |sum, _| {
        trace.iter().fold(sum, |sum, &i| {
            sum.wrapping_add(black_box(&handles[i]).read(consume))
        })
    })
}
#[inline(never)]
fn read_prepared_slice(handles: &[SliceHandle<'_>], trace: &[usize], reuse: usize) -> u64 {
    (0..reuse).fold(0u64, |sum, _| {
        trace.iter().fold(sum, |sum, &i| {
            sum.wrapping_add(black_box(&handles[i]).read(consume))
        })
    })
}

// Main comparison: exactly two CPU clock reads and two wall clock reads per
// whole block, never per request or per lifecycle. Each cycle pays construction
// and destruction again, so cycles does not secretly increase the reuse factor.
fn lifecycle(
    mode: Mode,
    cycles: usize,
    reuse: usize,
    s: &State,
    keys: &[Vec<u8>],
    trace: &[usize],
) -> u64 {
    let mut checksum = 0u64;
    match mode {
        Mode::OrdinaryVec => {
            for _ in 0..cycles {
                checksum = checksum.wrapping_add(read_vec(s, keys, trace, reuse));
            }
        }
        Mode::OrdinarySlice => {
            for _ in 0..cycles {
                checksum = checksum.wrapping_add(read_slice(s, keys, trace, reuse));
            }
        }
        Mode::PreparedVec => {
            for _ in 0..cycles {
                let mut handles = Vec::with_capacity(keys.len());
                handles.extend(keys.iter().map(|q| s.prepare_read(q)));
                checksum =
                    checksum.wrapping_add(read_prepared_vec(black_box(&handles), trace, reuse));
                drop(black_box(handles));
            }
        }
        Mode::PreparedSlice => {
            for _ in 0..cycles {
                let mut handles = Vec::with_capacity(keys.len());
                handles.extend(keys.iter().map(|q| s.prepare_read(q.as_slice())));
                checksum =
                    checksum.wrapping_add(read_prepared_slice(black_box(&handles), trace, reuse));
                drop(black_box(handles));
            }
        }
    }
    checksum
}

// Separate diagnostic pass. These stage timers are intentionally absent from
// main total results. The sum is not an uninstrumented end-to-end measurement.
fn components(
    mode: Mode,
    cycles: usize,
    reuse: usize,
    s: &State,
    keys: &[Vec<u8>],
    trace: &[usize],
) -> Value {
    let mut allocate = Cost::default();
    let mut build = Cost::default();
    let mut steady = Cost::default();
    let mut destroy = Cost::default();
    let mut checksum = 0u64;
    for _ in 0..cycles {
        match mode {
            Mode::OrdinaryVec | Mode::OrdinarySlice => {
                let (sum, cost) = timed(|| match mode {
                    Mode::OrdinaryVec => read_vec(s, keys, trace, reuse),
                    Mode::OrdinarySlice => read_slice(s, keys, trace, reuse),
                    _ => unreachable!(),
                });
                checksum = checksum.wrapping_add(sum);
                steady.plus(cost);
            }
            Mode::PreparedVec => {
                let (mut handles, cost) = timed(|| Vec::<VecHandle<'_>>::with_capacity(keys.len()));
                allocate.plus(cost);
                let (_, cost) = timed(|| handles.extend(keys.iter().map(|q| s.prepare_read(q))));
                build.plus(cost);
                let (sum, cost) = timed(|| read_prepared_vec(black_box(&handles), trace, reuse));
                checksum = checksum.wrapping_add(sum);
                steady.plus(cost);
                let (_, cost) = timed(|| drop(black_box(handles)));
                destroy.plus(cost);
            }
            Mode::PreparedSlice => {
                let (mut handles, cost) =
                    timed(|| Vec::<SliceHandle<'_>>::with_capacity(keys.len()));
                allocate.plus(cost);
                let (_, cost) =
                    timed(|| handles.extend(keys.iter().map(|q| s.prepare_read(q.as_slice()))));
                build.plus(cost);
                let (sum, cost) = timed(|| read_prepared_slice(black_box(&handles), trace, reuse));
                checksum = checksum.wrapping_add(sum);
                steady.plus(cost);
                let (_, cost) = timed(|| drop(black_box(handles)));
                destroy.plus(cost);
            }
        }
    }
    json!({"mode": mode.name(), "cycles": cycles, "checksum": checksum,
        "allocation": allocate.json(), "build": build.json(), "steady": steady.json(),
        "drop": destroy.json(), "instrumented_stage_sum_only": true})
}

fn memory() -> Value {
    let mut out = serde_json::Map::new();
    match std::fs::read_to_string("/proc/self/smaps_rollup") {
        Ok(text) => {
            for line in text.lines() {
                if let Some((name, fields)) = line.split_once(':') {
                    if matches!(name, "Rss" | "Pss" | "Private_Clean" | "Private_Dirty") {
                        let kb: u64 = fields.split_whitespace().next().unwrap().parse().unwrap();
                        out.insert(format!("{}_bytes", name.to_lowercase()), json!(kb * 1024));
                    }
                }
            }
        }
        Err(e) => {
            out.insert("error".into(), json!(e.to_string()));
        }
    }
    Value::Object(out)
}
fn memory_probe(mode: Mode, reuse: usize, s: &State, keys: &[Vec<u8>], trace: &[usize]) -> Value {
    let before = memory();
    let (alive, checksum, capacity_bytes) = match mode {
        Mode::PreparedVec => {
            let handles: Vec<_> = keys.iter().map(|q| s.prepare_read(q)).collect();
            let sum = read_prepared_vec(&handles, trace, reuse);
            let mem = memory();
            let bytes = handles.capacity() * std::mem::size_of::<VecHandle<'_>>();
            drop(black_box(handles));
            (mem, sum, bytes)
        }
        Mode::PreparedSlice => {
            let handles: Vec<_> = keys.iter().map(|q| s.prepare_read(q.as_slice())).collect();
            let sum = read_prepared_slice(&handles, trace, reuse);
            let mem = memory();
            let bytes = handles.capacity() * std::mem::size_of::<SliceHandle<'_>>();
            drop(black_box(handles));
            (mem, sum, bytes)
        }
        _ => unreachable!(),
    };
    json!({"mode": mode.name(), "before": before, "handles_alive": alive,
        "after_drop": memory(), "handle_capacity_bytes": capacity_bytes,
        "checksum": checksum, "not_peak_or_allocation_census": true})
}

fn oracle(s: &State, queries: &[Vec<u8>], expected: &[Option<Vec<u8>>], config: &Config) {
    assert_eq!(s.resident_len(), config.keys);
    // Verify all residents even if every query is a miss. Regeneration is outside timing.
    for id in 0..config.keys {
        let resident = key(id as u64, config.key_bytes);
        let payload = value(id, config.value_bytes);
        s.read(resident.as_slice(), |v| assert_eq!(v, Some(&payload)));
    }
    for (q, expected) in queries.iter().zip(expected) {
        s.read(q.as_slice(), |v| assert_eq!(v, expected.as_ref()));
    }
}

fn main() {
    let c = Config::parse();
    let store = Store::with_shards(c.keys, c.shards); // default RandomState
    let hits = c.keys * c.hit_percent / 100;
    let mut queries = Vec::with_capacity(c.keys);
    let mut expected = Vec::with_capacity(c.keys);
    for i in 0..c.keys {
        let resident_key = key(i as u64, c.key_bytes);
        let payload = value(i, c.value_bytes);
        store.insert(resident_key.clone(), payload.clone());
        if i < hits {
            queries.push(resident_key);
            expected.push(Some(payload));
        } else {
            queries.push(key((i as u64) | (1u64 << 63), c.key_bytes));
            expected.push(None);
        }
    }
    // Vec and borrowed-slice representations must use the same Hash contract.
    // This independent randomized builder does not expose any seed.
    let hash_builder = RandomState::new();
    for query in &queries {
        assert_eq!(
            hash_builder.hash_one(query),
            hash_builder.hash_one(query.as_slice())
        );
    }
    let mut rng = c.seed;
    let mut trace: Vec<_> = (0..c.keys).collect();
    for i in (1..trace.len()).rev() {
        let j = next(&mut rng) as usize % (i + 1);
        trace.swap(i, j);
    }
    // A fixed N-entry permutation is reused, so trace residency is independent
    // of reuse. This deliberately models a fixed access order, not a real trace.
    let expected_cycle = trace
        .iter()
        .fold(0u64, |sum, &i| {
            sum.wrapping_add(consume(expected[i].as_ref()))
        })
        .wrapping_mul(c.reuse as u64);
    let expected_total = expected_cycle.wrapping_mul(c.cycles as u64);
    oracle(&store, &queries, &expected, &c);
    // Same one-pass ordinary warmup before all timed blocks; no measured result
    // is discarded or selectively rerun. Each mode sees every trace identically.
    assert_eq!(
        read_slice(&store, &queries, &trace, c.reuse),
        expected_cycle
    );
    let base_memory = memory();
    let modes = [
        Mode::OrdinaryVec,
        Mode::PreparedVec,
        Mode::PreparedSlice,
        Mode::OrdinarySlice,
    ];
    let mut total_rows = Vec::new();
    for block in 0..c.blocks {
        let mut forward = modes;
        forward.rotate_left(block % modes.len());
        for (position, mode) in forward
            .iter()
            .copied()
            .chain(forward.iter().copied().rev())
            .enumerate()
        {
            let (sum, cost) =
                timed(|| lifecycle(mode, c.cycles, c.reuse, &store, &queries, &trace));
            assert_eq!(sum, expected_total, "payload checksum mismatch");
            total_rows.push(json!({"block": block, "position": position,
                "mode": mode.name(), "operations": trace.len() * c.reuse * c.cycles,
                "checksum": sum, "wall_ns": cost.wall_ns, "cpu_ns": cost.cpu_ns,
                "includes_allocation_build_read_drop": true}));
        }
    }
    let component_rows: Vec<_> = if c.components {
        modes
            .iter()
            .copied()
            .map(|mode| {
                let row = components(mode, c.cycles, c.reuse, &store, &queries, &trace);
                assert_eq!(row["checksum"].as_u64(), Some(expected_total));
                row
            })
            .collect()
    } else {
        Vec::new()
    };
    let memory_rows = [Mode::PreparedVec, Mode::PreparedSlice].map(|mode| {
        let row = memory_probe(mode, c.reuse, &store, &queries, &trace);
        assert_eq!(row["checksum"].as_u64(), Some(expected_cycle));
        row
    });
    oracle(&store, &queries, &expected, &c);
    println!(
        "{}",
        json!({
            "source": "af3f425c13d345e168eddb91dec60ee53baee237",
            "model": "synthetic stable query identity; one fixed N-entry permutation repeated reuse times; no captured application trace",
            "keys": c.keys, "key_bytes": c.key_bytes, "value_bytes": c.value_bytes,
            "shards": c.shards, "reuse": c.reuse, "cycles": c.cycles, "blocks": c.blocks,
            "hit_percent_requested": c.hit_percent, "hit_queries": hits, "seed": c.seed,
            "ordinary_hasher": "default std::collections::hash_map::RandomState",
            "handle_vec_bytes": std::mem::size_of::<VecHandle<'_>>(),
            "handle_slice_bytes": std::mem::size_of::<SliceHandle<'_>>(),
            "query_vector_header_bytes": queries.capacity() * std::mem::size_of::<Vec<u8>>(),
            "query_payload_capacity_bytes": queries.iter().map(Vec::capacity).sum::<usize>(),
            "trace_entries": trace.len(), "trace_repetitions_per_lifecycle": c.reuse,
            "query_vec_slice_hash_equal": true,
            "resident_payload_oracle_before_after": true,
            "trace_capacity_bytes": trace.capacity() * std::mem::size_of::<usize>(),
            "expected_oracle_payload_capacity_bytes": expected.iter().filter_map(Option::as_ref).map(Vec::capacity).sum::<usize>(),
            "base_process_memory": base_memory, "total": total_rows,
            "components": component_rows, "memory_probe_after_timing": memory_rows,
            "payload_oracle_before_after": true, "timing_scope": "single-thread process CPU and monotonic wall per lifecycle block"
        })
    );
}
