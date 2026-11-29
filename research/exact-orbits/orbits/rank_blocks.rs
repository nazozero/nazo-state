//! Sequential fixed-capacity prototype of a certified rank family.
//! Rust 1.100.0, Edition 2024, standard library only. No unsafe or Clone(V).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{self, BufRead};

include!("rank_two_family.rs");

struct Entry<V> {
    residue: u64,
    value: V,
}

struct Block<V> {
    cells: [Option<Entry<V>>; 4],
}

#[derive(Clone, Copy, Default)]
struct Work {
    survivors: usize,
    transfers: usize,
}

struct Plan {
    // -1 = empty; 0..3 = old source; 4 = the inserted record.
    source_at: [i8; 4],
    survivors: usize,
}

impl<V> Block<V> {
    fn empty() -> Self {
        Self {
            cells: std::array::from_fn(|_| None),
        }
    }

    fn len(&self) -> usize {
        self.cells.iter().filter(|c| c.is_some()).count()
    }

    fn rank(keys: &[Option<(u64, u8)>; 4], q: u64) -> i8 {
        let mut rank = 0;
        for (j, key) in keys.iter().enumerate() {
            if let Some((other, _)) = key {
                if *other < q && !keys[..j].iter().flatten().any(|(x, _)| x == other) {
                    rank += 1;
                }
            }
        }
        rank
    }

    fn keys(&self) -> [Option<(u64, u8)>; 4] {
        // Home zero here is a temporary placeholder, not stored metadata.
        let residues = std::array::from_fn(|i| self.cells[i].as_ref().map(|r| (r.residue, 0)));
        let visible: [i8; 4] =
            std::array::from_fn(|i| residues[i].map_or(-1, |(q, _)| Self::rank(&residues, q)));
        let exact = FAMILY
            .iter()
            .find(|s| (0..4).all(|i| (if s[i] < 0 { -1 } else { s[i] / 2 }) == visible[i]))
            .expect("visible state is outside the certified family");
        std::array::from_fn(|i| {
            self.cells[i]
                .as_ref()
                .map(|r| (r.residue, (exact[i] & 1) as u8))
        })
    }

    fn plan(&self, insert: Option<(u64, u8)>, delete: Option<usize>) -> Plan {
        let old = self.keys();
        let mut target = old;
        if let Some(i) = delete {
            target[i] = None;
        }
        if let Some(key) = insert {
            assert!(!target.contains(&Some(key)));
            let i = target.iter().position(Option::is_none).unwrap();
            target[i] = Some(key);
        }
        let normalized = |key: (u64, u8)| 2 * Self::rank(&target, key.0) + key.1 as i8;
        let old_ids: [i8; 4] = std::array::from_fn(|i| {
            if Some(i) == delete {
                -1
            } else {
                old[i].map_or(-1, normalized)
            }
        });
        let inserted_id = insert.map(normalized);
        let required_mask = target
            .iter()
            .flatten()
            .fold(0_u16, |mask, key| mask | (1 << normalized(*key)));
        let mut best: Option<([i8; 4], Plan)> = None;
        for &exact in &FAMILY {
            let actual_mask = exact
                .iter()
                .filter(|x| **x >= 0)
                .fold(0_u16, |mask, x| mask | (1 << *x));
            if actual_mask != required_mask {
                continue;
            }
            let source_at: [i8; 4] = std::array::from_fn(|i| {
                if exact[i] < 0 {
                    -1
                } else if Some(exact[i]) == inserted_id {
                    4
                } else {
                    old_ids.iter().position(|x| *x == exact[i]).unwrap() as i8
                }
            });
            let mut changed = [(0_usize, 0_usize); 4];
            let mut n = 0;
            for (dst, src) in source_at.iter().enumerate() {
                if (0..4).contains(src) && usize::try_from(*src).unwrap() != dst {
                    changed[n] = (usize::try_from(*src).unwrap(), dst);
                    n += 1;
                }
            }
            let cycle = n == 2 && changed[0].0 == changed[1].1 && changed[1].0 == changed[0].1;
            if n > 2 || cycle {
                continue;
            }
            let plan = Plan {
                source_at,
                survivors: n,
            };
            if best.as_ref().is_none_or(|(old_exact, old_plan)| {
                (plan.survivors, exact) < (old_plan.survivors, *old_exact)
            }) {
                best = Some((exact, plan));
            }
        }
        best.expect("certified closure produced no successor").1
    }

    fn apply(&mut self, plan: Plan, mut inserted: Option<Entry<V>>) -> Work {
        let mut moves = [(0_usize, 0_usize); 2];
        let mut count = 0;
        for (dst, src) in plan.source_at.iter().enumerate() {
            if (0..4).contains(src) && usize::try_from(*src).unwrap() != dst {
                moves[count] = (usize::try_from(*src).unwrap(), dst);
                count += 1;
            }
        }
        let mut pending = [true; 2];
        let mut work = Work {
            survivors: plan.survivors,
            ..Work::default()
        };
        while work.transfers < count {
            let mut progress = false;
            for i in 0..count {
                let (src, dst) = moves[i];
                if pending[i] && self.cells[dst].is_none() {
                    assert!(self.cells[src].is_some());
                    self.cells[dst] = self.cells[src].take();
                    pending[i] = false;
                    work.transfers += 1;
                    progress = true;
                }
            }
            assert!(progress, "certificate admitted a movement cycle");
        }
        if let Some(dst) = plan.source_at.iter().position(|src| *src == 4) {
            assert!(self.cells[dst].is_none());
            self.cells[dst] = inserted.take();
            assert!(self.cells[dst].is_some());
        }
        assert!(inserted.is_none());
        self.keys();
        work
    }
}

struct Table<V> {
    blocks: Vec<Block<V>>,
}

impl<V> Table<V> {
    fn new(blocks: usize) -> Self {
        Self {
            blocks: (0..blocks).map(|_| Block::empty()).collect(),
        }
    }

    fn locate(&self, key: (u64, u8)) -> Option<(usize, usize)> {
        assert!(key.1 < 2);
        self.blocks.iter().enumerate().find_map(|(b, block)| {
            block
                .keys()
                .iter()
                .position(|k| *k == Some(key))
                .map(|i| (b, i))
        })
    }

    fn get(&self, key: (u64, u8)) -> Option<&V> {
        self.locate(key)
            .map(|(b, i)| &self.blocks[b].cells[i].as_ref().unwrap().value)
    }

    fn put(&mut self, key: (u64, u8), value: V) -> Result<(Option<V>, Work), V> {
        if let Some((b, i)) = self.locate(key) {
            let old =
                std::mem::replace(&mut self.blocks[b].cells[i].as_mut().unwrap().value, value);
            return Ok((Some(old), Work::default()));
        }
        let Some(b) = self.blocks.iter().position(|b| b.len() < 4) else {
            return Err(value);
        };
        let block = &mut self.blocks[b];
        let plan = block.plan(Some(key), None);
        let work = block.apply(
            plan,
            Some(Entry {
                residue: key.0,
                value,
            }),
        );
        Ok((None, work))
    }

    fn remove(&mut self, key: (u64, u8)) -> (Option<V>, Work) {
        let Some((b, i)) = self.locate(key) else {
            return (None, Work::default());
        };
        let block = &mut self.blocks[b];
        let plan = block.plan(None, Some(i));
        let old = block.cells[i].take().unwrap().value;
        let work = block.apply(plan, None);
        (Some(old), work)
    }

    fn snapshot(&self) -> BTreeMap<(u64, u8), &V> {
        let mut result = BTreeMap::new();
        for block in &self.blocks {
            for (i, key) in block.keys().iter().enumerate() {
                if let Some(key) = key {
                    assert!(
                        result
                            .insert(*key, &block.cells[i].as_ref().unwrap().value)
                            .is_none()
                    );
                }
            }
        }
        result
    }
}

// Deliberately neither Clone nor Copy.  The implementation only moves V or
// returns borrowed &V; serial is read solely by this outside test oracle.
struct Opaque {
    serial: u64,
}

fn render(block: &Block<Opaque>) -> String {
    block
        .cells
        .iter()
        .map(|c| {
            c.as_ref().map_or_else(
                || "_".to_owned(),
                |r| format!("{}:{}", r.residue, r.value.serial),
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn cases() {
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let a: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(a.len(), 5);
        let mut table = Table::new(1);
        for (i, token) in a[0].split(',').enumerate() {
            if token != "_" {
                let (q, v) = token.split_once(':').unwrap();
                table.blocks[0].cells[i] = Some(Entry {
                    residue: q.parse().unwrap(),
                    value: Opaque {
                        serial: v.parse().unwrap(),
                    },
                });
            }
        }
        table.snapshot();
        let key = (a[3].parse().unwrap(), a[2].parse().unwrap());
        let serial = a[4].parse().unwrap();
        let (status, old, work) = match a[1] {
            "P" => match table.put(key, Opaque { serial }) {
                Ok((old, work)) => ("ok", old.map(|v| v.serial), work),
                Err(value) => {
                    assert_eq!(value.serial, serial);
                    ("full", None, Work::default())
                }
            },
            "D" => {
                let (old, work) = table.remove(key);
                ("ok", old.map(|v| v.serial), work)
            }
            "Q" => ("ok", table.get(key).map(|v| v.serial), Work::default()),
            _ => panic!("unknown operation"),
        };
        let returned = old.map_or_else(|| "_".to_owned(), |v| v.to_string());
        println!(
            "{status} {returned} {} {} {} {}",
            work.survivors,
            work.transfers,
            0,
            render(&table.blocks[0])
        );
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--cases") {
        cases();
        return;
    }
    let mut rng = 0x26_2024_1100_u64;
    let mut checks = 0_u64;
    let mut requests = 0_u64;
    let mut max_survivors = 0;
    let mut max_transfers = 0;
    for b in [1, 2, 4, 16] {
        let mut table = Table::new(b);
        let mut oracle = BTreeMap::new();
        // Deliberately fill every slot first: concentration in one residue is
        // constrained only by exact key uniqueness, never by a hash partition.
        for q in 0..(2 * b) as u64 {
            for h in 0..2 {
                let serial = q * 2 + u64::from(h);
                let result = table.put((q, h), Opaque { serial });
                assert!(result.is_ok());
                oracle.insert((q, h), serial);
            }
        }
        assert_eq!(oracle.len(), 4 * b);
        for step in 0..20_000_u64 {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let key = ((rng >> 8) % (8 * b + 3) as u64, (rng & 1) as u8);
            let action = (rng >> 2) % 4;
            let work;
            match action {
                0 | 1 => {
                    let serial = 1_000_000 + step;
                    let expected = oracle.get(&key).copied();
                    let full = expected.is_none() && oracle.len() == 4 * b;
                    match table.put(key, Opaque { serial }) {
                        Ok((old, w)) => {
                            assert!(!full);
                            assert_eq!(old.map(|v| v.serial), expected);
                            oracle.insert(key, serial);
                            work = w;
                        }
                        Err(value) => {
                            assert!(full);
                            assert_eq!(value.serial, serial);
                            work = Work::default();
                        }
                    }
                }
                2 => {
                    let (old, w) = table.remove(key);
                    assert_eq!(old.map(|v| v.serial), oracle.remove(&key));
                    work = w;
                }
                _ => {
                    assert_eq!(table.get(key).map(|v| v.serial), oracle.get(&key).copied());
                    work = Work::default();
                }
            }
            let actual: BTreeMap<_, _> = table
                .snapshot()
                .iter()
                .map(|(k, v)| (*k, v.serial))
                .collect();
            assert_eq!(actual, oracle);
            checks += actual.len() as u64;
            requests += 1;
            max_survivors = max_survivors.max(work.survivors);
            max_transfers = max_transfers.max(work.transfers);
            assert!(work.survivors <= 2);
            assert!(work.transfers <= 2);
        }
    }
    println!(
        "{{\"status\":\"passed\",\"family_states\":{},\"vacancy_only\":{},\"blocks\":[1,2,4,16],\"requests\":{requests},\"value_checks\":{checks},\"max_survivors\":{max_survivors},\"max_transfers\":{max_transfers},\"non_clone_values\":true,\"fixed_capacity\":true}}",
        FAMILY.len(),
        VACANCY_ONLY
    );
}
