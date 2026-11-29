use nazo_state_issue24_actions::coimage::{self, CoimageState};
use nazo_state_issue24_actions::{
    Direct, EagerTags, FactoredTags, ScanningTags, Shape, State, initial_values, trace,
};
use std::hint::black_box;
use std::time::Instant;

fn mix(checksum: u64, value: u64) -> u64 {
    checksum.rotate_left(7) ^ value.wrapping_add(0x9e37_79b9_7f4a_7c15)
}

fn quantile(sorted: &[u64], numerator: usize, denominator: usize) -> Option<u64> {
    if sorted.is_empty() {
        None
    } else {
        Some(sorted[((sorted.len() * numerator).div_ceil(denominator)).saturating_sub(1)])
    }
}

fn nullable(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |v| v.to_string())
}

struct Config<'a> {
    mode: &'a str,
    variant: &'a str,
    shape: Shape,
    operations: usize,
    point_percent: u64,
    seed: u64,
}

struct Measurement {
    elapsed_ns: u64,
    setup_ns: u64,
    checksum: u64,
    final_checksum: u64,
    vector_capacity_bytes: usize,
    struct_bytes: usize,
    samples: Vec<u64>,
}

fn emit(config: &Config<'_>, mut measurement: Measurement) {
    measurement.samples.sort_unstable();
    let samples = &measurement.samples;
    println!(
        concat!(
            "{{\"variant\":\"{}\",\"mode\":\"{}\",\"rows\":{},\"columns\":{},",
            "\"replicas\":{},\"logical_words\":{},\"operations\":{},\"point_percent\":{},",
            "\"seed\":{},\"warmup_operations\":{},\"elapsed_ns\":{},\"setup_ns\":{},",
            "\"checksum\":{},\"final_checksum\":{},\"vector_capacity_bytes\":{},",
            "\"struct_bytes\":{},\"sample_count\":{},\"p50_ns\":{},\"p95_ns\":{},",
            "\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},",
            "\"allocator_calls\":null,\"cpu_cycles\":null,\"instructions\":null,",
            "\"cache_misses\":null,\"branch_misses\":null,\"physical_exclusivity\":false,",
            "\"evidence_class\":\"exploratory_shared_host\"}}"
        ),
        config.variant,
        config.mode,
        config.shape.rows,
        config.shape.columns,
        config.shape.replicas,
        config.shape.len(),
        config.operations,
        config.point_percent,
        config.seed,
        config.operations.min(1024),
        measurement.elapsed_ns,
        measurement.setup_ns,
        measurement.checksum,
        measurement.final_checksum,
        measurement.vector_capacity_bytes,
        measurement.struct_bytes,
        samples.len(),
        nullable(quantile(samples, 50, 100)),
        nullable(quantile(samples, 95, 100)),
        nullable(quantile(samples, 99, 100)),
        nullable(quantile(samples, 999, 1000)),
        nullable(samples.last().copied()),
    );
}

fn measure_grid<S: State>(config: &Config<'_>) {
    let shape = config.shape;
    let initial = initial_values(shape, config.seed ^ 0x174c_27a5_bf39_0e61);
    let operations = trace(
        shape,
        config.operations,
        config.point_percent,
        config.seed ^ 0xe3bf_29a7_5621_c408,
    );
    let mut expected = Direct::new(shape, initial.clone());
    let mut expected_checksum = 0;
    for &operation in &operations {
        let (raw, column) = operation.apply(&mut expected);
        expected_checksum = mix(mix(expected_checksum, raw), column);
    }
    let mut warmup = S::new(shape, initial.clone());
    for &operation in operations.iter().take(1024) {
        black_box(operation.apply(black_box(&mut warmup)));
    }
    drop(warmup);
    let start = Instant::now();
    let mut measured = S::new(shape, initial);
    let setup_ns = start.elapsed().as_nanos() as u64;
    let mut samples = if config.mode == "latency" {
        Vec::with_capacity(config.operations)
    } else {
        Vec::new()
    };
    let mut checksum = 0;
    let start = Instant::now();
    if config.mode == "latency" {
        for &operation in &operations {
            let before = Instant::now();
            let (raw, column) = black_box(black_box(operation).apply(black_box(&mut measured)));
            let elapsed = before.elapsed().as_nanos() as u64;
            checksum = mix(mix(checksum, raw), column);
            samples.push(elapsed);
        }
    } else {
        for &operation in &operations {
            let (raw, column) = black_box(black_box(operation).apply(black_box(&mut measured)));
            checksum = mix(mix(checksum, raw), column);
        }
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    assert_eq!(checksum, expected_checksum, "trace result mismatch");
    let mut final_checksum = 0;
    for index in 0..shape.len() {
        let value = measured.get(index);
        assert_eq!(value, expected.get(index), "final raw mismatch at {index}");
        final_checksum = mix(final_checksum, value);
    }
    for column in 0..shape.columns {
        assert_eq!(measured.column(column), expected.column(column));
    }
    emit(
        config,
        Measurement {
            elapsed_ns,
            setup_ns,
            checksum,
            final_checksum,
            vector_capacity_bytes: measured.vector_capacity_bytes(),
            struct_bytes: size_of::<S>(),
            samples,
        },
    );
}

fn measure_coimage<S: CoimageState>(config: &Config<'_>) {
    let initial = initial_values(config.shape, config.seed ^ 0xf12c_3749_d8ab_065e);
    let operations = coimage::trace(
        config.shape.len(),
        config.operations,
        config.point_percent,
        config.seed ^ 0xa13e_249c_d507_6fb8,
    );
    let mut expected = coimage::Direct::new(initial.clone());
    let mut expected_checksum = 0;
    for &operation in &operations {
        expected_checksum = mix(expected_checksum, operation.apply(&mut expected));
    }
    let mut warmup = S::new(initial.clone());
    for &operation in operations.iter().take(1024) {
        black_box(operation.apply(black_box(&mut warmup)));
    }
    drop(warmup);
    let start = Instant::now();
    let mut measured = S::new(initial);
    let setup_ns = start.elapsed().as_nanos() as u64;
    let mut samples = if config.mode == "latency" {
        Vec::with_capacity(config.operations)
    } else {
        Vec::new()
    };
    let mut checksum = 0;
    let start = Instant::now();
    if config.mode == "latency" {
        for &operation in &operations {
            let before = Instant::now();
            let value = black_box(black_box(operation).apply(black_box(&mut measured)));
            let elapsed = before.elapsed().as_nanos() as u64;
            checksum = mix(checksum, value);
            samples.push(elapsed);
        }
    } else {
        for &operation in &operations {
            let value = black_box(black_box(operation).apply(black_box(&mut measured)));
            checksum = mix(checksum, value);
        }
    }
    let elapsed_ns = start.elapsed().as_nanos() as u64;
    assert_eq!(checksum, expected_checksum);
    let mut final_checksum = 0;
    for index in 0..measured.len() {
        let value = measured.get(index);
        assert_eq!(value, expected.get(index), "final raw mismatch at {index}");
        final_checksum = mix(final_checksum, value);
    }
    emit(
        config,
        Measurement {
            elapsed_ns,
            setup_ns,
            checksum,
            final_checksum,
            vector_capacity_bytes: measured.capacity_bytes(),
            struct_bytes: size_of::<S>(),
            samples,
        },
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        9,
        "usage: actions throughput|latency VARIANT ROWS COLS REPLICAS OPS POINT_PERCENT SEED"
    );
    let config = Config {
        mode: &args[1],
        variant: &args[2],
        shape: Shape::new(
            args[3].parse().unwrap(),
            args[4].parse().unwrap(),
            args[5].parse().unwrap(),
        ),
        operations: args[6].parse().unwrap(),
        point_percent: args[7].parse().unwrap(),
        seed: args[8].parse().unwrap(),
    };
    assert!(matches!(config.mode, "throughput" | "latency"));
    assert!(config.operations > 0 && config.point_percent <= 100);
    match config.variant {
        "grid-direct" => measure_grid::<Direct>(&config),
        "grid-eager" => measure_grid::<EagerTags>(&config),
        "grid-scan" => measure_grid::<ScanningTags>(&config),
        "grid-factored" => measure_grid::<FactoredTags>(&config),
        "coimage-direct" => measure_coimage::<coimage::Direct>(&config),
        "coimage-eager" => measure_coimage::<coimage::EagerCoimage>(&config),
        "coimage-lazy" => measure_coimage::<coimage::GlobalLazy>(&config),
        _ => panic!("unknown variant"),
    }
}
