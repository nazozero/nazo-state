use nazo_state_issue24_dynamic::{
    Eager, Factored, Initial, Mutation, NativeState, Payload, Stats, construct, initial, mix, trace,
};
use std::collections::BTreeSet;
use std::hint::black_box;
use std::time::Instant;

struct Config<'a> {
    mode: &'a str,
    variant: &'a str,
    rows: usize,
    columns: usize,
    degree: usize,
    count: usize,
    point: u64,
    churn: u64,
    seed: u64,
}

fn nullable(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

fn percentile(samples: &[u64], a: usize, b: usize) -> Option<u64> {
    (!samples.is_empty()).then(|| samples[(samples.len() * a).div_ceil(b).saturating_sub(1)])
}

fn compare<S: NativeState<Payload>>(actual: &S, expected: &Eager<Payload>, columns: usize) -> u64 {
    let mut keys = actual.keys();
    keys.sort_unstable();
    let mut expected_keys = expected.keys();
    expected_keys.sort_unstable();
    assert_eq!(keys, expected_keys);
    let mut checksum = 0;
    for key in keys {
        let a = actual.get(key).unwrap();
        let b = expected.get(key).unwrap();
        assert_eq!(
            (a.row, a.column, a.value, a.payload.id),
            (b.row, b.column, b.value, b.payload.id)
        );
        checksum = mix(
            mix(
                mix(mix(mix(checksum, key), a.row as u64), a.column as u64),
                a.value,
            ),
            a.payload.id,
        );
    }
    for col in 0..columns {
        assert_eq!(actual.column(col), expected.column(col));
    }
    checksum
}

/// Untimed reconstruction of E from the actual key map, not the representation
/// being timed. Updates only the affected parity cells while replaying requests.
fn toggle(sets: &mut [BTreeSet<usize>], row: usize, column: usize) {
    if !sets[column].remove(&row) {
        sets[column].insert(row);
    }
}

fn parity(sets: &[BTreeSet<usize>]) -> (usize, usize) {
    (
        sets.iter().map(BTreeSet::len).sum(),
        sets.iter().map(BTreeSet::len).max().unwrap_or(0),
    )
}

fn record_stats(prefix: &str, s: &Stats) -> String {
    format!(
        "\"{prefix}_entries\":{},\"{prefix}_map_capacity\":{},\"{prefix}_parity_members\":{},\"{prefix}_max_parity_degree\":{},\"{prefix}_vector_capacity_bytes\":{}",
        s.entries, s.map_capacity, s.parity_members, s.max_parity_degree, s.vector_capacity_bytes
    )
}

fn measure<S: NativeState<Payload>>(config: &Config<'_>) {
    let values = initial(
        config.rows,
        config.columns,
        config.degree,
        config.seed ^ 0xa431_b26d_09f3_e827,
    );
    let operations = trace(
        config.rows,
        config.columns,
        values.len(),
        config.count,
        config.point,
        config.churn,
        config.seed ^ 0xf237_c18a_b50e_946d,
    );
    let mut expected: Eager<Payload> = construct(config.rows, config.columns, &values);
    let all: BTreeSet<_> = (0..config.rows).collect();
    let mut exceptions = vec![all; config.columns];
    for Initial { row, column, .. } in &values {
        toggle(&mut exceptions, *row, *column);
    }
    let (initial_exceptions, initial_max_degree) = parity(&exceptions);
    let mut maximum_exceptions = initial_exceptions;
    let mut maximum_degree = initial_max_degree;
    let mut expected_checksum = 0;
    let mut counts = [0usize; 5];
    for &op in &operations {
        match op.mutation {
            Mutation::Set { .. } => counts[0] += 1,
            Mutation::Insert(v) => {
                counts[1] += 1;
                if expected.get(v.key).is_none() {
                    toggle(&mut exceptions, v.row, v.column);
                }
            }
            Mutation::Remove { key } => {
                counts[2] += 1;
                if let Some(v) = expected.get(key) {
                    toggle(&mut exceptions, v.row, v.column);
                }
            }
            Mutation::Relabel { key, row, column } => {
                counts[3] += 1;
                if let Some(v) = expected.get(key) {
                    toggle(&mut exceptions, v.row, v.column);
                    toggle(&mut exceptions, row, column);
                }
            }
            Mutation::Feedback { .. } => counts[4] += 1,
        }
        expected_checksum = mix(expected_checksum, op.apply(&mut expected));
        let (members, degree) = parity(&exceptions);
        maximum_exceptions = maximum_exceptions.max(members);
        maximum_degree = maximum_degree.max(degree);
    }
    let (final_exceptions, final_max_degree) = parity(&exceptions);
    let mut warmup: S = construct(config.rows, config.columns, &values);
    for &op in operations.iter().take(1024) {
        black_box(op.apply(black_box(&mut warmup)));
    }
    drop(warmup);
    let before = Instant::now();
    let mut state: S = construct(config.rows, config.columns, &values);
    let setup_ns = before.elapsed().as_nanos() as u64;
    let start_stats = state.stats();
    let mut samples = if config.mode == "latency" {
        Vec::with_capacity(config.count)
    } else {
        Vec::new()
    };
    let mut checksum = 0;
    let before = Instant::now();
    if config.mode == "latency" {
        for &op in &operations {
            let start = Instant::now();
            let value = black_box(black_box(op).apply(black_box(&mut state)));
            let ns = start.elapsed().as_nanos() as u64;
            checksum = mix(checksum, value);
            samples.push(ns);
        }
    } else {
        for &op in &operations {
            checksum = mix(
                checksum,
                black_box(black_box(op).apply(black_box(&mut state))),
            );
        }
    }
    let elapsed_ns = before.elapsed().as_nanos() as u64;
    assert_eq!(checksum, expected_checksum);
    let final_checksum = compare(&state, &expected, config.columns);
    let end_stats = state.stats();
    if config.variant == "dynamic-factored" {
        assert_eq!(end_stats.parity_members, final_exceptions);
    }
    samples.sort_unstable();
    println!(
        concat!(
            "{{\"mode\":\"{}\",\"variant\":\"{}\",\"rows\":{},\"columns\":{},",
            "\"initial_degree\":{},\"operations\":{},\"point_percent\":{},\"churn_percent\":{},\"seed\":{},",
            "\"warmup_operations\":{},\"elapsed_ns\":{},\"setup_ns\":{},\"checksum\":{},\"final_checksum\":{},",
            "\"set_requests\":{},\"insert_requests\":{},\"remove_requests\":{},\"relabel_requests\":{},\"feedback_requests\":{},",
            "\"initial_exception_members\":{},\"initial_max_exception_degree\":{},",
            "\"max_exception_members\":{},\"max_exception_degree\":{},\"final_exception_members\":{},\"final_max_exception_degree\":{},",
            "{},{},\"entry_bytes\":{},\"payload_bytes\":{},\"struct_bytes\":{},",
            "\"sample_count\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},",
            "\"btree_node_bytes\":null,\"allocator_calls\":null,\"cpu_cycles\":null,\"cache_misses\":null,",
            "\"physical_exclusivity\":false,\"evidence_class\":\"exploratory_shared_host\"}}"
        ),
        config.mode,
        config.variant,
        config.rows,
        config.columns,
        config.degree,
        config.count,
        config.point,
        config.churn,
        config.seed,
        config.count.min(1024),
        elapsed_ns,
        setup_ns,
        checksum,
        final_checksum,
        counts[0],
        counts[1],
        counts[2],
        counts[3],
        counts[4],
        initial_exceptions,
        initial_max_degree,
        maximum_exceptions,
        maximum_degree,
        final_exceptions,
        final_max_degree,
        record_stats("start", &start_stats),
        record_stats("end", &end_stats),
        end_stats.entry_bytes,
        size_of::<Payload>(),
        size_of::<S>(),
        samples.len(),
        nullable(percentile(&samples, 50, 100)),
        nullable(percentile(&samples, 95, 100)),
        nullable(percentile(&samples, 99, 100)),
        nullable(percentile(&samples, 999, 1000)),
        nullable(samples.last().copied()),
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        10,
        "usage: dynamic throughput|latency VARIANT ROWS COLS DEGREE OPS POINT_PERCENT CHURN_PERCENT SEED"
    );
    let config = Config {
        mode: &args[1],
        variant: &args[2],
        rows: args[3].parse().unwrap(),
        columns: args[4].parse().unwrap(),
        degree: args[5].parse().unwrap(),
        count: args[6].parse().unwrap(),
        point: args[7].parse().unwrap(),
        churn: args[8].parse().unwrap(),
        seed: args[9].parse().unwrap(),
    };
    assert!(matches!(config.mode, "throughput" | "latency"));
    assert!(config.count > 0 && config.point + config.churn <= 100);
    match config.variant {
        "dynamic-eager" => measure::<Eager<Payload>>(&config),
        "dynamic-factored" => measure::<Factored<Payload>>(&config),
        _ => panic!("unknown variant"),
    }
}
