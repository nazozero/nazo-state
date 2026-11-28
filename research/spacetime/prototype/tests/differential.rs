//! Independent semantic oracle for the sequential components.
//!
//! The oracle has no expiration index: it stores all resident records in a
//! BTreeMap and discovers expiration by a complete scan. In particular, a
//! finite u64::MAX deadline is distinct from an absent deadline.

use std::collections::BTreeMap;

use spacetime_prototype::{
    FlatStore, GlobalFlatStore, HeapStore, Partition, ScanStore, StateStore, StoreConfig,
    TreeStore, cell_for,
};

#[derive(Clone, Copy, Debug)]
enum Op {
    Put(u64, u64, Option<u64>),
    Renew(u64, Option<u64>, u64),
    Remove(u64),
    Sweep(u64),
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Put,
    Renew(bool),
    Remove(Option<u64>),
    Sweep(usize),
}

#[derive(Default)]
struct Oracle(BTreeMap<u64, (u64, Option<u64>)>);

impl Oracle {
    fn get(&self, key: u64, at: u64) -> Option<u64> {
        let &(value, deadline) = self.0.get(&key)?;
        match deadline {
            Some(deadline) if at >= deadline => None,
            _ => Some(value),
        }
    }

    fn apply(&mut self, op: Op) -> Outcome {
        match op {
            Op::Put(key, value, deadline) => {
                self.0.insert(key, (value, deadline));
                Outcome::Put
            }
            Op::Renew(key, deadline, at) => {
                if self.get(key, at).is_some() {
                    self.0.get_mut(&key).expect("live resident").1 = deadline;
                    Outcome::Renew(true)
                } else {
                    Outcome::Renew(false)
                }
            }
            Op::Remove(key) => Outcome::Remove(self.0.remove(&key).map(|(value, _)| value)),
            Op::Sweep(at) => {
                let before = self.0.len();
                self.0.retain(|_, (_, deadline)| match *deadline {
                    Some(deadline) => deadline > at,
                    None => true,
                });
                Outcome::Sweep(before - self.0.len())
            }
        }
    }
}

struct Harness {
    config: StoreConfig,
    case: u64,
    step: usize,
    oracle: Oracle,
    stores: Vec<(&'static str, Box<dyn StateStore>)>,
}

impl Harness {
    fn new(config: StoreConfig, case: u64) -> Self {
        Self {
            config,
            case,
            step: 0,
            oracle: Oracle::default(),
            stores: vec![
                ("scan", Box::new(ScanStore::new(config))),
                ("flat", Box::new(FlatStore::new(config))),
                ("global_flat", Box::new(GlobalFlatStore::new(config))),
                ("tree", Box::new(TreeStore::new(config))),
                ("heap", Box::new(HeapStore::new(config))),
            ],
        }
    }

    fn apply(&mut self, op: Op) {
        self.step += 1;
        let expected = self.oracle.apply(op);
        for (name, store) in &mut self.stores {
            let actual = match op {
                Op::Put(key, value, deadline) => {
                    store.put(key, value, deadline);
                    Outcome::Put
                }
                Op::Renew(key, deadline, at) => Outcome::Renew(store.renew(key, deadline, at)),
                Op::Remove(key) => Outcome::Remove(store.remove(key)),
                Op::Sweep(at) => {
                    let stats = store.sweep(at);
                    assert!(
                        stats.examined >= stats.removed,
                        "{name}: removed unexamined records; config={:?}, case={}, step={}, op={op:?}, stats={stats:?}",
                        self.config,
                        self.case,
                        self.step,
                    );
                    Outcome::Sweep(stats.removed)
                }
            };
            assert_eq!(
                actual, expected,
                "{name}: config={:?}, case={}, step={}, op={op:?}",
                self.config, self.case, self.step,
            );
            assert_eq!(
                store.len(),
                self.oracle.0.len(),
                "{name}: resident count; config={:?}, case={}, step={}, op={op:?}",
                self.config,
                self.case,
                self.step,
            );
            assert_eq!(store.metrics().resident, self.oracle.0.len());
            assert_eq!(store.is_empty(), self.oracle.0.is_empty());
        }
    }

    fn verify(&self, keys: &[u64], times: &[u64]) {
        for (name, store) in &self.stores {
            for &at in times {
                for &key in keys {
                    assert_eq!(
                        store.get(key, at).copied(),
                        self.oracle.get(key, at),
                        "{name}: key={key}, at={at}, config={:?}, case={}, step={}",
                        self.config,
                        self.case,
                        self.step,
                    );
                }
            }
        }
    }

    fn reset_metrics(&mut self) {
        for (_, store) in &mut self.stores {
            store.reset_metrics();
            assert_eq!(store.len(), self.oracle.0.len());
            assert_eq!(store.metrics().resident, self.oracle.0.len());
        }
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn deadline(&mut self, now: u64) -> Option<u64> {
        match self.next() % 16 {
            0..=3 => None,
            4 => Some(now),
            5 => Some(now.saturating_sub(1)),
            6 => Some(0),
            7 => Some(u64::MAX),
            8 => Some(u64::MAX - 1),
            9 => Some(now.saturating_add(1)),
            10 => Some(now.saturating_add(2)),
            11 => Some(now.saturating_add(7)),
            12 => Some(now.saturating_add(1 << 20)),
            13 => Some(self.next()),
            14 => Some(self.next() % 1024),
            _ => Some(now.saturating_add(self.next() % 513)),
        }
    }
}

const PARTITIONS: [Partition; 3] = [
    Partition::Uniform,
    Partition::Concentrated,
    Partition::Colliding,
];

#[test]
fn exact_boundaries_renewal_and_replacement_do_not_resurrect_values() {
    for partition in PARTITIONS {
        let mut h = Harness::new(
            StoreConfig {
                cells: 16,
                partition,
            },
            0,
        );
        let keys = [0, 1, 2, 3, 4, u64::MAX];
        let times = [0, 1, 9, 10, 11, 99, 100, u64::MAX - 1, u64::MAX];
        let ops = [
            Op::Put(0, 100, Some(0)),
            Op::Put(1, 101, Some(u64::MAX)),
            Op::Put(2, 102, None),
            Op::Renew(0, None, 0), // Expired-but-resident is not renewable.
            Op::Renew(1, Some(u64::MAX), u64::MAX),
            Op::Put(3, 103, Some(100)),
            Op::Put(3, 104, Some(10)), // Expiry must not reveal value 103.
            Op::Put(4, 105, Some(10)),
            Op::Renew(4, Some(100), 9), // Old deadline must not remove 105.
            Op::Sweep(10),
            Op::Renew(4, Some(9), 10), // Successful live renewal to the past.
            Op::Remove(4),             // Remove returns an expired physical resident.
            Op::Put(4, 106, None),     // Same key, different incarnation.
            Op::Sweep(100),
            Op::Renew(2, Some(u64::MAX), u64::MAX - 1),
            Op::Sweep(u64::MAX), // Finite MAX expires; None remains.
            Op::Renew(4, Some(u64::MAX), u64::MAX),
            Op::Remove(4),
            Op::Put(u64::MAX, 107, None),
            Op::Sweep(u64::MAX),
        ];
        for op in ops {
            h.apply(op);
            h.verify(&keys, &times);
        }
        assert_eq!(h.oracle.0.len(), 1);
        assert_eq!(h.oracle.get(u64::MAX, u64::MAX), Some(107));
    }
}

#[test]
fn deterministic_mixed_workloads_match_the_scan_oracle() {
    const SEEDS: [u64; 4] = [0, 1, 0x5ace71, u64::MAX];
    const STEPS: usize = 1024;
    for partition in PARTITIONS {
        for cells in [1, 8, 64] {
            for seed in SEEDS {
                let mut rng = Random(seed);
                let mut keys: Vec<_> = (0..94).map(|_| rng.next()).collect();
                keys.extend([0, u64::MAX]);
                let mut h = Harness::new(StoreConfig { cells, partition }, seed);
                let mut now: u64 = if seed == u64::MAX { u64::MAX - 512 } else { 0 };
                for step in 0..STEPS {
                    let key = keys[rng.next() as usize % keys.len()];
                    let action = rng.next() % 16;
                    let mut swept = false;
                    match action {
                        0..=5 => {
                            let deadline = rng.deadline(now);
                            h.apply(Op::Put(key, rng.next(), deadline));
                        }
                        6..=9 => {
                            let deadline = rng.deadline(now);
                            h.apply(Op::Renew(key, deadline, now));
                        }
                        10 => h.apply(Op::Remove(key)),
                        11 => {
                            h.apply(Op::Sweep(now));
                            swept = true;
                        }
                        12 => {
                            let jump = match rng.next() % 4 {
                                0 => 0,
                                1 => 1,
                                2 => 73,
                                _ => 1 << 32,
                            };
                            now = now.saturating_add(jump);
                        }
                        13 => {
                            h.apply(Op::Remove(key));
                            h.apply(Op::Put(key, rng.next(), rng.deadline(now)));
                        }
                        14 => h.reset_metrics(),
                        _ => h.verify(&[key], &[rng.next(), now.saturating_sub(1)]),
                    }
                    if step == STEPS - 64 {
                        now = now.max(u64::MAX - 2);
                    }
                    h.verify(&[key], &[now, 0, u64::MAX]);
                    if swept || step % 32 == 0 {
                        h.verify(&keys, &[now, u64::MAX]);
                    }
                }
                h.apply(Op::Sweep(u64::MAX));
                h.verify(&keys, &[0, u64::MAX]);
                for key in keys {
                    h.apply(Op::Remove(key));
                }
                h.apply(Op::Sweep(u64::MAX));
                assert!(h.oracle.0.is_empty());
            }
        }
    }
}

#[test]
fn growth_partial_drain_and_key_reuse_preserve_values_and_residents() {
    const KEYS: usize = 512;
    let keys: Vec<_> = (0..KEYS)
        .map(|i| (i as u64).wrapping_mul(0xd6e8_feb8_6659_fd93))
        .collect();
    for partition in PARTITIONS {
        let mut h = Harness::new(
            StoreConfig {
                cells: 64,
                partition,
            },
            0x6a0d,
        );
        for round in 0..3_u64 {
            let now = round * 100;
            for (i, &key) in keys.iter().enumerate() {
                let deadline = if i % 11 == 0 {
                    None
                } else if i % 17 == 0 {
                    Some(u64::MAX)
                } else {
                    Some(now + (i % 7) as u64)
                };
                h.apply(Op::Put(key, (round << 32) | i as u64, deadline));
            }
            h.verify(&keys, &[now, now + 4, u64::MAX]);
            for i in (0..KEYS).step_by(3) {
                h.apply(Op::Remove(keys[i]));
                h.apply(Op::Put(keys[i], 0xfeed_0000 + i as u64, Some(now + 2)));
            }
            for i in (0..KEYS).step_by(5) {
                h.apply(Op::Renew(keys[i], None, now + 1));
            }
            h.apply(Op::Sweep(now + 4));
            h.verify(&keys, &[0, now + 4, u64::MAX]);
            h.reset_metrics();
            for i in 0..KEYS {
                // An odd multiplier permutes this power-of-two key domain.
                // Interior, root and final heap entries are removed in an
                // order unrelated to their deadline or insertion positions.
                h.apply(Op::Remove(keys[(i * 197) % KEYS]));
            }
            h.apply(Op::Sweep(u64::MAX));
            h.verify(&keys, &[0, u64::MAX]);
            assert!(h.oracle.0.is_empty());
        }
    }
}

fn check_prefix(config: StoreConfig, case: u64, keys: &[u64; 3], prefix: &[Op]) {
    let mut h = Harness::new(config, case);
    for &op in prefix {
        h.apply(op);
    }
    h.verify(keys, &[0, 1, 2, 3, u64::MAX]);
}

fn enumerate(
    config: StoreConfig,
    keys: &[u64; 3],
    alphabet: &[Op; 8],
    prefix: &mut Vec<Op>,
    case: u64,
    remaining: usize,
) -> usize {
    if remaining == 0 {
        return 0;
    }
    let mut checked = 0;
    for (index, &op) in alphabet.iter().enumerate() {
        prefix.push(op);
        let child_case = case * 9 + index as u64 + 1;
        check_prefix(config, child_case, keys, prefix);
        checked += 1 + enumerate(config, keys, alphabet, prefix, child_case, remaining - 1);
        prefix.pop();
    }
    checked
}

#[test]
fn exhaustive_short_histories_preserve_tree_bounds_and_heap_membership() {
    let uniform = StoreConfig {
        cells: 4,
        partition: Partition::Uniform,
    };
    // Force separate leaves in the uniform case. The same exact keys then
    // share a cell under both concentrated placement modes.
    let mut representatives = [None; 4];
    for key in 0..128 {
        representatives[cell_for(key, uniform)].get_or_insert(key);
    }
    let keys = [
        representatives[0].expect("representative for leaf zero"),
        representatives[1].expect("representative for leaf one"),
        representatives[3].expect("representative across root"),
    ];
    let [a, b, c] = keys;
    let alphabet = [
        Op::Put(a, 11, Some(1)),
        Op::Put(b, 22, Some(3)),
        Op::Put(c, 33, Some(u64::MAX)),
        Op::Renew(a, None, 0),
        Op::Renew(b, Some(0), 0),
        Op::Remove(b),
        Op::Sweep(1),
        Op::Sweep(u64::MAX),
    ];
    for partition in PARTITIONS {
        let config = StoreConfig {
            cells: 4,
            partition,
        };
        // 8 + 8^2 + ... + 8^5 = 37,448 complete histories per partition.
        let checked = enumerate(config, &keys, &alphabet, &mut Vec::new(), 0, 5);
        assert_eq!(checked, 37_448);
    }
}
