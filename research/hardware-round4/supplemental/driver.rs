//! Minimal exploratory wrappers for pinned #24, #27 and #29 prototypes.
//! Built directly by rustc 1.100.0, Edition 2024; no external crates.
#![deny(unsafe_op_in_unsafe_fn)]

mod allocations;
#[allow(dead_code)]
mod cyclic;
#[allow(dead_code)]
mod gain;
#[allow(dead_code)]
mod pair;
#[allow(dead_code)]
mod frozen;

use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: allocations::CountingAllocator = allocations::CountingAllocator;

#[derive(Clone, Copy)]
struct CyclicOp {
    index: usize,
    factor_y: bool,
    delta: u64,
    coefficient: usize,
}

#[derive(Clone, Copy)]
pub struct GainOp {
    update: usize,
    delta: u8,
    target: usize,
    unavailable: [usize; 2],
}

#[derive(Clone, Copy)]
pub struct FrontierOp {
    parent: Option<usize>,
    a: usize,
    b: usize,
    r: usize,
}

fn random(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn fold(checksum: u64, value: u64, i: usize) -> u64 {
    checksum.rotate_left(7) ^ value.wrapping_add(i as u64)
}

fn digest(values: impl IntoIterator<Item = u64>) -> u64 {
    values.into_iter().enumerate().fold(0, |sum, (i, value)| fold(sum, value, i))
}

fn cyclic_initial(q: usize, support: usize) -> (Vec<u64>, Vec<u64>) {
    assert!(q > 0 && support <= q);
    let mut seed = 0xd5bf_361e_f203_4827;
    let x_high: Vec<u64> = (0..q).map(|_| random(&mut seed)).collect();
    let y_high: Vec<u64> = (0..q).map(|_| random(&mut seed)).collect();
    let mut x = x_high.clone();
    let mut y = y_high.clone();
    for i in 0..support {
        let slot = i * q / support;
        x[slot] ^= random(&mut seed) | 1;
        y[q - 1 - slot] ^= random(&mut seed) | 1;
    }
    x.extend(x_high);
    y.extend(y_high);
    (x, y)
}

fn cyclic_trace(q: usize, operations: usize) -> Vec<CyclicOp> {
    let mut seed = 0x6fc2_9349_738d_c1e5;
    (0..operations).map(|_| CyclicOp {
        index: random(&mut seed) as usize % q,
        factor_y: random(&mut seed) & 1 != 0,
        delta: random(&mut seed),
        coefficient: random(&mut seed) as usize % (2 * q),
    }).collect()
}

fn cyclic_control_step(x: &mut [u64], y: &mut [u64], op: &CyclicOp) -> u64 {
    let q = x.len() / 2;
    let factor = if op.factor_y { &mut *y } else { &mut *x };
    factor[op.index] ^= op.delta;
    factor[op.index + q] ^= op.delta;
    // Exact length-2q cyclic convolution. This direct O(q) reference avoids
    // integer division in its inner loop but is not claimed to be best known.
    x.iter().enumerate().fold(0, |answer, (j, &value)| {
        let source = if op.coefficient >= j {
            op.coefficient - j
        } else {
            x.len() - (j - op.coefficient)
        };
        answer ^ (value & y[source])
    })
}

fn cyclic_candidate_step(state: &mut cyclic::CyclicProduct, op: &CyclicOp) -> u64 {
    if op.factor_y {
        state.xor_y_pair(op.index, op.delta, op.delta);
    } else {
        state.xor_x_pair(op.index, op.delta, op.delta);
    }
    state.coefficient(op.coefficient).value
}

fn gain_initial(h: usize) -> Vec<u8> {
    let mut seed = 0xe3b6_4572_c1d4_a908;
    (0..h * (h - 1)).map(|_| random(&mut seed) as u8).collect()
}

fn gain_trace(h: usize, operations: usize) -> Vec<GainOp> {
    assert!(h >= 3);
    let l = h * (h - 1);
    let mut seed = 0xe735_a92c_d140_3b67;
    (0..operations).map(|_| {
        let update = random(&mut seed) as usize % l;
        let delta = random(&mut seed) as u8;
        let target = random(&mut seed) as usize % l;
        let first = (target + 1 + random(&mut seed) as usize % (l - 1)) % l;
        let mut second = random(&mut seed) as usize % l;
        while second == target || second == first {
            second = (second + 1) % l;
        }
        GainOp { update, delta, target, unavailable: [first, second] }
    }).collect()
}

fn frontier_trace(n: usize) -> Vec<FrontierOp> {
    let mut seed = 0x7926_835a_23bc_4def;
    (0..n).map(|e| FrontierOp {
        parent: e.checked_sub(2),
        a: random(&mut seed) as usize % (e + 1),
        b: random(&mut seed) as usize % (e + 1),
        r: random(&mut seed) as usize % (e + 1),
    }).collect()
}

fn frontier_oracle(op: &FrontierOp) -> u64 {
    let below = |a: usize| op.r <= a && op.r % 2 == a % 2;
    u64::from(below(op.a) || below(op.b)) | (u64::from(below(op.a) && below(op.b)) << 1)
}

struct Observation {
    elapsed_ns: Option<u64>,
    checksum: u64,
    census: Option<[u64; 4]>,
}

fn observe<T>(trace: &[T], census: bool, mut operation: impl FnMut(&T) -> u64) -> Observation {
    let mut checksum = 0;
    let elapsed_ns;
    let allocation_counts;
    if census {
        allocations::start();
        for (i, op) in trace.iter().enumerate() {
            checksum = fold(checksum, black_box(operation(black_box(op))), i);
        }
        allocation_counts = Some(allocations::stop());
        elapsed_ns = None;
    } else {
        let start = Instant::now();
        for (i, op) in trace.iter().enumerate() {
            let value = black_box(operation(black_box(op)));
            checksum = fold(checksum, value, i);
        }
        elapsed_ns = Some(start.elapsed().as_nanos() as u64);
        allocation_counts = None;
    }
    Observation { elapsed_ns, checksum, census: allocation_counts }
}

fn nullable(value: Option<u64>) -> String {
    value.map_or_else(|| "null".into(), |v| v.to_string())
}

struct Description<'a> {
    case: &'a str,
    issue: u64,
    scale: usize,
    scale_kind: &'static str,
    support: Option<usize>,
    operations: usize,
    unit: &'static str,
    retained_capacity_bytes: Option<usize>,
    records: Option<(usize, usize, usize)>,
}

fn emit(description: Description<'_>, result: Observation) {
    let counts = result.census;
    let records = description.records;
    println!(concat!(
        "{{\"case\":\"{}\",\"issue\":{},\"scale\":{},\"scale_kind\":\"{}\",",
        "\"support_per_factor\":{},\"operations\":{},\"unit\":\"{}\",",
        "\"elapsed_ns\":{},\"checksum\":{},\"sample_every\":null,\"sample_count\":0,",
        "\"sample_p50_ns\":null,\"sample_p99_ns\":null,",
        "\"allocator_calls\":{},\"allocator_requested_bytes\":{},\"deallocator_calls\":{},",
        "\"reallocation_calls\":{},\"retained_vector_capacity_bytes\":{},",
        "\"event_records\":{},\"color_index_records\":{},\"snapshot_records\":{},",
        "\"cpu_cycles\":null,\"instructions\":null,\"cache_misses\":null,",
        "\"branch_misses\":null,\"hardware_atomic_operations\":null,",
        "\"coherence_events\":null,\"actual_moved_bytes\":null,",
        "\"evidence_class\":\"exploratory_shared_host\"}}"
    ),
        description.case, description.issue, description.scale, description.scale_kind,
        nullable(description.support.map(|v| v as u64)), description.operations, description.unit,
        nullable(result.elapsed_ns), result.checksum,
        nullable(counts.map(|v| v[0])), nullable(counts.map(|v| v[1])),
        nullable(counts.map(|v| v[2])), nullable(counts.map(|v| v[3])),
        nullable(description.retained_capacity_bytes.map(|v| v as u64)),
        nullable(records.map(|v| v.0 as u64)), nullable(records.map(|v| v.1 as u64)),
        nullable(records.map(|v| v.2 as u64)),
    );
}

fn run_cyclic(case: &str, q: usize, support: usize, operations: usize, census: bool) {
    let trace = cyclic_trace(q, operations);
    let (mut expected_x, mut expected_y) = cyclic_initial(q, support);
    let expected = digest(trace.iter().map(|op| cyclic_control_step(&mut expected_x, &mut expected_y, op)));
    let expected_final = digest(expected_x.iter().copied().chain(expected_y.iter().copied()));
    drop((expected_x, expected_y));
    let (mut x, mut y) = cyclic_initial(q, support);
    let result;
    if case == "cyclic-sparse" {
        let mut state = cyclic::CyclicProduct::new(&x[..q], x[q..].to_vec(), &y[..q], y[q..].to_vec());
        drop((x, y));
        result = observe(&trace, census, |op| cyclic_candidate_step(&mut state, op));
        assert_eq!(state.support_sizes(), (support, support));
        assert_eq!(digest((0..2 * q).map(|i| state.x(i)).chain((0..2 * q).map(|i| state.y(i)))), expected_final);
    } else {
        result = observe(&trace, census, |op| cyclic_control_step(&mut x, &mut y, op));
        assert_eq!(digest(x.iter().copied().chain(y.iter().copied())), expected_final);
    }
    assert_eq!(result.checksum, expected);
    emit(Description {
        case, issue: 24, scale: q, scale_kind: "factor_half_length",
        support: Some(support), operations,
        unit: "paired_equal_xor_update_plus_one_exact_cyclic_coefficient_64_gf2_lanes",
        retained_capacity_bytes: None, records: None,
    }, result);
}

fn run_gain(case: &str, h: usize, operations: usize, census: bool) {
    let trace = gain_trace(h, operations);
    let mut expected_raw = gain_initial(h);
    let expected = digest(trace.iter().map(|op| {
        expected_raw[op.update] ^= op.delta;
        u64::from(expected_raw[op.target])
    }));
    let mut state = gain::BenchState::new(h, gain_initial(h));
    let result = observe(&trace, census, |op| state.step(op, case == "gain-dense-control"));
    assert_eq!(result.checksum, expected);
    state.validate_final(&expected_raw);
    emit(Description {
        case, issue: 27, scale: h, scale_kind: "hints",
        support: None, operations,
        unit: "one_point_update_plus_target_recovery_with_three_unavailable_raw_symbols",
        retained_capacity_bytes: Some(state.retained_capacity_bytes()), records: None,
    }, result);
}

fn run_frontier(case: &str, n: usize, census: bool) {
    let trace = frontier_trace(n);
    let expected = digest(trace.iter().map(frontier_oracle));
    let (result, retained_capacity_bytes, records);
    if case == "frontier-pair" {
        let mut state = pair::BenchState::default();
        result = observe(&trace, census, |op| state.step(op));
        retained_capacity_bytes = state.retained_capacity_bytes();
        records = state.records();
    } else {
        let mut state = frozen::BenchState::new(case == "frontier-runs");
        result = observe(&trace, census, |op| state.step(op));
        retained_capacity_bytes = state.retained_capacity_bytes();
        records = state.records();
    }
    assert_eq!(result.checksum, expected);
    emit(Description {
        case, issue: 29, scale: n, scale_kind: "history_events", support: None,
        operations: n,
        unit: "alternating_width2_insert_plus_union_and_intersection_membership",
        retained_capacity_bytes: Some(retained_capacity_bytes), records: Some(records),
    }, result);
}

fn validate_cyclic() -> usize {
    let mut comparisons = 0;
    for q in [1, 4, 32, 256] {
        for support in [0, 1, q / 2, q] {
            let (mut x, mut y) = cyclic_initial(q, support);
            let mut state = cyclic::CyclicProduct::new(&x[..q], x[q..].to_vec(), &y[..q], y[q..].to_vec());
            for op in &cyclic_trace(q, 512) {
                assert_eq!(cyclic_candidate_step(&mut state, op), cyclic_control_step(&mut x, &mut y, op));
                comparisons += 1;
            }
            for i in 0..2 * q {
                assert_eq!(state.x(i), x[i]);
                assert_eq!(state.y(i), y[i]);
            }
        }
    }
    comparisons
}

fn validate_gain() -> usize {
    let mut comparisons = 0;
    for h in [3, 8, 16] {
        let mut expected = gain_initial(h);
        let mut candidate = gain::BenchState::new(h, gain_initial(h));
        let mut control = gain::BenchState::new(h, gain_initial(h));
        for op in &gain_trace(h, 1024) {
            expected[op.update] ^= op.delta;
            assert_eq!(candidate.step(op, false), u64::from(expected[op.target]));
            assert_eq!(control.step(op, true), u64::from(expected[op.target]));
            comparisons += 2;
        }
        candidate.validate_final(&expected);
        control.validate_final(&expected);
    }
    comparisons
}

fn validate_frontier() -> usize {
    let mut comparisons = 0;
    for n in [1, 2, 64, 4096] {
        let mut pair = pair::BenchState::default();
        let mut dense = frozen::BenchState::new(false);
        let mut runs = frozen::BenchState::new(true);
        for op in &frontier_trace(n) {
            let expected = frontier_oracle(op);
            assert_eq!(pair.step(op), expected);
            assert_eq!(dense.step(op), expected);
            assert_eq!(runs.step(op), expected);
            comparisons += 3;
        }
    }
    comparisons
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("validate") {
        println!("{{\"cyclic_per_operation_comparisons\":{},\"gain_per_operation_comparisons\":{},\"frontier_per_operation_comparisons\":{},\"passed\":true}}", validate_cyclic(), validate_gain(), validate_frontier());
        return;
    }
    assert_eq!(args.len(), 6, "usage: supplemental CASE SCALE OPERATIONS SUPPORT_OR_ZERO CENSUS_0_OR_1");
    let case = args[1].as_str();
    let scale: usize = args[2].parse().unwrap();
    let operations: usize = args[3].parse().unwrap();
    let support: usize = args[4].parse().unwrap();
    let census = match args[5].as_str() { "0" => false, "1" => true, _ => panic!("census is 0 or 1") };
    assert!(scale > 0 && operations > 0);
    match case {
        "cyclic-sparse" | "cyclic-direct-control" => run_cyclic(case, scale, support, operations, census),
        "gain-family" | "gain-dense-control" => run_gain(case, scale, operations, census),
        "frontier-pair" | "frontier-dense" | "frontier-runs" => {
            assert_eq!(operations, scale, "one insertion per retained-history event");
            run_frontier(case, scale, census);
        }
        _ => panic!("unknown case"),
    }
}

#[cfg(test)]
mod supplemental_tests {
    #[test]
    fn cyclic_paired_trace_matches_full_convolution() { super::validate_cyclic(); }
    #[test]
    fn gain_three_erasure_trace_matches_raw_oracle() { super::validate_gain(); }
    #[test]
    fn frontier_trace_matches_two_chain_oracle() { super::validate_frontier(); }
}
