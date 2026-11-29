// Derived from Issue #26 fixed SHA 9ab062fb5cf074a67ec35a49772ce7c636f48e9d.
// Original scanner retained as a control; decoder, line policy and compiled policy are explicit variants.
//! Sequential fixed-capacity prototype of a certified rank family.
//! Rust 1.100.0, Edition 2024, standard library only. No unsafe or Clone(V).
#![forbid(unsafe_code)]

use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
};

include!("family.rs");

#[path = "compiled_tables.rs"]
mod compiled_tables;

pub(super) struct Entry<V> {
    pub(super) residue: u64,
    pub(super) value: V,
}

#[repr(C)]
pub(super) struct Block<
    V,
    const DIRECT: bool,
    const LINE: bool = false,
    const COMPILED: bool = false,
> {
    pub(super) cells: [Option<Entry<V>>; 4],
}

#[derive(Clone, Copy, Default)]
pub(super) struct Work {
    pub(super) survivors: usize,
    pub(super) transfers: usize,
    pub(super) line_envelopes: usize,
    pub(super) controller_fallbacks: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    // -1 = empty; 0..3 = old source; 4 = the inserted record.
    source_at: [i8; 4],
    survivors: usize,
    line_envelope: usize,
    controller_fallback: bool,
}

impl<V, const DIRECT: bool, const LINE: bool, const COMPILED: bool>
    Block<V, DIRECT, LINE, COMPILED>
{
    pub(super) fn empty() -> Self {
        Self {
            cells: std::array::from_fn(|_| None),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.cells.iter().filter(|c| c.is_some()).count()
    }

    pub(super) fn rank(keys: &[Option<(u64, u8)>; 4], q: u64) -> i8 {
        let mut rank = 0;
        for (j, key) in keys.iter().enumerate() {
            if let Some((other, _)) = key
                && *other < q
                && !keys[..j].iter().flatten().any(|(x, _)| x == other)
            {
                rank += 1;
            }
        }
        rank
    }

    pub(super) fn keys_scan(&self) -> [Option<(u64, u8)>; 4] {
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

    pub(super) fn keys(&self) -> [Option<(u64, u8)>; 4] {
        if !DIRECT {
            return self.keys_scan();
        }
        let residues = std::array::from_fn(|i| self.cells[i].as_ref().map(|r| (r.residue, 0)));
        let mut code = 0_usize;
        let mut factor = 1;
        for cell in &residues {
            code += factor * cell.map_or(0, |(q, _)| Self::rank(&residues, q) as usize + 1);
            factor *= 5;
        }
        let home = DIRECT_TABLE[code];
        assert!(
            home & 0x80 != 0,
            "visible state is outside the certified family"
        );
        std::array::from_fn(|i| residues[i].map(|(q, _)| (q, (home >> i) & 1)))
    }

    // Conservative full-cell address-line envelope. This is NOT a count of
    // actual generated stores, cache misses, RFOs, or ownership transfers.
    fn line_envelope(&self, source_at: &[i8; 4], delete: Option<usize>) -> usize {
        let mut touched = 0_u8;
        if let Some(i) = delete {
            touched |= 1 << i;
        }
        for (dst, &src) in source_at.iter().enumerate() {
            if src == 4 {
                touched |= 1 << dst;
            } else if src >= 0 && src as usize != dst {
                touched |= (1 << dst) | (1 << src);
            }
        }
        let base = self.cells.as_ptr() as usize;
        let stride = size_of::<Option<Entry<V>>>();
        let mut last = None;
        let mut total = 0;
        for i in 0..4 {
            if touched & (1 << i) == 0 {
                continue;
            }
            let start = (base + i * stride) / 64;
            let end = (base + (i + 1) * stride - 1) / 64;
            let first = last.map_or(start, |old: usize| start.max(old + 1));
            if first <= end {
                total += end - first + 1;
            }
            last = Some(end);
        }
        total
    }

    pub(super) fn compiled_geometry() -> Option<&'static [u8; 536]> {
        if align_of::<Option<Entry<V>>>() != 8 {
            return None;
        }
        match size_of::<Option<Entry<V>>>() {
            32 => Some(&compiled_tables::PHASE_32),
            40 => Some(&compiled_tables::PHASE_40),
            88 => Some(&compiled_tables::PHASE_88),
            280 => Some(&compiled_tables::PHASE_280),
            _ => None,
        }
    }

    fn plan_compiled(
        &self,
        insert: Option<(u64, u8)>,
        delete: Option<usize>,
        phases: &[u8; 536],
    ) -> Plan {
        assert!(LINE && DIRECT);
        let residues: [Option<(u64, u8)>; 4] =
            std::array::from_fn(|i| self.cells[i].as_ref().map(|record| (record.residue, 0)));
        let mut visible = 0_usize;
        let mut factor = 1;
        for cell in &residues {
            visible += factor * cell.map_or(0, |(q, _)| Self::rank(&residues, q) as usize + 1);
            factor *= 5;
        }
        let state = compiled_tables::STATE_ID[visible] as usize;
        assert!(state < 79, "visible state outside the certified family");
        let letter = if let Some((q, h)) = insert {
            assert!(delete.is_none() && h < 2);
            let below = Self::rank(&residues, q) as usize;
            let equal = residues.iter().flatten().any(|(old, _)| *old == q);
            2 * (2 * below + usize::from(equal)) + h as usize
        } else {
            18 + delete.expect("changing request required")
        };
        let request = compiled_tables::ROUTE[state * 22 + letter] as usize;
        assert!(
            request < 536,
            "outer exact-key API must handle nonchanging requests"
        );
        let phase = (self.cells.as_ptr() as usize & 63) / 8;
        let choice = (phases[request] >> phase) & 1;
        let pair = compiled_tables::ACTION_PAIRS[request];
        let command = (pair >> (16 * choice)) as u16;
        let kind = command & 7;
        let count = ((command >> 3) & 3) as usize;
        let slot = ((command >> 5) & 3) as usize;
        assert_eq!(kind, if insert.is_some() { 1 } else { 2 });
        assert!(count <= 2);
        let mut source_at =
            std::array::from_fn(|i| if residues[i].is_some() { i as i8 } else { -1 });
        if let Some(deleted) = delete {
            assert_eq!(slot, deleted);
            source_at[deleted] = -1;
        }
        for step in 0..count {
            let src = ((command >> (9 + 4 * step)) & 3) as usize;
            let dst = ((command >> (7 + 4 * step)) & 3) as usize;
            assert!(source_at[src] >= 0 && source_at[dst] < 0);
            source_at[dst] = source_at[src];
            source_at[src] = -1;
        }
        if insert.is_some() {
            assert!(source_at[slot] < 0);
            source_at[slot] = 4;
        }
        Plan {
            source_at,
            survivors: count,
            line_envelope: self.line_envelope(&source_at, delete),
            controller_fallback: false,
        }
    }

    pub(super) fn plan(&self, insert: Option<(u64, u8)>, delete: Option<usize>) -> Plan {
        if COMPILED {
            assert!(LINE && DIRECT);
            if let Some(phases) = Self::compiled_geometry() {
                self.plan_compiled(insert, delete, phases)
            } else {
                let mut plan = self.plan_enumerated(insert, delete);
                plan.controller_fallback = true;
                plan
            }
        } else {
            self.plan_enumerated(insert, delete)
        }
    }

    fn plan_enumerated(&self, insert: Option<(u64, u8)>, delete: Option<usize>) -> Plan {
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
                line_envelope: if LINE {
                    self.line_envelope(&source_at, delete)
                } else {
                    0
                },
                controller_fallback: false,
            };
            if best.as_ref().is_none_or(|(old_exact, old_plan)| {
                (plan.line_envelope, plan.survivors, exact)
                    < (old_plan.line_envelope, old_plan.survivors, *old_exact)
            }) {
                best = Some((exact, plan));
            }
        }
        let mut chosen = best.expect("certified closure produced no successor").1;
        if !LINE {
            chosen.line_envelope = self.line_envelope(&chosen.source_at, delete);
        }
        chosen
    }

    pub(super) fn apply(&mut self, plan: Plan, mut inserted: Option<Entry<V>>) -> Work {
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
            line_envelopes: plan.line_envelope,
            controller_fallbacks: usize::from(plan.controller_fallback),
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

// Benchmark container only: every block has the same actual cells phase zero.
// The generic Block above retains its original alignment and all eight phases.
// Padding is included in table footprint metrics, never hidden as metadata-free.
#[repr(C, align(64))]
pub(super) struct Aligned<T>(pub(super) T);

impl<T> Deref for Aligned<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Aligned<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

pub(super) struct Table<
    V,
    const DIRECT: bool,
    const LINE: bool = false,
    const COMPILED: bool = false,
> {
    pub(super) blocks: Vec<Aligned<Block<V, DIRECT, LINE, COMPILED>>>,
}

impl<V, const DIRECT: bool, const LINE: bool, const COMPILED: bool>
    Table<V, DIRECT, LINE, COMPILED>
{
    pub(super) fn new(blocks: usize) -> Self {
        Self {
            blocks: (0..blocks).map(|_| Aligned(Block::empty())).collect(),
        }
    }

    pub(super) fn locate(&self, key: (u64, u8)) -> Option<(usize, usize)> {
        assert!(key.1 < 2);
        self.blocks.iter().enumerate().find_map(|(b, block)| {
            block
                .keys()
                .iter()
                .position(|k| *k == Some(key))
                .map(|i| (b, i))
        })
    }

    pub(super) fn get(&self, key: (u64, u8)) -> Option<&V> {
        self.locate(key)
            .map(|(b, i)| &self.blocks[b].cells[i].as_ref().unwrap().value)
    }

    pub(super) fn put(&mut self, key: (u64, u8), value: V) -> Result<(Option<V>, Work), V> {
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

    pub(super) fn remove(&mut self, key: (u64, u8)) -> (Option<V>, Work) {
        let Some((b, i)) = self.locate(key) else {
            return (None, Work::default());
        };
        let block = &mut self.blocks[b];
        let plan = block.plan(None, Some(i));
        let old = block.cells[i].take().unwrap().value;
        let work = block.apply(plan, None);
        (Some(old), work)
    }

    pub(super) fn snapshot(&self) -> BTreeMap<(u64, u8), &V> {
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

// Lossless compiled decoder: 5 symbols (vacancy + four ranks), four slots.
// Generated at compile time from exactly the accepted 79-state family.
const fn decoder_table() -> [u8; 625] {
    let mut out = [0_u8; 625];
    let mut row = 0;
    while row < FAMILY.len() {
        let mut code = 0_usize;
        let mut factor = 1;
        let mut home = 0x80_u8;
        let mut i = 0;
        while i < 4 {
            let x = FAMILY[row][i];
            if x >= 0 {
                code += (x as usize / 2 + 1) * factor;
                home |= ((x & 1) as u8) << i;
            }
            factor *= 5;
            i += 1;
        }
        assert!(out[code] == 0);
        out[code] = home;
        row += 1;
    }
    out
}
static DIRECT_TABLE: [u8; 625] = decoder_table();

#[cfg(test)]
pub(super) fn verify_direct() -> usize {
    let mut count = 0;
    for state in FAMILY {
        let block: Block<u64, true> = Block {
            cells: std::array::from_fn(|i| {
                let x = state[i];
                (x >= 0).then(|| Entry {
                    residue: (x / 2) as u64 * 1_000_003,
                    value: i as u64,
                })
            }),
        };
        assert_eq!(block.keys(), block.keys_scan());
        count += 1;
    }
    count
}

#[cfg(test)]
pub(super) fn verify_all_line_transitions() -> usize {
    struct Token(u64); // No Clone/Copy; different exact homes have different values.
    let mut checked = 0;
    let mut states = 0;
    for code in 0..9_usize.pow(4) {
        let mut rem = code;
        let before: [i8; 4] = std::array::from_fn(|_| {
            let value = (rem % 9) as i8 - 1;
            rem /= 9;
            value
        });
        if (0..4).any(|i| before[i] >= 0 && before[..i].contains(&before[i])) {
            continue;
        }
        let residues: [Option<(u64, u8)>; 4] =
            std::array::from_fn(|i| (before[i] >= 0).then(|| ((before[i] / 2) as u64, 0)));
        let normalized = std::array::from_fn(|i| {
            if before[i] < 0 {
                -1
            } else {
                2 * Block::<Token, true, true>::rank(&residues, (before[i] / 2) as u64)
                    + (before[i] & 1)
            }
        });
        if !FAMILY.contains(&normalized) {
            continue;
        }
        states += 1;
        for key in 0..8_i8 {
            let deleting = before.contains(&key);
            if !deleting && !before.contains(&-1) {
                continue;
            }
            let mut block: Block<Token, true, true> = Block {
                cells: std::array::from_fn(|i| {
                    (before[i] >= 0).then(|| Entry {
                        residue: (before[i] / 2) as u64,
                        value: Token(before[i] as u64),
                    })
                }),
            };
            let work = if deleting {
                let index = before.iter().position(|x| *x == key).unwrap();
                let plan = block.plan(None, Some(index));
                assert_eq!(block.cells[index].take().unwrap().value.0, key as u64);
                block.apply(plan, None)
            } else {
                let plan = block.plan(Some(((key / 2) as u64, (key & 1) as u8)), None);
                block.apply(
                    plan,
                    Some(Entry {
                        residue: (key / 2) as u64,
                        value: Token(key as u64),
                    }),
                )
            };
            assert!(work.transfers <= 2);
            let decoded = block.keys();
            for (i, decoded_key) in decoded.iter().enumerate() {
                if let Some((q, h)) = decoded_key {
                    let identity = 2 * q + *h as u64;
                    assert_eq!(block.cells[i].as_ref().unwrap().value.0, identity);
                    assert!(before.contains(&(identity as i8)) || identity == key as u64);
                    assert!(!deleting || identity != key as u64);
                }
            }
            assert_eq!(
                decoded.iter().flatten().count(),
                before.iter().filter(|x| **x >= 0).count() + usize::from(!deleting)
                    - usize::from(deleting)
            );
            checked += 1;
        }
    }
    assert_eq!(states, 273);
    checked
}

pub(super) fn compiled_array_bytes() -> (usize, usize, usize) {
    (
        compiled_tables::COMMON_ARRAY_BYTES,
        compiled_tables::GEOMETRY_ARRAY_BYTES,
        compiled_tables::ALL_ARRAY_BYTES,
    )
}

#[cfg(test)]
fn verify_compiled_phase<V: super::Payload, const PAD: usize>() -> usize {
    // The complete fixture, not the record, is aligned. Padding fixes the actual
    // cells address modulo 64 without unsafe or assumptions about stack phase.
    #[repr(C, align(64))]
    struct Fixture<V, const PAD: usize> {
        pad: [u64; PAD],
        block: Block<V, true, true, true>,
    }
    assert!(Block::<V, true, true, true>::compiled_geometry().is_some());
    let payload = V::INLINE_BYTES.unwrap_or(17);
    let lifts = [[0, 1, 2, 3], [0, 1, u64::MAX - 1, u64::MAX]];
    let mut checked = 0;
    let mut states = 0;
    for code in 0..9_usize.pow(4) {
        let mut rem = code;
        let before: [i8; 4] = std::array::from_fn(|_| {
            let value = (rem % 9) as i8 - 1;
            rem /= 9;
            value
        });
        if (0..4).any(|i| before[i] >= 0 && before[..i].contains(&before[i])) {
            continue;
        }
        let residues: [Option<(u64, u8)>; 4] =
            std::array::from_fn(|i| (before[i] >= 0).then(|| ((before[i] / 2) as u64, 0)));
        let normalized = std::array::from_fn(|i| {
            if before[i] < 0 {
                -1
            } else {
                2 * Block::<V, true, true, true>::rank(&residues, (before[i] / 2) as u64)
                    + (before[i] & 1)
            }
        });
        if !FAMILY.contains(&normalized) {
            continue;
        }
        states += 1;
        for key in 0..8_i8 {
            let deleting = before.contains(&key);
            if !deleting && !before.contains(&-1) {
                continue;
            }
            for lift in lifts {
                let mut fixture = Fixture::<V, PAD> {
                    pad: [0; PAD],
                    block: Block {
                        cells: std::array::from_fn(|i| {
                            (before[i] >= 0).then(|| Entry {
                                residue: lift[(before[i] / 2) as usize],
                                value: V::create(before[i] as u64, payload),
                            })
                        }),
                    },
                };
                let block = &mut fixture.block;
                assert_eq!(block.cells.as_ptr() as usize % 64, PAD * 8);
                let request_key = (lift[(key / 2) as usize], (key & 1) as u8);
                let delete = deleting.then(|| before.iter().position(|x| *x == key).unwrap());
                let insert = (!deleting).then_some(request_key);
                // Both optimizers inspect the very same address and state.
                let enumerated = block.plan_enumerated(insert, delete);
                let compiled = block.plan(insert, delete);
                assert_eq!(compiled, enumerated);
                let incoming = if let Some(slot) = delete {
                    assert_eq!(
                        block.cells[slot].take().unwrap().value.identity(),
                        key as u64
                    );
                    None
                } else {
                    Some(Entry {
                        residue: request_key.0,
                        value: V::create(key as u64, payload),
                    })
                };
                let work = block.apply(compiled, incoming);
                assert!(work.transfers <= 2);
                assert_eq!(work.controller_fallbacks, 0);
                let decoded = block.keys();
                for (slot, exact) in decoded.iter().enumerate() {
                    if let Some((q, h)) = exact {
                        let rank = lift.iter().position(|value| value == q).unwrap();
                        let identity = (2 * rank + *h as usize) as i8;
                        let value = &block.cells[slot].as_ref().unwrap().value;
                        assert_eq!(value.identity(), identity as u64);
                        value.verify_payload();
                        assert!(before.contains(&identity) || identity == key);
                        assert!(!deleting || identity != key);
                    }
                }
                assert_eq!(
                    decoded.iter().flatten().count(),
                    before.iter().filter(|x| **x >= 0).count() + usize::from(!deleting)
                        - usize::from(deleting)
                );
                checked += 1;
            }
        }
    }
    assert_eq!(states, 273);
    assert_eq!(checked, 2 * 1704);
    checked
}

#[cfg(test)]
pub(super) fn verify_compiled_geometry<V: super::Payload>() -> usize {
    verify_compiled_phase::<V, 0>()
        + verify_compiled_phase::<V, 1>()
        + verify_compiled_phase::<V, 2>()
        + verify_compiled_phase::<V, 3>()
        + verify_compiled_phase::<V, 4>()
        + verify_compiled_phase::<V, 5>()
        + verify_compiled_phase::<V, 6>()
        + verify_compiled_phase::<V, 7>()
}
