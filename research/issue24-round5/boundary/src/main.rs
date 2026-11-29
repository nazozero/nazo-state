use nazo_state_issue24_boundary::{Boundary, initial};
use nazo_state_issue24_dynamic::{
    Eager, Factored, Initial, Mutation, NativeState, Payload, Stats, construct, mix, trace,
};
use std::hint::black_box;
use std::time::Instant;

struct Config<'a> {
    mode: &'a str,
    variant: &'a str,
    rows: usize,
    columns: usize,
    family: &'a str,
    parameter: usize,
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
    for column in 0..columns {
        assert_eq!(actual.column(column), expected.column(column));
    }
    checksum
}

/// Untimed independent current H bits. Boundary counts are obtained from actual
/// child/parent bit comparisons, not by reading any candidate's derivative set.
struct Topology {
    h: Vec<Vec<bool>>,
    boundary_counts: Vec<usize>,
    members: usize,
}

impl Topology {
    fn new(rows: usize, columns: usize, values: &[Initial]) -> Self {
        let mut h = vec![vec![false; rows]; columns];
        for value in values {
            h[value.column][value.row] ^= true;
        }
        let boundary_counts = h
            .iter()
            .map(|column| {
                (0..rows)
                    .filter(|&row| column[row] ^ (row > 0 && column[(row - 1) / 2]))
                    .count()
            })
            .collect();
        let members = h.iter().flatten().filter(|&&bit| bit).count();
        Self {
            h,
            boundary_counts,
            members,
        }
    }

    fn change(&mut self, row: usize, column: usize) {
        let bits = &mut self.h[column];
        let positions = [row, 2 * row + 1, 2 * row + 2];
        let mut before = 0;
        for &position in &positions {
            if position < bits.len() {
                before += usize::from(bits[position] ^ (position > 0 && bits[(position - 1) / 2]));
            }
        }
        if bits[row] {
            self.members -= 1;
        } else {
            self.members += 1;
        }
        bits[row] ^= true;
        let mut after = 0;
        for &position in &positions {
            if position < bits.len() {
                after += usize::from(bits[position] ^ (position > 0 && bits[(position - 1) / 2]));
            }
        }
        self.boundary_counts[column] = self.boundary_counts[column] - before + after;
    }

    fn boundaries(&self) -> (usize, usize) {
        (
            self.boundary_counts.iter().sum(),
            self.boundary_counts.iter().copied().max().unwrap_or(0),
        )
    }
}

fn record_stats(prefix: &str, s: &Stats) -> String {
    format!(
        "\"{prefix}_entries\":{},\"{prefix}_map_capacity\":{},\"{prefix}_parity_members\":{},\"{prefix}_max_parity_degree\":{},\"{prefix}_vector_capacity_bytes\":{}",
        s.entries, s.map_capacity, s.parity_members, s.max_parity_degree, s.vector_capacity_bytes
    )
}

fn expected_members(variant: &str, rows: usize, columns: usize, topology: &Topology) -> usize {
    match variant {
        "boundary-eager" => topology.members,
        "boundary-reference" => rows * columns - topology.members,
        "boundary-tree" => topology.boundaries().0,
        _ => unreachable!(),
    }
}

fn measure<S: NativeState<Payload>>(config: &Config<'_>) {
    let values = initial(
        config.rows,
        config.columns,
        config.family,
        config.parameter,
        config.seed ^ 0xb513_c27e_16a4_f938,
    );
    let operations = trace(
        config.rows,
        config.columns,
        values.len(),
        config.count,
        config.point,
        config.churn,
        config.seed ^ 0xc348_d29b_061f_a57e,
    );
    let mut expected: Eager<Payload> = construct(config.rows, config.columns, &values);
    let mut topology = Topology::new(config.rows, config.columns, &values);
    let initial_incidence_members = topology.members;
    let (initial_boundaries, initial_max_degree) = topology.boundaries();
    let initial_candidate_members =
        expected_members(config.variant, config.rows, config.columns, &topology);
    let mut maximum_incidence_members = topology.members;
    let mut maximum_boundaries = initial_boundaries;
    let mut maximum_degree = initial_max_degree;
    let mut expected_checksum = 0;
    let mut counts = [0usize; 5];
    for &op in &operations {
        match op.mutation {
            Mutation::Set { .. } => counts[0] += 1,
            Mutation::Insert(v) => {
                counts[1] += 1;
                if expected.get(v.key).is_none() {
                    topology.change(v.row, v.column);
                }
            }
            Mutation::Remove { key } => {
                counts[2] += 1;
                if let Some(v) = expected.get(key) {
                    topology.change(v.row, v.column);
                }
            }
            Mutation::Relabel { key, row, column } => {
                counts[3] += 1;
                if let Some(v) = expected.get(key) {
                    topology.change(v.row, v.column);
                    topology.change(row, column);
                }
            }
            Mutation::Feedback { .. } => counts[4] += 1,
        }
        expected_checksum = mix(expected_checksum, op.apply(&mut expected));
        let (members, degree) = topology.boundaries();
        maximum_incidence_members = maximum_incidence_members.max(topology.members);
        maximum_boundaries = maximum_boundaries.max(members);
        maximum_degree = maximum_degree.max(degree);
    }
    let (final_boundaries, final_max_degree) = topology.boundaries();
    let mut warmup: S = construct(config.rows, config.columns, &values);
    for &op in operations.iter().take(1024) {
        black_box(op.apply(black_box(&mut warmup)));
    }
    drop(warmup);
    let before = Instant::now();
    let mut state: S = construct(config.rows, config.columns, &values);
    let setup_ns = before.elapsed().as_nanos() as u64;
    let start_stats = state.stats();
    assert_eq!(start_stats.parity_members, initial_candidate_members);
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
    assert_eq!(
        end_stats.parity_members,
        expected_members(config.variant, config.rows, config.columns, &topology)
    );
    samples.sort_unstable();
    println!(
        concat!(
            "{{\"mode\":\"{}\",\"variant\":\"{}\",\"rows\":{},\"columns\":{},",
            "\"family\":\"{}\",\"parameter\":{},\"operations\":{},\"point_percent\":{},\"churn_percent\":{},\"seed\":{},",
            "\"warmup_operations\":{},\"elapsed_ns\":{},\"setup_ns\":{},\"checksum\":{},\"final_checksum\":{},",
            "\"set_requests\":{},\"insert_requests\":{},\"remove_requests\":{},\"relabel_requests\":{},\"feedback_requests\":{},",
            "\"initial_incidence_members\":{},\"max_incidence_members\":{},\"final_incidence_members\":{},",
            "\"initial_boundary_members\":{},\"initial_max_boundary_degree\":{},",
            "\"max_boundary_members\":{},\"max_boundary_degree\":{},\"final_boundary_members\":{},\"final_max_boundary_degree\":{},",
            "{},{},\"entry_bytes\":{},\"payload_bytes\":{},\"struct_bytes\":{},",
            "\"sample_count\":{},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},",
            "\"btree_node_bytes\":null,\"allocator_calls\":null,\"cpu_cycles\":null,\"cache_misses\":null,",
            "\"physical_exclusivity\":false,\"evidence_class\":\"exploratory_shared_host\"}}"
        ),
        config.mode,
        config.variant,
        config.rows,
        config.columns,
        config.family,
        config.parameter,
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
        initial_incidence_members,
        maximum_incidence_members,
        topology.members,
        initial_boundaries,
        initial_max_degree,
        maximum_boundaries,
        maximum_degree,
        final_boundaries,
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
        11,
        "usage: boundary throughput|latency VARIANT ROWS COLS FAMILY PARAM OPS POINT_PERCENT CHURN_PERCENT SEED"
    );
    let config = Config {
        mode: &args[1],
        variant: &args[2],
        rows: args[3].parse().unwrap(),
        columns: args[4].parse().unwrap(),
        family: &args[5],
        parameter: args[6].parse().unwrap(),
        count: args[7].parse().unwrap(),
        point: args[8].parse().unwrap(),
        churn: args[9].parse().unwrap(),
        seed: args[10].parse().unwrap(),
    };
    assert!(matches!(config.mode, "throughput" | "latency"));
    assert!(config.count > 0 && config.point + config.churn <= 100);
    match config.variant {
        "boundary-eager" => measure::<Eager<Payload>>(&config),
        "boundary-reference" => measure::<Factored<Payload>>(&config),
        "boundary-tree" => measure::<Boundary<Payload>>(&config),
        _ => panic!("unknown variant"),
    }
}
