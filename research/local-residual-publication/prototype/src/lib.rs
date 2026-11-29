#![forbid(unsafe_code)]
//! Finite scalar research model. All shared memory operations are SeqCst.
//! No native mutation, dynamic membership, persistence or infinite counter reuse.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};

pub mod anchor;
pub mod seal;

/// One real atomic word, not an assumed atomic multiword tuple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub base: u16,
    pub delta: u16,
    pub generation: u32,
}

impl Word {
    pub fn pack(self) -> u64 {
        u64::from(self.base) | (u64::from(self.delta) << 16) | (u64::from(self.generation) << 32)
    }

    pub fn unpack(word: u64) -> Self {
        Self {
            base: word as u16,
            delta: (word >> 16) as u16,
            generation: (word >> 32) as u32,
        }
    }

    pub fn at(self, committed: u32) -> u16 {
        self.base
            ^ if self.generation <= committed {
                self.delta
            } else {
                0
            }
    }
}

pub fn parent(v: usize) -> usize {
    if v <= 3 { 0 } else { (v - 2) / 2 }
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
    committed: AtomicU32,
}

/// The constructor issues exactly one non-cloneable writer capability.
pub struct Writer<const SUM: u16> {
    shared: Arc<Shared<SUM>>,
    generation: u32,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    TwoEnded,
    Ordered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleanup {
    /// Leave all committed terms installed; absorb on the next touched edge.
    Lazy,
    /// Materialize every path edge after publication (positive control).
    Eager,
    /// Materialize only the edge(s) incident to logical endpoints.
    Boundary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoder {
    /// Baseline: group every generation, then sample C if any coefficient survives.
    AllGroups,
    /// Older generations are committed once a larger generation was installed.
    Maximum,
    /// A zero-delta word at the maximum generation also certifies commit.
    Settled,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadCost {
    /// Includes first collection and validation; each load is a packed edge word.
    pub raw_loads: usize,
    pub publication_loads: usize,
    pub retries: usize,
    pub attempts: usize,
    /// Separate hints/descriptors do not exist in this representation.
    pub hint_loads: usize,
    pub descriptor_loads: usize,
    pub rmw: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteCost {
    pub operand_loads: usize,
    pub edge_update_loads: usize,
    pub install_stores: usize,
    pub cleanup_stores: usize,
    pub publication_stores: usize,
    pub rmw: usize,
    pub path_capacity_words: usize,
    pub path_initialized_words: usize,
    pub max_unreclaimed_descriptors: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeginError {
    GenerationExhausted,
    UnfinishedRepair,
}

pub fn new<const SUM: u16>(labels: &[u16]) -> (Writer<SUM>, Reader<SUM>) {
    assert!(!labels.is_empty());
    assert!(labels.len() <= 65_536);
    assert_eq!(labels.iter().fold(0, |x, &y| x ^ y), SUM);
    let mut values = labels[1..].to_vec();
    for vertex in (1..labels.len()).rev() {
        let p = parent(vertex);
        if p != 0 {
            values[p - 1] ^= values[vertex - 1];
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
                    }
                    .pack(),
                )
            })
            .collect(),
        committed: AtomicU32::new(0),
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

enum Route {
    TwoEnded {
        start: (usize, usize),
        cursor: (usize, usize),
    },
    Ordered {
        left: Vec<usize>,
        right: Vec<usize>,
        cursor: usize,
    },
}

impl Route {
    fn new(a: usize, b: usize, order: Order) -> Self {
        if order == Order::TwoEnded {
            return Self::TwoEnded {
                start: (a, b),
                cursor: (a, b),
            };
        }
        let (mut u, mut v) = (a, b);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        while u != v {
            if u > v {
                left.push(u - 1);
                u = parent(u);
            } else {
                right.push(v - 1);
                v = parent(v);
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
            Self::TwoEnded { cursor: (a, b), .. } => {
                if a == b {
                    return None;
                }
                let vertex = if a > b { a } else { b };
                let edge = *vertex - 1;
                *vertex = parent(*vertex);
                Some(edge)
            }
            Self::Ordered {
                left,
                right,
                cursor,
            } => {
                let result = if *cursor < left.len() {
                    Some(left[*cursor])
                } else if *cursor < left.len() + right.len() {
                    Some(right[right.len() - 1 - (*cursor - left.len())])
                } else {
                    None
                };
                if result.is_some() {
                    *cursor += 1;
                }
                result
            }
        }
    }

    fn reset(&mut self) {
        match self {
            Self::TwoEnded { start, cursor } => *cursor = *start,
            Self::Ordered { cursor, .. } => *cursor = 0,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum WritePhase {
    Install,
    Publish,
    Cleanup,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub enum WriteStep {
    Install { edge: usize, word: u64 },
    Publish { generation: u32 },
    Absorb { edge: usize, word: u64 },
}

pub struct Repair<'a, const SUM: u16> {
    writer: &'a mut Writer<SUM>,
    route: Route,
    endpoints: (usize, usize),
    delta: u16,
    generation: u32,
    cleanup: Cleanup,
    boundary: [usize; 2],
    boundary_len: usize,
    cleanup_index: usize,
    phase: WritePhase,
    cost: WriteCost,
}

impl<const SUM: u16> Writer<SUM> {
    fn committed_label(&self, vertex: usize) -> (u16, usize) {
        let (edges, len) = incident(self.shared.edges.len() + 1, vertex);
        let mut value = if vertex == 0 { SUM } else { 0 };
        // No previous operation remains uncommitted when this capability is free.
        for &edge in &edges[..len] {
            let word = Word::unpack(self.shared.edges[edge].load(SeqCst));
            value ^= word.base ^ word.delta;
        }
        (value, len)
    }

    pub fn begin(
        &mut self,
        a: usize,
        b: usize,
        order: Order,
        cleanup: Cleanup,
    ) -> Result<Repair<'_, SUM>, BeginError> {
        if self.pending {
            return Err(BeginError::UnfinishedRepair);
        }
        let (x, qa) = self.committed_label(a);
        let (y, qb) = self.committed_label(b);
        let delta = x ^ y;
        let generation = if delta == 0 {
            self.generation
        } else {
            self.generation
                .checked_add(1)
                .ok_or(BeginError::GenerationExhausted)?
        };
        // Allocate the ordered route before the first shared write.
        let route = Route::new(a, if delta == 0 { a } else { b }, order);
        let (initialized, capacity) = route.scratch();
        self.pending = delta != 0;
        Ok(Repair {
            writer: self,
            route,
            endpoints: (a, b),
            delta,
            generation,
            cleanup,
            boundary: [0; 2],
            boundary_len: 0,
            cleanup_index: 0,
            phase: if delta == 0 {
                WritePhase::Done
            } else {
                WritePhase::Install
            },
            cost: WriteCost {
                operand_loads: qa + qb,
                path_initialized_words: initialized,
                path_capacity_words: capacity,
                ..WriteCost::default()
            },
        })
    }

    pub fn swap(
        &mut self,
        a: usize,
        b: usize,
        order: Order,
        cleanup: Cleanup,
    ) -> Result<WriteCost, BeginError> {
        let mut repair = self.begin(a, b, order, cleanup)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }
}

impl<const SUM: u16> Repair<'_, SUM> {
    pub fn cost(&self) -> WriteCost {
        self.cost
    }

    pub fn step(&mut self) -> Option<WriteStep> {
        loop {
            match self.phase {
                WritePhase::Install => {
                    let Some(edge) = self.route.next() else {
                        self.phase = WritePhase::Publish;
                        continue;
                    };
                    let old = Word::unpack(self.writer.shared.edges[edge].load(SeqCst));
                    self.cost.edge_update_loads += 1;
                    let (a, b) = self.endpoints;
                    let child = edge + 1;
                    let p = parent(child);
                    if child == a || child == b || p == a || p == b {
                        self.boundary[self.boundary_len] = edge;
                        self.boundary_len += 1;
                    }
                    let word = Word {
                        base: old.base ^ old.delta,
                        delta: self.delta,
                        generation: self.generation,
                    }
                    .pack();
                    self.writer.shared.edges[edge].store(word, SeqCst);
                    self.cost.install_stores += 1;
                    return Some(WriteStep::Install { edge, word });
                }
                WritePhase::Publish => {
                    self.writer.shared.committed.store(self.generation, SeqCst);
                    self.writer.generation = self.generation;
                    self.cost.publication_stores += 1;
                    self.phase = if self.cleanup == Cleanup::Lazy {
                        WritePhase::Done
                    } else {
                        if self.cleanup == Cleanup::Eager {
                            self.route.reset();
                        }
                        WritePhase::Cleanup
                    };
                    return Some(WriteStep::Publish {
                        generation: self.generation,
                    });
                }
                WritePhase::Cleanup => {
                    let next = if self.cleanup == Cleanup::Boundary {
                        if self.cleanup_index < self.boundary_len {
                            let edge = self.boundary[self.cleanup_index];
                            self.cleanup_index += 1;
                            Some(edge)
                        } else {
                            None
                        }
                    } else {
                        self.route.next()
                    };
                    let Some(edge) = next else {
                        self.phase = WritePhase::Done;
                        continue;
                    };
                    let old = Word::unpack(self.writer.shared.edges[edge].load(SeqCst));
                    self.cost.edge_update_loads += 1;
                    let word = Word {
                        base: old.base ^ old.delta,
                        delta: 0,
                        generation: old.generation,
                    }
                    .pack();
                    self.writer.shared.edges[edge].store(word, SeqCst);
                    self.cost.cleanup_stores += 1;
                    return Some(WriteStep::Absorb { edge, word });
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
        // The sole writer cannot abandon a partially installed generation and
        // subsequently start another one. Finishing needs no new allocation.
        while self.step().is_some() {}
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub projected: u16,
    pub maximum: u32,
    pub residual: u16,
    pub settled: bool,
}

impl Summary {
    pub fn word(word: Word) -> Self {
        Self {
            projected: word.base ^ word.delta,
            maximum: word.generation,
            residual: word.delta,
            settled: word.delta == 0,
        }
    }

    pub fn combine(self, other: Self) -> Self {
        let mut result = Self {
            projected: self.projected ^ other.projected,
            maximum: self.maximum.max(other.maximum),
            ..Self::default()
        };
        if self.maximum >= other.maximum {
            result.residual ^= self.residual;
            result.settled |= self.settled;
        }
        if other.maximum >= self.maximum {
            result.residual ^= other.residual;
            result.settled |= other.settled;
        }
        result
    }
}

#[derive(Clone, Copy)]
enum ReadPhase {
    Collect,
    Combine,
    Publication,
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
        needs_publication: bool,
    },
    Publication {
        generation: u32,
    },
    Retry,
    Complete {
        value: u16,
    },
}

pub struct ReadAttempt<'a, const SUM: u16> {
    reader: &'a Reader<SUM>,
    edges: [usize; 3],
    len: usize,
    words: [u64; 3],
    index: usize,
    phase: ReadPhase,
    decoder: Decoder,
    affine: u16,
    summary: Summary,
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

    pub fn start(&self, vertex: usize, decoder: Decoder) -> ReadAttempt<'_, SUM> {
        let (edges, len) = incident(self.len(), vertex);
        ReadAttempt {
            reader: self,
            edges,
            len,
            words: [0; 3],
            index: 0,
            phase: ReadPhase::Collect,
            decoder,
            affine: if vertex == 0 { SUM } else { 0 },
            summary: Summary::default(),
            value: 0,
            matched: true,
            cost: ReadCost {
                attempts: 1,
                ..ReadCost::default()
            },
        }
    }

    pub fn read(&self, vertex: usize, decoder: Decoder) -> (u16, ReadCost) {
        let mut operation = self.start(vertex, decoder);
        loop {
            if let ReadStep::Complete { value } = operation.step() {
                return (value, operation.cost());
            }
        }
    }

    /// Diagnostic snapshot only; caller must stop the writer before interpreting it.
    pub fn inspect_paused(&self) -> (Vec<Word>, u32) {
        (
            self.shared
                .edges
                .iter()
                .map(|edge| Word::unpack(edge.load(SeqCst)))
                .collect(),
            self.shared.committed.load(SeqCst),
        )
    }

    pub fn shared_scalar_bytes(&self) -> usize {
        self.shared.edges.len() * size_of::<AtomicU64>() + size_of::<AtomicU32>()
    }
}

impl<const SUM: u16> ReadAttempt<'_, SUM> {
    pub fn cost(&self) -> ReadCost {
        self.cost
    }

    fn baseline_needs_publication(&self) -> bool {
        for i in 0..self.len {
            let current = Word::unpack(self.words[i]);
            let mut coefficient = 0;
            for &packed in &self.words[..self.len] {
                let word = Word::unpack(packed);
                if word.generation == current.generation {
                    coefficient ^= word.delta;
                }
            }
            if coefficient != 0 {
                return true;
            }
        }
        false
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
                    let needs_publication = match self.decoder {
                        Decoder::AllGroups => self.baseline_needs_publication(),
                        Decoder::Maximum => self.summary.residual != 0,
                        Decoder::Settled => self.summary.residual != 0 && !self.summary.settled,
                    };
                    self.phase = if needs_publication {
                        ReadPhase::Publication
                    } else {
                        self.index = 0;
                        ReadPhase::Validate
                    };
                    return ReadStep::Combined {
                        summary: self.summary,
                        needs_publication,
                    };
                }
                ReadPhase::Publication => {
                    let generation = self.reader.shared.committed.load(SeqCst);
                    self.cost.publication_loads += 1;
                    self.value = if self.decoder == Decoder::AllGroups {
                        self.words[..self.len]
                            .iter()
                            .fold(self.affine, |value, &word| {
                                value ^ Word::unpack(word).at(generation)
                            })
                    } else {
                        self.summary.projected
                            ^ if generation < self.summary.maximum {
                                self.summary.residual
                            } else {
                                0
                            }
                    };
                    self.index = 0;
                    self.phase = ReadPhase::Validate;
                    return ReadStep::Publication { generation };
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

    fn assert_labels<const SUM: u16>(reader: &Reader<SUM>, labels: &[u16]) {
        for decoder in [Decoder::AllGroups, Decoder::Maximum, Decoder::Settled] {
            for (v, &expected) in labels.iter().enumerate() {
                let (actual, cost) = reader.read(v, decoder);
                assert_eq!(actual, expected);
                assert!(cost.raw_loads <= 6);
                assert!(cost.publication_loads <= 1);
                assert_eq!(cost.retries, 0);
                assert_eq!(cost.rmw + cost.descriptor_loads + cost.hint_loads, 0);
            }
        }
    }

    #[test]
    fn all_visible_atomic_transitions_and_boundary_settlement() {
        for order in [Order::TwoEnded, Order::Ordered] {
            for cleanup in [Cleanup::Lazy, Cleanup::Eager, Cleanup::Boundary] {
                let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
                let mut expected = [1, 2, 4, 8, 15];
                for round in 0..4 {
                    for a in 0..5 {
                        for b in 0..5 {
                            let mut repair = writer.begin(a, b, order, cleanup).unwrap();
                            while let Some(step) = repair.step() {
                                if matches!(step, WriteStep::Publish { .. }) {
                                    expected.swap(a, b);
                                }
                                assert_labels(&reader, &expected);
                            }
                            let cost = repair.cost();
                            if cleanup == Cleanup::Boundary {
                                assert_eq!(cost.cleanup_stores, cost.install_stores.min(2));
                                for v in 0..5 {
                                    assert_eq!(
                                        reader.read(v, Decoder::Settled).1.publication_loads,
                                        0,
                                        "round={round} endpoints={a},{b} vertex={v}"
                                    );
                                }
                            }
                            if order == Order::TwoEnded {
                                assert_eq!(cost.path_capacity_words, 0);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn paused_reader_crosses_repairs_and_retries() {
        let (mut writer, reader) = new::<0>(&[1, 2, 3]);
        let mut read = reader.start(0, Decoder::Settled);
        assert!(matches!(read.step(), ReadStep::Edge { .. }));
        for _ in 0..7 {
            writer
                .swap(1, 2, Order::TwoEnded, Cleanup::Boundary)
                .unwrap();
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
    fn summary_associativity_and_retained_zero() {
        let words = [
            Word {
                base: 1,
                delta: 2,
                generation: 1,
            },
            Word {
                base: 4,
                delta: 3,
                generation: 2,
            },
            Word {
                base: 8,
                delta: 3,
                generation: 2,
            },
            Word {
                base: 7,
                delta: 0,
                generation: 2,
            },
        ];
        for &a in &words {
            for &b in &words {
                for &c in &words {
                    let (a, b, c) = (Summary::word(a), Summary::word(b), Summary::word(c));
                    assert_eq!(a.combine(b).combine(c), a.combine(b.combine(c)));
                }
            }
        }
        let cancellation = Summary::word(words[1]).combine(Summary::word(words[2]));
        assert_eq!((cancellation.maximum, cancellation.residual), (2, 0));
        let summary = cancellation.combine(Summary::word(words[0]));
        assert_eq!((summary.maximum, summary.residual), (2, 0));
    }

    #[test]
    fn dropping_partial_repair_finishes_instead_of_reusing_generation() {
        let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
        {
            let mut repair = writer
                .begin(2, 4, Order::TwoEnded, Cleanup::Boundary)
                .unwrap();
            assert!(matches!(repair.step(), Some(WriteStep::Install { .. })));
        }
        assert_labels(&reader, &[1, 2, 15, 8, 4]);
        writer
            .swap(2, 4, Order::Ordered, Cleanup::Boundary)
            .unwrap();
        assert_labels(&reader, &[1, 2, 4, 8, 15]);
    }

    #[test]
    fn forgotten_repair_cannot_reuse_a_pending_generation() {
        let (mut writer, reader) = new::<0>(&[1, 2, 4, 8, 15]);
        let mut repair = writer
            .begin(2, 4, Order::TwoEnded, Cleanup::Boundary)
            .unwrap();
        repair.step();
        std::mem::forget(repair);
        assert!(matches!(
            writer.begin(1, 3, Order::TwoEnded, Cleanup::Lazy),
            Err(BeginError::UnfinishedRepair)
        ));
        assert_labels(&reader, &[1, 2, 4, 8, 15]);
    }

    #[test]
    fn generation_exhaustion_preserves_state_and_equal_swap_is_noop() {
        let (mut writer, reader) = new::<0>(&[1, 2, 3]);
        writer.generation = u32::MAX;
        writer.shared.committed.store(u32::MAX, SeqCst);
        let before = reader.inspect_paused();
        assert!(matches!(
            writer.begin(1, 2, Order::TwoEnded, Cleanup::Lazy),
            Err(BeginError::GenerationExhausted)
        ));
        assert_eq!(reader.inspect_paused(), before);
        let cost = writer
            .swap(1, 1, Order::TwoEnded, Cleanup::Boundary)
            .unwrap();
        assert_eq!(cost.install_stores + cost.publication_stores, 0);
    }

    #[test]
    fn native_immutable_values_keep_exact_identity_and_borrows() {
        struct Value {
            name: String,
            payload: Box<[u8]>,
        }
        let arena: Box<[Value]> = (0..3)
            .map(|i| Value {
                name: format!("value-{i}"),
                payload: vec![i as u8; 257].into_boxed_slice(),
            })
            .collect();
        let (mut writer, reader) = new::<3>(&[0, 1, 2]);
        let handle = usize::from(reader.read(1, Decoder::Settled).0);
        let borrowed = &arena[handle];
        let address = std::ptr::from_ref(borrowed);
        writer
            .swap(1, 2, Order::TwoEnded, Cleanup::Boundary)
            .unwrap();
        assert_eq!(borrowed.name, "value-1");
        assert_eq!(borrowed.payload.len(), 257);
        assert_eq!(
            std::ptr::from_ref(&arena[usize::from(reader.read(2, Decoder::Settled).0)]),
            address
        );
        // The entire immutable arena is retained; this is NOT deletion/reclamation.
    }
}
