// Vendored unchanged except parent module path from #25 checkpoint
// 35379f847c97405391c0cd38ada2b287a19476a8, prototype/src/seal.rs.
//! Restricted hidden-root replacement with entirely local visible decoding.
//! Every shared access is SC. No anchor address, phase word or settlement pass.
//! Public row i maps to encoded vertex i+1; root 0 has no query interface.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use super::parent;

pub const MAX_GENERATION: u32 = 0x7fff_ffff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub base: u16,
    pub delta: u16,
    pub generation: u32,
    pub sealed: bool,
}

impl Word {
    fn pack(self) -> u64 {
        debug_assert!(self.generation <= MAX_GENERATION);
        u64::from(self.base)
            | (u64::from(self.delta) << 16)
            | (u64::from(self.generation) << 32)
            | (u64::from(self.sealed) << 63)
    }

    pub fn unpack(word: u64) -> Self {
        Self {
            base: word as u16,
            delta: (word >> 16) as u16,
            generation: ((word >> 32) as u32) & MAX_GENERATION,
            sealed: word >> 63 != 0,
        }
    }
}

fn incident(visible_count: usize, index: usize) -> ([usize; 3], usize) {
    assert!(index < visible_count);
    let vertex = index + 1;
    let mut edges = [0; 3];
    edges[0] = vertex - 1;
    let mut len = 1;
    let first_child = 2 * vertex + 2;
    for child in first_child..(first_child + 2).min(visible_count + 1) {
        edges[len] = child - 1;
        len += 1;
    }
    (edges, len)
}

struct Shared {
    edges: Box<[AtomicU64]>,
}

pub struct Writer {
    shared: Arc<Shared>,
    generation: u32,
    pending: bool,
}

pub struct Reader {
    shared: Arc<Shared>,
}

impl Clone for Reader {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

/// Fixed capacity, up to 65,535 visible rows in this prototype. Handles may
/// repeat or be zero. Their XOR is balanced by an unobservable root coordinate.
pub fn new_balanced(visible: &[u16]) -> (Writer, Reader) {
    assert!(visible.len() <= 65_535);
    let mut values = visible.to_vec();
    for vertex in (1..=visible.len()).rev() {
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
                        sealed: false,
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

#[derive(Clone, Copy, Debug, Default)]
pub struct ReadCost {
    /// All incident-word loads: first collection plus validation.
    pub raw_loads: usize,
    /// Subset of raw_loads used for the validation collection.
    pub validation_loads: usize,
    pub attempts: usize,
    pub retries: usize,
    pub rmw: usize,
    pub phase_loads: usize,
    pub anchor_loads: usize,
    pub hint_loads: usize,
    pub descriptor_loads: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteCost {
    pub operand_loads: usize,
    pub edge_update_loads: usize,
    /// Unsealed path installations before the final visible-target edge.
    pub data_stores: usize,
    /// The last data-edge installation, also the logical commit (not extra).
    pub commit_stores: usize,
    pub rmw: usize,
    pub path_capacity_words: usize,
    pub max_unreclaimed_descriptors: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeginError {
    GenerationExhausted,
    UnfinishedRepair,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WritePhase {
    Install,
    Commit,
    Done,
}

#[derive(Clone, Copy, Debug)]
pub enum WriteStep {
    Install {
        edge: usize,
        word: u64,
    },
    Commit {
        edge: usize,
        word: u64,
        generation: u32,
    },
}

pub struct Repair<'a> {
    writer: &'a mut Writer,
    cursor: usize,
    target_edge: usize,
    delta: u16,
    generation: u32,
    phase: WritePhase,
    cost: WriteCost,
}

impl Writer {
    fn completed_value(&self, index: usize) -> (u16, usize) {
        let (edges, len) = incident(self.shared.edges.len(), index);
        let mut value = 0;
        // No unfinished previous operation exists when this capability is free.
        for &edge in &edges[..len] {
            let word = Word::unpack(self.shared.edges[edge].load(SeqCst));
            value ^= word.base ^ word.delta;
        }
        (value, len)
    }

    pub fn begin_replace(&mut self, index: usize, next: u16) -> Result<Repair<'_>, BeginError> {
        if self.pending {
            return Err(BeginError::UnfinishedRepair);
        }
        let (old, operand_loads) = self.completed_value(index);
        let delta = old ^ next;
        let generation = if delta == 0 {
            self.generation
        } else {
            if self.generation == MAX_GENERATION {
                return Err(BeginError::GenerationExhausted);
            }
            self.generation + 1
        };
        self.pending = delta != 0;
        Ok(Repair {
            writer: self,
            cursor: parent(index + 1),
            target_edge: index,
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

    pub fn replace(&mut self, index: usize, next: u16) -> Result<WriteCost, BeginError> {
        let mut repair = self.begin_replace(index, next)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }
}

impl Repair<'_> {
    pub fn cost(&self) -> WriteCost {
        self.cost
    }

    fn install(&mut self, edge: usize, sealed: bool) -> u64 {
        let old = Word::unpack(self.writer.shared.edges[edge].load(SeqCst));
        self.cost.edge_update_loads += 1;
        let word = Word {
            base: old.base ^ old.delta,
            delta: self.delta,
            generation: self.generation,
            sealed,
        }
        .pack();
        self.writer.shared.edges[edge].store(word, SeqCst);
        word
    }

    pub fn step(&mut self) -> Option<WriteStep> {
        loop {
            match self.phase {
                WritePhase::Install => {
                    if self.cursor == 0 {
                        self.phase = WritePhase::Commit;
                        continue;
                    }
                    let edge = self.cursor - 1;
                    self.cursor = parent(self.cursor);
                    let word = self.install(edge, false);
                    self.cost.data_stores += 1;
                    return Some(WriteStep::Install { edge, word });
                }
                WritePhase::Commit => {
                    let word = self.install(self.target_edge, true);
                    self.writer.generation = self.generation;
                    self.cost.commit_stores += 1;
                    self.phase = WritePhase::Done;
                    return Some(WriteStep::Commit {
                        edge: self.target_edge,
                        word,
                        generation: self.generation,
                    });
                }
                WritePhase::Done => {
                    self.writer.pending = false;
                    return None;
                }
            }
        }
    }
}

impl Drop for Repair<'_> {
    fn drop(&mut self) {
        // Finishing requires no allocation and prevents unfinished tag reuse.
        while self.step().is_some() {}
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub projected: u16,
    pub maximum: u32,
    pub residual: u16,
    pub sealed: bool,
}

impl Summary {
    pub fn word(word: Word) -> Self {
        Self {
            projected: word.base ^ word.delta,
            maximum: word.generation,
            residual: word.delta,
            sealed: word.sealed,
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
            result.sealed |= self.sealed;
        }
        if other.maximum >= self.maximum {
            result.residual ^= other.residual;
            result.sealed |= other.sealed;
        }
        result
    }

    pub fn value(self) -> u16 {
        self.projected ^ if self.sealed { 0 } else { self.residual }
    }
}

#[derive(Clone, Copy)]
enum ReadPhase {
    Collect,
    Combine,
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
    },
    Retry,
    Complete {
        value: u16,
    },
}

pub struct ReadAttempt<'a> {
    reader: &'a Reader,
    edges: [usize; 3],
    words: [u64; 3],
    len: usize,
    index: usize,
    phase: ReadPhase,
    value: u16,
    matched: bool,
    cost: ReadCost,
}

impl Reader {
    /// Number of public rows; the hidden root is never included.
    pub fn len(&self) -> usize {
        self.shared.edges.len()
    }
    pub fn is_empty(&self) -> bool {
        self.shared.edges.is_empty()
    }

    pub fn start(&self, index: usize) -> ReadAttempt<'_> {
        let (edges, len) = incident(self.len(), index);
        ReadAttempt {
            reader: self,
            edges,
            words: [0; 3],
            len,
            index: 0,
            phase: ReadPhase::Collect,
            value: 0,
            matched: true,
            cost: ReadCost {
                attempts: 1,
                ..ReadCost::default()
            },
        }
    }

    pub fn read(&self, index: usize) -> (u16, ReadCost) {
        let mut read = self.start(index);
        loop {
            if let ReadStep::Complete { value } = read.step() {
                return (value, read.cost());
            }
        }
    }

    /// Raw diagnostic only: pause the writer before interpreting these words.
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

impl ReadAttempt<'_> {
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
                    let mut summary = Summary::default();
                    for &word in &self.words[..self.len] {
                        summary = summary.combine(Summary::word(Word::unpack(word)));
                    }
                    self.value = summary.value();
                    self.index = 0;
                    self.phase = ReadPhase::Validate;
                    return ReadStep::Combined { summary };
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
                    self.cost.validation_loads += 1;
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
    fn every_store_preserves_visible_replacement_contract() {
        let (mut writer, reader) = new_balanced(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut expected = [1, 2, 3, 4, 5, 6, 7, 8];
        for _ in 0..3 {
            for target in 0..8 {
                for next in 0..10 {
                    let old = expected[target];
                    let mut repair = writer.begin_replace(target, next).unwrap();
                    while let Some(step) = repair.step() {
                        if matches!(step, WriteStep::Commit { .. }) {
                            expected[target] = next;
                        }
                        for (index, &label) in expected.iter().enumerate() {
                            let (value, cost) = reader.read(index);
                            assert_eq!(value, label);
                            assert!(cost.raw_loads <= 6);
                            assert_eq!(cost.raw_loads, 2 * cost.validation_loads);
                            assert_eq!(
                                cost.anchor_loads + cost.phase_loads + cost.rmw + cost.retries,
                                0
                            );
                        }
                    }
                    let mut v = target + 1;
                    let mut depth = 0;
                    while v != 0 {
                        depth += 1;
                        v = parent(v);
                    }
                    let cost = repair.cost();
                    let stores = cost.data_stores + cost.commit_stores;
                    assert_eq!(stores, if old == next { 0 } else { depth });
                    assert_eq!(cost.commit_stores, usize::from(old != next));
                    assert_eq!(cost.path_capacity_words + cost.rmw, 0);
                }
            }
        }
    }

    #[test]
    fn paused_reader_retries_after_multiple_replacements() {
        let (mut writer, reader) = new_balanced(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut read = reader.start(0);
        assert!(matches!(read.step(), ReadStep::Edge { .. }));
        for value in 9..18 {
            writer.replace(3, value).unwrap();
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
    fn clearing_commit_flag_is_a_negative_control() {
        let (mut writer, reader) = new_balanced(&[1]);
        writer.replace(0, 2).unwrap();
        assert_eq!(reader.read(0).0, 2);
        let committed = Word::unpack(reader.shared.edges[0].load(SeqCst));
        assert!(committed.sealed);
        // Deliberately violate the protocol: the physical target appears pending.
        reader.shared.edges[0].store(
            Word {
                sealed: false,
                ..committed
            }
            .pack(),
            SeqCst,
        );
        assert_eq!(reader.read(0).0, 1);
    }

    #[test]
    fn generation_exhaustion_is_checked_before_mutation() {
        let (mut writer, reader) = new_balanced(&[1, 2]);
        writer.generation = MAX_GENERATION - 1;
        writer.replace(0, 3).unwrap();
        let last = reader.inspect_paused()[0];
        assert_eq!(last.generation, MAX_GENERATION);
        assert!(last.sealed);
        assert_eq!(reader.read(0).0, 3);
        let before = reader.inspect_paused();
        assert!(matches!(
            writer.begin_replace(0, 4),
            Err(BeginError::GenerationExhausted)
        ));
        assert_eq!(reader.inspect_paused(), before);
        let cost = writer.replace(0, 3).unwrap();
        assert_eq!(cost.data_stores + cost.commit_stores, 0);
    }

    #[test]
    fn forgotten_partial_repair_cannot_reuse_generation() {
        let (mut writer, reader) = new_balanced(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut repair = writer.begin_replace(3, 19).unwrap();
        assert!(matches!(repair.step(), Some(WriteStep::Install { .. })));
        std::mem::forget(repair);
        assert!(matches!(
            writer.begin_replace(0, 2),
            Err(BeginError::UnfinishedRepair)
        ));
        for (index, expected) in (1..=8).enumerate() {
            assert_eq!(reader.read(index).0, expected);
        }
    }

    #[test]
    fn dropping_partial_repair_finishes_its_commit() {
        let (mut writer, reader) = new_balanced(&[1, 2, 3, 4, 5, 6, 7, 8]);
        {
            let mut repair = writer.begin_replace(3, 19).unwrap();
            repair.step();
        }
        assert_eq!(reader.read(3).0, 19);
        writer.replace(3, 4).unwrap();
        assert_eq!(reader.read(3).0, 4);
    }
}
