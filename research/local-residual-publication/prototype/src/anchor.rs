//! Finite SC publication using the final path edge as its own commit witness.
//! This module has no shared publication counter or allocated phase records.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use crate::{Order, parent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub base: u16,
    pub delta: u16,
    pub generation: u16,
    pub anchor: u16,
}

impl Word {
    pub fn pack(self) -> u64 {
        u64::from(self.base)
            | (u64::from(self.delta) << 16)
            | (u64::from(self.generation) << 32)
            | (u64::from(self.anchor) << 48)
    }

    pub fn unpack(word: u64) -> Self {
        Self {
            base: word as u16,
            delta: (word >> 16) as u16,
            generation: (word >> 32) as u16,
            anchor: (word >> 48) as u16,
        }
    }
}

fn incident(n: usize, vertex: usize) -> ([usize; 3], usize) {
    assert!(vertex < n);
    let mut edges = [0; 3];
    let mut len = 0;
    if vertex > 0 {
        edges[len] = vertex - 1;
        len += 1;
    }
    let (first, count) = if vertex == 0 {
        (1, 3)
    } else {
        (2 * vertex + 2, 2)
    };
    for child in first..(first + count).min(n) {
        edges[len] = child - 1;
        len += 1;
    }
    (edges, len)
}

struct Shared<const SUM: u16> {
    edges: Box<[AtomicU64]>,
}

pub struct Writer<const SUM: u16> {
    shared: Arc<Shared<SUM>>,
    generation: u16,
    pending: bool,
}

pub struct Reader<const SUM: u16> {
    shared: Arc<Shared<SUM>>,
}

impl<const SUM: u16> Clone for Reader<SUM> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

pub fn new<const SUM: u16>(labels: &[u16]) -> (Writer<SUM>, Reader<SUM>) {
    assert!(!labels.is_empty());
    assert!(labels.len() <= 65_536);
    assert_eq!(labels.iter().fold(0, |sum, &label| sum ^ label), SUM);
    let mut values = labels[1..].to_vec();
    for v in (1..labels.len()).rev() {
        let p = parent(v);
        if p != 0 {
            values[p - 1] ^= values[v - 1];
        }
    }
    let shared = Arc::new(Shared {
        edges: values
            .into_iter()
            .map(|base| {
                AtomicU64::new(
                    Word {
                        base,
                        delta: 0,
                        generation: 0,
                        anchor: 0,
                    }
                    .pack(),
                )
            })
            .collect(),
    });
    (
        Writer {
            shared: Arc::clone(&shared),
            generation: 0,
            pending: false,
        },
        Reader { shared },
    )
}

/// Add one unqueried balancing root. Visible positions are 1..=visible.len().
/// This is fixed-capacity scalar replacement, not an arbitrary-key dictionary.
pub fn new_balanced(visible: &[u16]) -> (Writer<0>, Reader<0>) {
    let mut labels = Vec::with_capacity(visible.len() + 1);
    labels.push(visible.iter().fold(0, |sum, &value| sum ^ value));
    labels.extend_from_slice(visible);
    new::<0>(&labels)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteCost {
    pub operand_loads: usize,
    pub edge_update_loads: usize,
    pub precommit_stores: usize,
    /// A real data-edge installation; it is also the commit event.
    pub anchor_commit_stores: usize,
    pub settlement_stores: usize,
    pub route_preflight_steps: usize,
    pub path_initialized_words: usize,
    pub path_capacity_words: usize,
    pub rmw: usize,
    pub max_unreclaimed_descriptors: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadCost {
    /// First collection and validation of the incident edge words.
    pub raw_loads: usize,
    /// Additional direct reads when the discovered anchor is not incident.
    pub anchor_loads: usize,
    pub attempts: usize,
    pub retries: usize,
    pub rmw: usize,
    pub descriptor_loads: usize,
    pub hint_loads: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeginError {
    GenerationExhausted,
    UnfinishedRepair,
}

enum Route {
    TwoEnded {
        a: usize,
        b: usize,
    },
    Ordered {
        left: Vec<usize>,
        right: Vec<usize>,
        cursor: usize,
    },
}

impl Route {
    fn new(mut a: usize, mut b: usize, order: Order) -> Self {
        if order == Order::TwoEnded {
            return Self::TwoEnded { a, b };
        }
        let (mut left, mut right) = (Vec::new(), Vec::new());
        while a != b {
            if a > b {
                left.push(a - 1);
                a = parent(a);
            } else {
                right.push(b - 1);
                b = parent(b);
            }
        }
        Self::Ordered {
            left,
            right,
            cursor: 0,
        }
    }

    fn next(&mut self) -> Option<usize> {
        match self {
            Self::TwoEnded { a, b } => {
                if a == b {
                    return None;
                }
                let v = if a > b { a } else { b };
                let edge = *v - 1;
                *v = parent(*v);
                Some(edge)
            }
            Self::Ordered {
                left,
                right,
                cursor,
            } => {
                let edge = if *cursor < left.len() {
                    Some(left[*cursor])
                } else if *cursor < left.len() + right.len() {
                    Some(right[right.len() - 1 - (*cursor - left.len())])
                } else {
                    None
                };
                if edge.is_some() {
                    *cursor += 1;
                }
                edge
            }
        }
    }

    fn scratch(&self) -> (usize, usize) {
        match self {
            Self::TwoEnded { .. } => (0, 0),
            Self::Ordered { left, right, .. } => {
                (left.len() + right.len(), left.capacity() + right.capacity())
            }
        }
    }
}

/// A constant-scratch preflight identifies the edge incident to each endpoint.
fn endpoint_edges(s: usize, t: usize) -> (usize, usize, usize) {
    let (mut a, mut b) = (s, t);
    let (mut first, mut last, mut steps) = (0, 0, 0);
    while a != b {
        let v = if a > b { &mut a } else { &mut b };
        let child = *v;
        let p = parent(child);
        let edge = child - 1;
        if child == s || p == s {
            first = edge;
        }
        if child == t || p == t {
            last = edge;
        }
        *v = p;
        steps += 1;
    }
    (first, last, steps)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WritePhase {
    Install,
    Anchor,
    Settle,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub enum WriteStep {
    Install {
        edge: usize,
        word: u64,
    },
    CommitAnchor {
        edge: usize,
        word: u64,
        generation: u16,
    },
    Settle {
        edge: usize,
        word: u64,
    },
}

pub struct Repair<'a, const SUM: u16> {
    writer: &'a mut Writer<SUM>,
    route: Route,
    anchor: usize,
    opposite: usize,
    delta: u16,
    generation: u16,
    phase: WritePhase,
    cost: WriteCost,
}

impl<const SUM: u16> Writer<SUM> {
    fn committed_label(&self, vertex: usize) -> (u16, usize) {
        let (edges, len) = incident(self.shared.edges.len() + 1, vertex);
        let mut value = if vertex == 0 { SUM } else { 0 };
        for &edge in &edges[..len] {
            let word = Word::unpack(self.shared.edges[edge].load(SeqCst));
            value ^= word.base ^ word.delta;
        }
        (value, len)
    }

    pub fn begin(
        &mut self,
        s: usize,
        t: usize,
        order: Order,
    ) -> Result<Repair<'_, SUM>, BeginError> {
        if self.pending {
            return Err(BeginError::UnfinishedRepair);
        }
        let (x, qa) = self.committed_label(s);
        let (y, qb) = self.committed_label(t);
        let delta = x ^ y;
        let generation = if delta == 0 {
            self.generation
        } else {
            self.generation
                .checked_add(1)
                .ok_or(BeginError::GenerationExhausted)?
        };
        let (opposite, anchor, preflight) = if delta == 0 {
            (0, 0, 0)
        } else {
            endpoint_edges(s, t)
        };
        // All potentially allocating route construction precedes publication.
        let route = Route::new(s, if delta == 0 { s } else { t }, order);
        let (initialized, capacity) = route.scratch();
        self.pending = delta != 0;
        Ok(Repair {
            writer: self,
            route,
            anchor,
            opposite,
            delta,
            generation,
            phase: if delta == 0 {
                WritePhase::Done
            } else {
                WritePhase::Install
            },
            cost: WriteCost {
                operand_loads: qa + qb,
                route_preflight_steps: preflight,
                path_initialized_words: initialized,
                path_capacity_words: capacity,
                ..WriteCost::default()
            },
        })
    }

    pub fn swap(&mut self, s: usize, t: usize, order: Order) -> Result<WriteCost, BeginError> {
        let mut repair = self.begin(s, t, order)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }

    /// Replace a visible scalar, compensating at the unqueried root 0.
    /// A root query remains correct but is outside the zero-extra-load promise.
    pub fn begin_replace(
        &mut self,
        vertex: usize,
        next: u16,
    ) -> Result<Repair<'_, SUM>, BeginError> {
        assert!(vertex > 0, "root 0 is reserved by the balanced model");
        if self.pending {
            return Err(BeginError::UnfinishedRepair);
        }
        let (old, operand_loads) = self.committed_label(vertex);
        let delta = old ^ next;
        let generation = if delta == 0 {
            self.generation
        } else {
            self.generation
                .checked_add(1)
                .ok_or(BeginError::GenerationExhausted)?
        };
        let anchor = vertex - 1;
        self.pending = delta != 0;
        Ok(Repair {
            writer: self,
            route: Route::TwoEnded {
                a: parent(vertex),
                b: 0,
            },
            anchor,
            opposite: anchor,
            delta,
            generation,
            phase: if delta == 0 {
                WritePhase::Done
            } else {
                WritePhase::Install
            },
            cost: WriteCost {
                operand_loads,
                ..WriteCost::default()
            },
        })
    }

    pub fn replace(&mut self, vertex: usize, next: u16) -> Result<WriteCost, BeginError> {
        let mut repair = self.begin_replace(vertex, next)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }
}

impl<const SUM: u16> Repair<'_, SUM> {
    pub fn cost(&self) -> WriteCost {
        self.cost
    }

    fn install(&mut self, edge: usize) -> u64 {
        let old = Word::unpack(self.writer.shared.edges[edge].load(SeqCst));
        self.cost.edge_update_loads += 1;
        let word = Word {
            base: old.base ^ old.delta,
            delta: self.delta,
            generation: self.generation,
            anchor: self.anchor as u16,
        }
        .pack();
        self.writer.shared.edges[edge].store(word, SeqCst);
        word
    }

    pub fn step(&mut self) -> Option<WriteStep> {
        loop {
            match self.phase {
                WritePhase::Install => {
                    let Some(edge) = self.route.next() else {
                        self.phase = WritePhase::Anchor;
                        continue;
                    };
                    if edge == self.anchor {
                        continue;
                    }
                    let word = self.install(edge);
                    self.cost.precommit_stores += 1;
                    return Some(WriteStep::Install { edge, word });
                }
                WritePhase::Anchor => {
                    let word = self.install(self.anchor);
                    self.writer.generation = self.generation;
                    self.cost.anchor_commit_stores += 1;
                    self.phase = if self.anchor == self.opposite {
                        WritePhase::Done
                    } else {
                        WritePhase::Settle
                    };
                    return Some(WriteStep::CommitAnchor {
                        edge: self.anchor,
                        word,
                        generation: self.generation,
                    });
                }
                WritePhase::Settle => {
                    let edge = self.opposite;
                    let old = Word::unpack(self.writer.shared.edges[edge].load(SeqCst));
                    self.cost.edge_update_loads += 1;
                    let word = Word {
                        base: old.base ^ old.delta,
                        delta: 0,
                        ..old
                    }
                    .pack();
                    self.writer.shared.edges[edge].store(word, SeqCst);
                    self.cost.settlement_stores += 1;
                    self.phase = WritePhase::Done;
                    return Some(WriteStep::Settle { edge, word });
                }
                WritePhase::Done => {
                    self.writer.pending = false;
                    return None;
                }
            }
        }
    }
}

impl<const SUM: u16> Drop for Repair<'_, SUM> {
    fn drop(&mut self) {
        // Finish without allocating; an unfinished generation must not be reused.
        while self.step().is_some() {}
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub projected: u16,
    pub maximum: u16,
    pub residual: u16,
    pub anchor: u16,
    pub settled: bool,
}

impl Summary {
    pub fn word(word: Word) -> Self {
        Self {
            projected: word.base ^ word.delta,
            maximum: word.generation,
            residual: word.delta,
            anchor: word.anchor,
            settled: word.delta == 0,
        }
    }

    pub fn combine(self, other: Self) -> Self {
        let maximum = self.maximum.max(other.maximum);
        let mut result = Self {
            projected: self.projected ^ other.projected,
            maximum,
            ..Self::default()
        };
        if self.maximum >= other.maximum {
            result.residual ^= self.residual;
            result.settled |= self.settled;
            result.anchor = self.anchor;
        }
        if other.maximum >= self.maximum {
            result.residual ^= other.residual;
            result.settled |= other.settled;
            result.anchor = other.anchor;
        }
        result
    }
}

#[derive(Clone, Copy)]
enum ReadPhase {
    Collect,
    Combine,
    Anchor,
    Validate,
    Retry,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub enum ReadStep {
    Edge {
        edge: usize,
        word: u64,
        validation: bool,
    },
    Combined {
        summary: Summary,
        needs_anchor: bool,
        local_phase: Option<bool>,
    },
    Anchor {
        edge: usize,
        word: u64,
    },
    Retry,
    Complete {
        value: u16,
    },
}

pub struct ReadAttempt<'a, const SUM: u16> {
    reader: &'a Reader<SUM>,
    edges: [usize; 3],
    words: [u64; 3],
    len: usize,
    index: usize,
    affine: u16,
    summary: Summary,
    phase: ReadPhase,
    value: u16,
    matched: bool,
    cost: ReadCost,
}

impl<const SUM: u16> Reader<SUM> {
    pub fn len(&self) -> usize {
        self.shared.edges.len() + 1
    }
    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn start(&self, vertex: usize) -> ReadAttempt<'_, SUM> {
        let (edges, len) = incident(self.len(), vertex);
        ReadAttempt {
            reader: self,
            edges,
            words: [0; 3],
            len,
            index: 0,
            affine: if vertex == 0 { SUM } else { 0 },
            summary: Summary::default(),
            phase: ReadPhase::Collect,
            value: 0,
            matched: true,
            cost: ReadCost {
                attempts: 1,
                ..ReadCost::default()
            },
        }
    }

    pub fn read(&self, vertex: usize) -> (u16, ReadCost) {
        let mut read = self.start(vertex);
        loop {
            if let ReadStep::Complete { value } = read.step() {
                return (value, read.cost());
            }
        }
    }

    /// Caller must stop the writer to interpret this diagnostic snapshot.
    pub fn inspect_paused(&self) -> Vec<Word> {
        self.shared
            .edges
            .iter()
            .map(|edge| Word::unpack(edge.load(SeqCst)))
            .collect()
    }

    pub fn shared_scalar_bytes(&self) -> usize {
        self.shared.edges.len() * size_of::<AtomicU64>()
    }
}

impl<const SUM: u16> ReadAttempt<'_, SUM> {
    pub fn cost(&self) -> ReadCost {
        self.cost
    }

    pub fn step(&mut self) -> ReadStep {
        loop {
            match self.phase {
                ReadPhase::Collect => {
                    if self.index == self.len {
                        self.phase = ReadPhase::Combine;
                        continue;
                    }
                    let edge = self.edges[self.index];
                    let word = self.reader.shared.edges[edge].load(SeqCst);
                    self.words[self.index] = word;
                    self.index += 1;
                    self.cost.raw_loads += 1;
                    return ReadStep::Edge {
                        edge,
                        word,
                        validation: false,
                    };
                }
                ReadPhase::Combine => {
                    self.summary = Summary {
                        projected: self.affine,
                        ..Summary::default()
                    };
                    for &word in &self.words[..self.len] {
                        self.summary = self.summary.combine(Summary::word(Word::unpack(word)));
                    }
                    self.value = self.summary.projected;
                    let mut local_phase = None;
                    let mut needs_anchor = self.summary.residual != 0 && !self.summary.settled;
                    if needs_anchor {
                        for i in 0..self.len {
                            if self.edges[i] == usize::from(self.summary.anchor) {
                                let committed =
                                    Word::unpack(self.words[i]).generation >= self.summary.maximum;
                                local_phase = Some(committed);
                                if !committed {
                                    self.value ^= self.summary.residual;
                                }
                                needs_anchor = false;
                                break;
                            }
                        }
                    }
                    self.index = 0;
                    self.phase = if needs_anchor {
                        ReadPhase::Anchor
                    } else {
                        ReadPhase::Validate
                    };
                    return ReadStep::Combined {
                        summary: self.summary,
                        needs_anchor,
                        local_phase,
                    };
                }
                ReadPhase::Anchor => {
                    let edge = usize::from(self.summary.anchor);
                    let word = self.reader.shared.edges[edge].load(SeqCst);
                    self.cost.anchor_loads += 1;
                    if Word::unpack(word).generation < self.summary.maximum {
                        self.value ^= self.summary.residual;
                    }
                    self.phase = ReadPhase::Validate;
                    return ReadStep::Anchor { edge, word };
                }
                ReadPhase::Validate => {
                    if self.index == self.len {
                        self.phase = if self.matched {
                            ReadPhase::Done
                        } else {
                            ReadPhase::Retry
                        };
                        continue;
                    }
                    let edge = self.edges[self.index];
                    let word = self.reader.shared.edges[edge].load(SeqCst);
                    self.matched &= word == self.words[self.index];
                    self.index += 1;
                    self.cost.raw_loads += 1;
                    return ReadStep::Edge {
                        edge,
                        word,
                        validation: true,
                    };
                }
                ReadPhase::Retry => {
                    self.cost.retries += 1;
                    self.cost.attempts += 1;
                    self.index = 0;
                    self.matched = true;
                    self.phase = ReadPhase::Collect;
                    return ReadStep::Retry;
                }
                ReadPhase::Done => return ReadStep::Complete { value: self.value },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_split_store_and_quiescent_local_read() {
        for order in [Order::Ordered, Order::TwoEnded] {
            let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
            let mut expected = [1, 2, 4, 8, 15];
            for round in 0..4 {
                for s in 0..5 {
                    for t in 0..5 {
                        let mut repair = writer.begin(s, t, order).unwrap();
                        while let Some(step) = repair.step() {
                            if matches!(step, WriteStep::CommitAnchor { .. }) {
                                expected.swap(s, t);
                            }
                            for (v, &label) in expected.iter().enumerate() {
                                let (actual, cost) = reader.read(v);
                                assert_eq!(actual, label, "round={round} swap={s},{t} vertex={v}");
                                assert!(cost.raw_loads <= 6 && cost.anchor_loads <= 1);
                                assert_eq!(cost.retries + cost.rmw, 0);
                            }
                        }
                        let cost = repair.cost();
                        let length = cost.precommit_stores + cost.anchor_commit_stores;
                        assert_eq!(cost.settlement_stores, usize::from(length > 1));
                        if order == Order::TwoEnded {
                            assert_eq!(cost.path_capacity_words, 0);
                        }
                        for v in 0..5 {
                            assert_eq!(reader.read(v).1.anchor_loads, 0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn paused_reader_rejects_changed_words_across_repairs() {
        let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
        let mut read = reader.start(0);
        assert!(matches!(read.step(), ReadStep::Edge { .. }));
        for _ in 0..9 {
            writer.swap(2, 4, Order::TwoEnded).unwrap();
        }
        loop {
            if let ReadStep::Complete { value } = read.step() {
                assert_eq!(value, 1);
                assert_eq!(read.cost().retries, 1);
                break;
            }
        }
    }

    #[test]
    fn generation_exhaustion_and_single_vertex() {
        let (mut writer, reader) = new::<0>(&[1, 2, 3]);
        writer.generation = u16::MAX;
        let before = reader.inspect_paused();
        assert!(matches!(
            writer.begin(1, 2, Order::Ordered),
            Err(BeginError::GenerationExhausted)
        ));
        assert_eq!(reader.inspect_paused(), before);
        let (mut single, read) = new::<19>(&[19]);
        single.swap(0, 0, Order::TwoEnded).unwrap();
        let (value, cost) = read.read(0);
        assert_eq!(value, 19);
        assert_eq!(cost.raw_loads + cost.anchor_loads, 0);
    }

    #[test]
    fn balanced_replacement_has_no_settlement_and_at_most_one_visible_frontier() {
        let (mut writer, reader) = new_balanced(&[1, 2, 4, 8, 16, 32, 64, 128]);
        let mut expected = [1, 2, 4, 8, 16, 32, 64, 128];
        for next in [0, 7, 19, 257, 65_535] {
            for vertex in 1..=expected.len() {
                let old = expected[vertex - 1];
                let mut depth = 0;
                let mut cursor = vertex;
                while cursor != 0 {
                    depth += 1;
                    cursor = parent(cursor);
                }
                let mut repair = writer.begin_replace(vertex, next).unwrap();
                while let Some(step) = repair.step() {
                    if matches!(step, WriteStep::CommitAnchor { .. }) {
                        expected[vertex - 1] = next;
                    }
                    let mut remote = 0;
                    for (index, &value) in expected.iter().enumerate() {
                        let (actual, cost) = reader.read(index + 1);
                        assert_eq!(actual, value);
                        remote += usize::from(cost.anchor_loads != 0);
                    }
                    assert!(remote <= 1);
                }
                let cost = repair.cost();
                assert_eq!(
                    cost.precommit_stores + cost.anchor_commit_stores,
                    if old == next { 0 } else { depth }
                );
                assert_eq!(
                    cost.settlement_stores + cost.route_preflight_steps + cost.path_capacity_words,
                    0
                );
                for v in 1..=expected.len() {
                    assert_eq!(reader.read(v).1.anchor_loads, 0);
                }
            }
        }
    }

    #[test]
    fn paused_visible_reader_crosses_replacements() {
        let (mut writer, reader) = new_balanced(&[1, 2, 4, 8]);
        let mut read = reader.start(1);
        read.step();
        writer.replace(4, 99).unwrap();
        writer.replace(1, 51).unwrap();
        writer.replace(2, 0).unwrap();
        loop {
            if let ReadStep::Complete { value } = read.step() {
                assert_eq!(value, 51);
                assert!(read.cost().retries > 0);
                break;
            }
        }
    }
}
