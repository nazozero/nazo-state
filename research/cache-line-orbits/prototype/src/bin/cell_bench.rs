//! Local decoder/controller microbenchmark; no timing runs during source creation.
//! Safe Rust, exact 1.100.0 / Edition 2024. Each CSV row is one measured run.
//! Native pointee allocation, full-key hashing and global routing are excluded.
#![forbid(unsafe_code)]

use line_orbits::orbit_cell::OrbitCell;
use std::hint::black_box;
use std::num::NonZeroU64;
use std::time::Instant;

#[derive(Clone, Copy)]
struct Query {
    cell: usize,
    residue: u64,
    home: u8,
    expected: u64,
}

fn parameter(name: &str, default: usize) -> usize {
    std::env::args()
        .find_map(|arg| arg.strip_prefix(name).map(|value| value.parse().unwrap()))
        .unwrap_or(default)
}

fn fixture(n: usize) -> (Vec<OrbitCell<NonZeroU64>>, Vec<Query>) {
    let mut cells = Vec::with_capacity(n);
    let mut queries = Vec::with_capacity(n);
    for i in 0..n {
        let mut cell: OrbitCell<NonZeroU64> = OrbitCell::new();
        let base = i as u64 * 17;
        let keys = [
            (base, 0),
            (base, 1),
            (base + 5, (i & 1) as u8),
            (base + 9, ((i >> 1) & 1) as u8),
        ];
        for (j, &(residue, home)) in keys[..1 + (i & 3)].iter().enumerate() {
            assert!(
                cell.insert(
                    residue,
                    home,
                    NonZeroU64::new(4 * i as u64 + j as u64 + 1).unwrap()
                )
                .is_ok()
            );
        }
        assert_eq!(cell.decoded_homes(), cell.decoded_homes_legacy());
        let first = cell.entries().into_iter().flatten().next().unwrap();
        queries.push(Query {
            cell: i,
            residue: first.0,
            home: first.1,
            expected: first.2.get(),
        });
        cells.push(cell);
    }
    let mut state = 0x1704_7900_64a7_d1ee_u64;
    for i in (1..n).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        queries.swap(i, state as usize % (i + 1));
    }
    (cells, queries)
}

fn read(cells: &[OrbitCell<NonZeroU64>], query: Query, workload: &str, variant: &str) -> u64 {
    let cell = black_box(&cells[query.cell]);
    match (workload, variant) {
        ("decode", "parent_scan") => u64::from(cell.decoded_homes_legacy()),
        ("decode", "compiled_lut") => u64::from(cell.decoded_homes()),
        ("decode", "compact_lut") => u64::from(cell.decoded_homes_compact()),
        (_, "parent_eager") => cell
            .find_legacy_eager(query.residue, query.home)
            .map_or(0, |value| value.get()),
        (_, "parent_lazy") => cell
            .find_legacy_lazy(query.residue, query.home)
            .map_or(0, |value| value.get()),
        (_, "compiled_lazy") => cell
            .find(query.residue, query.home)
            .map_or(0, |value| value.get()),
        (_, "compact_lazy") => cell
            .find_compact(query.residue, query.home)
            .map_or(0, |value| value.get()),
        (_, "query_local") => cell
            .find_query_local(query.residue, query.home)
            .map_or(0, |value| value.get()),
        _ => unreachable!(),
    }
}

fn main() {
    let n = parameter("--cells=", 64);
    let iterations = parameter("--iterations=", 1_000_000);
    let rounds = parameter("--rounds=", 5);
    assert!(n.is_power_of_two() && iterations > 0 && rounds > 0);
    assert_eq!(std::mem::size_of::<OrbitCell<NonZeroU64>>(), 64);
    let (cells, queries) = fixture(n);
    let misses: Vec<Query> = queries
        .iter()
        .map(|query| Query {
            residue: u64::MAX - query.cell as u64,
            expected: 0,
            ..*query
        })
        .collect();
    let suites: [(&str, &[&str], &[Query]); 3] = [
        (
            "decode",
            &["parent_scan", "compiled_lut", "compact_lut"],
            &queries,
        ),
        (
            "hit",
            &[
                "parent_eager",
                "parent_lazy",
                "compiled_lazy",
                "compact_lazy",
                "query_local",
            ],
            &queries,
        ),
        (
            "miss",
            &[
                "parent_eager",
                "parent_lazy",
                "compiled_lazy",
                "compact_lazy",
                "query_local",
            ],
            &misses,
        ),
    ];
    for &(workload, variants, trace) in &suites {
        for &query in trace {
            let expected = if workload == "decode" {
                u64::from(cells[query.cell].decoded_homes())
            } else {
                query.expected
            };
            for &variant in variants {
                assert_eq!(read(&cells, query, workload, variant), expected);
            }
        }
    }
    println!(
        "round,cell_count,cell_bytes,query_bytes,workload,variant,iterations,operations,elapsed_ns,ns_per_operation,checksum"
    );
    for round in 0..rounds {
        for &(workload, variants, trace) in &suites {
            for offset in 0..variants.len() {
                let variant = variants[(round + offset) % variants.len()];
                let mut checksum = 0_u64;
                for i in 0..iterations.min(100_000) {
                    checksum =
                        checksum.wrapping_add(read(&cells, trace[i & (n - 1)], workload, variant));
                }
                black_box(checksum);
                checksum = 0;
                let started = Instant::now();
                for i in 0..iterations {
                    checksum =
                        checksum.wrapping_add(read(&cells, trace[i & (n - 1)], workload, variant));
                }
                let elapsed = started.elapsed().as_nanos();
                black_box(checksum);
                println!(
                    "{round},{n},{},{},{workload},{variant},{iterations},{iterations},{elapsed},{:.6},{checksum}",
                    n * 64,
                    n * std::mem::size_of::<Query>(),
                    elapsed as f64 / iterations as f64
                );
            }
        }
        let (mut cells, trace) = fixture(n);
        let mut checksum = 0_u64;
        let started = Instant::now();
        for i in 0..iterations {
            let query = trace[i & (n - 1)];
            let cell = black_box(&mut cells[query.cell]);
            let (value, removal) = cell.remove(query.residue, query.home);
            let value = value.unwrap();
            checksum = checksum.wrapping_add(value.get());
            let insertion = cell.insert(query.residue, query.home, value).unwrap();
            checksum = checksum.wrapping_add(u64::from(
                removal.survivor_transfers + insertion.survivor_transfers,
            ));
        }
        let elapsed = started.elapsed().as_nanos();
        black_box(checksum);
        let operations = 2 * iterations;
        println!(
            "{round},{n},{},{},remove_reinsert,compiled_lut,{iterations},{operations},{elapsed},{:.6},{checksum}",
            n * 64,
            n * std::mem::size_of::<Query>(),
            elapsed as f64 / operations as f64
        );
    }
}
