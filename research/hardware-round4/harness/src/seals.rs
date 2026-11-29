//! #25 hardware-facing kernels. All accesses retain SeqCst; timings do not
//! establish engine performance or a reclamation protocol.
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

pub mod gauge;
mod group;
mod parallel;
#[allow(dead_code)]
mod pinned;

fn parent(v: usize) -> usize {
    if v <= 3 { 0 } else { (v - 2) / 2 }
}

pub fn cases() -> &'static [&'static str] {
    &[
        "seal-read",
        "seal-replace",
        "direct-atomic-read",
        "direct-atomic-replace",
        "row-lock-read",
        "row-lock-replace",
        "group-gauge-word",
        "group-gauge-line",
        "group-gauge-fused",
        "group-lock",
        "seal-one-writer-readers",
        "direct-one-writer-readers",
        "lock-one-writer-readers",
    ]
}

fn request(i: usize, cfg: &crate::Config) -> (usize, u16) {
    let bits = crate::mix64(i as u64 ^ cfg.seed);
    (
        bits as usize % cfg.n,
        crate::mix64(bits ^ 0x25f0_19a7) as u16,
    )
}

fn group_request(i: usize, cfg: &crate::Config) -> (usize, [u16; 6]) {
    let bits = crate::mix64(i as u64 ^ cfg.seed);
    let deltas = if i & 1 == 0 {
        let a = bits as u16 | 1;
        let b = a ^ 2;
        [a, a, a, a, b, b]
    } else {
        std::array::from_fn(|j| {
            crate::mix64(bits ^ (j as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)) as u16 | 1
        })
    };
    (bits as usize % cfg.n, deltas)
}

fn expected_points(cfg: &crate::Config, initial: &[u16]) -> Vec<u16> {
    let mut expected = initial.to_vec();
    for i in 0..cfg.ops {
        let (index, value) = request(i, cfg);
        expected[index] = value;
    }
    expected
}

pub fn run(case: &str, cfg: &crate::Config) -> crate::RunResult {
    if case.ends_with("one-writer-readers") {
        return run_writer_readers(case, cfg);
    }
    if cfg.threads > 1 && case.ends_with("read") {
        return run_parallel_read(case, cfg);
    }
    assert_eq!(
        cfg.threads, 1,
        "these kernels have one declared writer/worker; no hidden parallelism"
    );
    assert!(cfg.n > 0);
    if case.starts_with("group-") {
        return run_group(case, cfg);
    }
    assert!(
        cfg.n <= 65_535,
        "pinned #25 scalar prototype's fixed capacity"
    );
    assert!(cfg.ops < 0x7fff_ffff, "finite fresh-generation horizon");
    let initial: Vec<_> = (0..cfg.n).map(|i| i as u16).collect();
    let read = case.ends_with("read");
    let mut loads = 0_u64;
    let mut stores = 0_u64;
    let mut result;
    let scalar_bytes;
    match case {
        "seal-read" | "seal-replace" => {
            let (mut writer, reader) = pinned::new_balanced(&initial);
            scalar_bytes = reader.shared_scalar_bytes();
            result = crate::measure(cfg, |i| {
                let (index, next) = request(i, cfg);
                if read {
                    let (value, cost) = reader.read(index);
                    loads += cost.raw_loads as u64;
                    u64::from(value)
                } else {
                    let cost = writer
                        .replace(index, next)
                        .expect("declared generation budget");
                    loads += (cost.operand_loads + cost.edge_update_loads) as u64;
                    stores += (cost.data_stores + cost.commit_stores) as u64;
                    u64::from(next)
                }
            });
            let expected = if read {
                initial.clone()
            } else {
                expected_points(cfg, &initial)
            };
            for (i, &wanted) in expected.iter().enumerate() {
                assert_eq!(reader.read(i).0, wanted);
            }
        }
        "direct-atomic-read" | "direct-atomic-replace" => {
            let cells: Box<[_]> = initial
                .iter()
                .map(|&x| AtomicU64::new(u64::from(x)))
                .collect();
            scalar_bytes = cells.len() * size_of::<AtomicU64>();
            result = crate::measure(cfg, |i| {
                let (index, next) = request(i, cfg);
                if read {
                    loads += 1;
                    cells[index].load(SeqCst)
                } else {
                    stores += 1;
                    cells[index].store(u64::from(next), SeqCst);
                    u64::from(next)
                }
            });
            let expected = if read {
                initial.clone()
            } else {
                expected_points(cfg, &initial)
            };
            for (cell, &wanted) in cells.iter().zip(&expected) {
                assert_eq!(cell.load(SeqCst), u64::from(wanted));
            }
        }
        "row-lock-read" | "row-lock-replace" => {
            let cells: Box<[_]> = initial.iter().copied().map(RwLock::new).collect();
            scalar_bytes = cells.len() * size_of::<RwLock<u16>>();
            result = crate::measure(cfg, |i| {
                let (index, next) = request(i, cfg);
                if read {
                    u64::from(*cells[index].read().unwrap())
                } else {
                    *cells[index].write().unwrap() = next;
                    u64::from(next)
                }
            });
            let expected = if read {
                initial.clone()
            } else {
                expected_points(cfg, &initial)
            };
            for (cell, &wanted) in cells.iter().zip(&expected) {
                assert_eq!(*cell.read().unwrap(), wanted);
            }
        }
        _ => panic!("unknown seal case: {case}"),
    }
    result.semantics = "fixed indexed u16 point read/replace; no keys, native V, TTL, deletion, transaction or durability; one worker; SC atomic controls; finite generation";
    result.metrics.extend([
        ("encoded_state_bytes", scalar_bytes as u64),
        ("source_atomic_loads", loads),
        ("source_seqcst_stores", stores),
        ("source_atomic_store_bytes", stores * 8),
        ("source_kernel_hot_path_allocations", 0),
    ]);
    result
}

fn run_parallel_read(case: &str, cfg: &crate::Config) -> crate::RunResult {
    assert!((1..=65_535).contains(&cfg.n));
    let initial: Vec<_> = (0..cfg.n).map(|i| i as u16).collect();
    let (mut result, bytes) = match case {
        "seal-read" => {
            let (_writer, reader) = pinned::new_balanced(&initial);
            let result = parallel::readers(cfg, |index| {
                let (value, cost) = reader.read(index);
                (u64::from(value), cost.raw_loads as u64)
            });
            (result, reader.shared_scalar_bytes())
        }
        "direct-atomic-read" => {
            let cells: Box<[_]> = initial
                .iter()
                .map(|&x| AtomicU64::new(u64::from(x)))
                .collect();
            (
                parallel::readers(cfg, |index| (cells[index].load(SeqCst), 1)),
                cells.len() * size_of::<AtomicU64>(),
            )
        }
        "row-lock-read" => {
            let cells: Box<[_]> = initial.iter().copied().map(RwLock::new).collect();
            (
                parallel::readers(cfg, |index| (u64::from(*cells[index].read().unwrap()), 0)),
                cells.len() * size_of::<RwLock<u16>>(),
            )
        }
        _ => panic!("unknown parallel read case: {case}"),
    };
    result.metrics.push(("encoded_state_bytes", bytes as u64));
    result
}

fn run_writer_readers(case: &str, cfg: &crate::Config) -> crate::RunResult {
    assert!((4..=65_535).contains(&cfg.n));
    assert!(cfg.ops < 0x7fff_ffff);
    let target = cfg.n - 1;
    let observed = parent(target + 1) - 1;
    let initial: Vec<_> = (0..cfg.n).map(|i| i as u16).collect();
    let next = |i| request(i, cfg).1;
    let (mut result, bytes) = match case {
        "seal-one-writer-readers" => {
            let (mut writer, reader) = pinned::new_balanced(&initial);
            let result = parallel::writer_readers(
                cfg,
                |i| {
                    let value = next(i);
                    let cost = writer.replace(target, value).unwrap();
                    (
                        u64::from(value),
                        (cost.operand_loads + cost.edge_update_loads) as u64,
                        (cost.data_stores + cost.commit_stores) as u64,
                    )
                },
                || {
                    let (value, cost) = reader.read(observed);
                    assert_eq!(value, initial[observed]);
                    (u64::from(value), cost.raw_loads as u64)
                },
            );
            assert_eq!(reader.read(target).0, next(cfg.ops - 1));
            (result, reader.shared_scalar_bytes())
        }
        "direct-one-writer-readers" => {
            let cells: Box<[_]> = initial
                .iter()
                .map(|&x| AtomicU64::new(u64::from(x)))
                .collect();
            let result = parallel::writer_readers(
                cfg,
                |i| {
                    let value = next(i);
                    cells[target].store(u64::from(value), SeqCst);
                    (u64::from(value), 0, 1)
                },
                || {
                    let value = cells[observed].load(SeqCst);
                    assert_eq!(value, u64::from(initial[observed]));
                    (value, 1)
                },
            );
            assert_eq!(cells[target].load(SeqCst), u64::from(next(cfg.ops - 1)));
            (result, cells.len() * size_of::<AtomicU64>())
        }
        "lock-one-writer-readers" => {
            let cells: Box<[_]> = initial.iter().copied().map(RwLock::new).collect();
            let result = parallel::writer_readers(
                cfg,
                |i| {
                    let value = next(i);
                    *cells[target].write().unwrap() = value;
                    (u64::from(value), 0, 0)
                },
                || {
                    let value = *cells[observed].read().unwrap();
                    assert_eq!(value, initial[observed]);
                    (u64::from(value), 0)
                },
            );
            assert_eq!(*cells[target].read().unwrap(), next(cfg.ops - 1));
            (result, cells.len() * size_of::<RwLock<u16>>())
        }
        _ => unreachable!(),
    };
    result.metrics.extend([
        ("encoded_state_bytes", bytes as u64),
        ("write_target_row", target as u64),
        ("unchanged_observed_row", observed as u64),
    ]);
    result
}

fn run_group(case: &str, cfg: &crate::Config) -> crate::RunResult {
    assert!(cfg.ops < 0x7fff_ffff);
    let mut expected = vec![[0_u16; 9]; cfg.n];
    let mut result;
    let mut atomic_stores = 0_u64;
    let mut written_line_sum = 0_u64;
    let storage;
    if case == "group-lock" {
        let groups: Box<[_]> = (0..cfg.n).map(|_| RwLock::new([0_u16; 9])).collect();
        storage = groups.len() * size_of::<RwLock<[u16; 9]>>();
        result = crate::measure(cfg, |i| {
            let (index, deltas) = group_request(i, cfg);
            let mut values = groups[index].write().unwrap();
            for j in 0..6 {
                values[j + 3] ^= deltas[j];
            }
            u64::from(deltas[0])
        });
        for i in 0..cfg.ops {
            let (index, deltas) = group_request(i, cfg);
            for j in 0..6 {
                expected[index][j + 3] ^= deltas[j];
            }
        }
        for (actual, wanted) in groups.iter().zip(&expected) {
            assert_eq!(&*actual.read().unwrap(), wanted);
        }
    } else {
        assert!(
            case == "group-gauge-word" || case == "group-gauge-line" || case == "group-gauge-fused"
        );
        let weighted = case == "group-gauge-line";
        let fused = case == "group-gauge-fused";
        let groups: Box<[_]> = (0..cfg.n).map(|_| group::Group::default()).collect();
        let mut generations = vec![0_u32; cfg.n];
        let (line_ids, seal_line) = groups[0].actual_line_ids();
        for group in &groups {
            assert_eq!(group.actual_line_ids(), (line_ids, seal_line));
        }
        let mut optimizer = gauge::Optimizer::new(&group::PARITY, &line_ids, seal_line);
        storage = groups.len() * size_of::<group::Group>();
        result = crate::measure(cfg, |i| {
            let (index, deltas) = group_request(i, cfg);
            let q0 = group::corrections(deltas);
            let epsilon = if fused {
                group::fused_weighted(&deltas)
            } else if weighted {
                optimizer.weighted(&q0, 1, |_| 3)
            } else {
                optimizer.word_mode(&q0)
            };
            generations[index] += 1;
            atomic_stores += groups[index].apply(&q0, epsilon, generations[index]) as u64;
            u64::from(deltas[0])
        });
        // Replay only the deterministic preparation outside timing to audit
        // written-line support. This is not a PMU/cache-coherence observation.
        let mut verified_stores = 0_u64;
        for i in 0..cfg.ops {
            let (index, deltas) = group_request(i, cfg);
            for j in 0..6 {
                expected[index][j + 3] ^= deltas[j];
            }
            let q0 = group::corrections(deltas);
            let epsilon = if fused {
                group::fused_weighted(&deltas)
            } else if weighted {
                optimizer.weighted(&q0, 1, |_| 3)
            } else {
                optimizer.word_mode(&q0)
            };
            let support = optimizer.support(&q0, epsilon, 1, |_| 3);
            verified_stores += support.stores as u64;
            written_line_sum += support.lines as u64;
        }
        assert_eq!(atomic_stores, verified_stores);
        for (actual, wanted) in groups.iter().zip(&expected) {
            for (row, &value) in wanted.iter().enumerate() {
                assert_eq!(actual.read(row), value);
            }
        }
    }
    result.semantics = "fixed six-leaf atomic XOR group updates; 50% structured/50% independently generated deltas; actual address classes at modeled 64B; alpha=1 beta=3 are uncalibrated model weights; one worker; no engine claim";
    result.metrics.extend([
        ("encoded_state_bytes", storage as u64),
        ("visible_rows", (cfg.n * 9) as u64),
        ("source_seqcst_stores", atomic_stores),
        ("source_atomic_store_bytes", atomic_stores * 8),
        ("replayed_written_64b_line_support_sum", written_line_sum),
        ("model_store_weight", 1),
        ("model_line_weight", 3),
        ("source_kernel_hot_path_allocations", 0),
    ]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_controls_and_parallel_roles_agree() {
        let mut cfg = crate::Config {
            n: 9,
            ops: 128,
            sample_every: 1,
            ..Default::default()
        };
        for family in [
            ["seal-read", "direct-atomic-read", "row-lock-read"],
            ["seal-replace", "direct-atomic-replace", "row-lock-replace"],
            ["group-gauge-word", "group-gauge-line", "group-lock"],
            ["group-gauge-line", "group-gauge-fused", "group-lock"],
        ] {
            let sums: Vec<_> = family.iter().map(|case| run(case, &cfg).checksum).collect();
            assert!(sums.iter().all(|x| *x == sums[0]));
        }
        cfg.threads = 3;
        for family in [
            ["seal-read", "direct-atomic-read", "row-lock-read"],
            [
                "seal-one-writer-readers",
                "direct-one-writer-readers",
                "lock-one-writer-readers",
            ],
        ] {
            let results: Vec<_> = family.iter().map(|case| run(case, &cfg)).collect();
            assert!(
                results
                    .iter()
                    .all(|r| r.checksum == results[0].checksum && r.operations == 384)
            );
            if family[0].contains("writer") {
                assert!(results.iter().all(|r| r.samples_ns.len() == 256));
                assert!(
                    results
                        .iter()
                        .all(|r| r.metrics.contains(&("writer_sample_count", 128)))
                );
            } else {
                assert!(results.iter().all(|r| r.samples_ns.len() == 384));
            }
        }
    }
}
