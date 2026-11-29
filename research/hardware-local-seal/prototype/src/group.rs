//! Fixed star-group specialization of the parent's observable-seal theorem.
//!
//! SC (`RA = false`) is the inherited order contract. `RA = true` is the
//! separately reviewed single-writer Release/Acquire candidate; its use must
//! be qualified by the writer-prefix proof, not the parent's SC proof alone.
//! Values are 16-bit scalars, never arbitrary native values or pointers.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_GENERATION: u32 = 0x7fff_ffff;

#[repr(C, align(64))]
struct Cells<const K: usize> {
    members: [AtomicU64; K],
    group: AtomicU64,
}

pub struct Writer<const K: usize, const RA: bool = false> {
    cells: Arc<Cells<K>>,
    generation: u32,
    pending: bool,
}

pub struct Reader<const K: usize, const RA: bool = false> {
    cells: Arc<Cells<K>>,
}

impl<const K: usize, const RA: bool> Clone for Reader<K, RA> {
    fn clone(&self) -> Self {
        Self {
            cells: Arc::clone(&self.cells),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    GenerationExhausted,
    UnfinishedRepair,
    ZeroParameter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseError {
    DifferentGroup,
    PendingRepair,
    ReadersRemain,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WriteCost {
    pub operand_loads: usize,
    pub stores: usize,
    /// Stack words reserved in the prepared installation array.
    pub prepared_words: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Install { member: usize },
    Commit,
}

const fn load_order<const RA: bool>() -> Ordering {
    if RA {
        Ordering::Acquire
    } else {
        Ordering::SeqCst
    }
}

const fn validate_order<const RA: bool>() -> Ordering {
    if RA {
        Ordering::Relaxed
    } else {
        Ordering::SeqCst
    }
}

const fn store_order<const RA: bool>() -> Ordering {
    if RA {
        Ordering::Release
    } else {
        Ordering::SeqCst
    }
}

fn pack(base: u16, delta: u16, generation: u32, sealed: bool) -> u64 {
    u64::from(base)
        | (u64::from(delta) << 16)
        | (u64::from(generation) << 32)
        | (u64::from(sealed) << 63)
}

fn folded(word: u64) -> u16 {
    word as u16 ^ (word >> 16) as u16
}

fn generation(word: u64) -> u32 {
    ((word >> 32) as u32) & MAX_GENERATION
}

fn decode(member: u64, group: u64) -> u16 {
    let mg = generation(member);
    let gg = generation(group);
    let mut residual = 0;
    let mut sealed = false;
    if mg >= gg {
        residual ^= (member >> 16) as u16;
        sealed |= member >> 63 != 0;
    }
    if gg >= mg {
        residual ^= (group >> 16) as u16;
        sealed |= group >> 63 != 0;
    }
    folded(member) ^ folded(group) ^ if sealed { 0 } else { residual }
}

pub fn new<const K: usize, const RA: bool>(values: [u16; K]) -> (Writer<K, RA>, Reader<K, RA>) {
    assert!(K > 0);
    let cells = Arc::new(Cells {
        members: values.map(|v| AtomicU64::new(u64::from(v))),
        group: AtomicU64::new(0),
    });
    (
        Writer {
            cells: Arc::clone(&cells),
            generation: 0,
            pending: false,
        },
        Reader { cells },
    )
}

/// Normalize completed values and restart the generation horizon only after
/// consuming all reader capabilities. Retains the existing cell allocation.
/// Failure returns both handles and leaves every encoded cell unchanged.
pub fn quiescent_rebase<const K: usize, const RA: bool>(
    mut writer: Writer<K, RA>,
    reader: Reader<K, RA>,
) -> Result<(Writer<K, RA>, Reader<K, RA>), (RebaseError, Writer<K, RA>, Reader<K, RA>)> {
    if !Arc::ptr_eq(&writer.cells, &reader.cells) {
        return Err((RebaseError::DifferentGroup, writer, reader));
    }
    if writer.pending {
        return Err((RebaseError::PendingRepair, writer, reader));
    }
    drop(reader);
    let Some(cells) = Arc::get_mut(&mut writer.cells) else {
        let reader = Reader {
            cells: Arc::clone(&writer.cells),
        };
        return Err((RebaseError::ReadersRemain, writer, reader));
    };
    let group = folded(*cells.group.get_mut());
    for cell in &mut cells.members {
        let word = cell.get_mut();
        *word = u64::from(folded(*word) ^ group);
    }
    *cells.group.get_mut() = 0;
    writer.generation = 0;
    let reader = Reader {
        cells: Arc::clone(&writer.cells),
    };
    Ok((writer, reader))
}

impl<const K: usize, const RA: bool> Reader<K, RA> {
    pub fn read(&self, index: usize) -> (u16, usize) {
        let member = &self.cells.members[index];
        let mut retries = 0;
        loop {
            let m = member.load(load_order::<RA>());
            let g = self.cells.group.load(load_order::<RA>());
            let m2 = member.load(validate_order::<RA>());
            let g2 = self.cells.group.load(validate_order::<RA>());
            if m == m2 && g == g2 {
                return (decode(m, g), retries);
            }
            retries += 1;
        }
    }

    pub fn read_all_with_retries(&self) -> ([u16; K], usize) {
        let mut retries = 0;
        loop {
            let words =
                std::array::from_fn::<_, K, _>(|i| self.cells.members[i].load(load_order::<RA>()));
            let g = self.cells.group.load(load_order::<RA>());
            let mut matched = true;
            for (cell, word) in self.cells.members.iter().zip(words) {
                // Do not short-circuit the collection on the first mismatch.
                matched &= cell.load(validate_order::<RA>()) == word;
            }
            matched &= self.cells.group.load(validate_order::<RA>()) == g;
            if matched {
                return (words.map(|word| decode(word, g)), retries);
            }
            retries += 1;
        }
    }

    pub fn read_all(&self) -> [u16; K] {
        self.read_all_with_retries().0
    }

    /// Encoded atomic storage, including alignment padding, but excluding Arc.
    pub fn shared_cell_bytes(&self) -> usize {
        size_of::<Cells<K>>()
    }
}

pub struct Repair<'a, const K: usize, const RA: bool = false> {
    writer: &'a mut Writer<K, RA>,
    prepared: [u64; K],
    final_word: u64,
    next_generation: u32,
    cursor: usize,
    done: bool,
    cost: WriteCost,
}

impl<const K: usize, const RA: bool> Writer<K, RA> {
    fn reserve(&self, changed: bool) -> Result<u32, Error> {
        if self.pending {
            return Err(Error::UnfinishedRepair);
        }
        if changed && self.generation == MAX_GENERATION {
            return Err(Error::GenerationExhausted);
        }
        Ok(self.generation + u32::from(changed))
    }

    /// Computes the complete prepared write before exposing the first store.
    /// O(K^2) deterministic mode selection is intentional at small fixed K.
    pub fn begin_group(&mut self, next: [u16; K]) -> Result<Repair<'_, K, RA>, Error> {
        self.begin_group_impl(next, None)
    }

    /// Uses an explicit nonzero kernel parameter without changing the logical
    /// assignment. Preparation is O(K). A no-op always uses zero stores, even
    /// if the supplied parameter is nonzero; zero is rejected for a change.
    pub fn begin_group_with_parameter(
        &mut self,
        next: [u16; K],
        epsilon: u16,
    ) -> Result<Repair<'_, K, RA>, Error> {
        self.begin_group_impl(next, Some(epsilon))
    }

    fn begin_group_impl(
        &mut self,
        next: [u16; K],
        parameter: Option<u16>,
    ) -> Result<Repair<'_, K, RA>, Error> {
        if self.pending {
            return Err(Error::UnfinishedRepair);
        }
        let group = self.cells.group.load(load_order::<RA>());
        let old =
            std::array::from_fn::<_, K, _>(|i| self.cells.members[i].load(load_order::<RA>()));
        let deltas: [u16; K] = std::array::from_fn(|i| folded(old[i]) ^ folded(group) ^ next[i]);
        let epsilon = if let Some(parameter) = parameter {
            if deltas.iter().all(|&delta| delta == 0) {
                0
            } else if parameter == 0 {
                return Err(Error::ZeroParameter);
            } else {
                parameter
            }
        } else {
            let mut epsilon = 0;
            let mut best_count = 0;
            for &candidate in &deltas {
                if candidate != 0 {
                    let count = deltas.iter().filter(|&&d| d == candidate).count();
                    if count > best_count {
                        epsilon = candidate;
                        best_count = count;
                    }
                }
            }
            epsilon
        };
        let changed = epsilon != 0;
        let next_generation = self.reserve(changed)?;
        let prepared = std::array::from_fn(|i| {
            let delta = deltas[i] ^ epsilon;
            if changed && delta != 0 {
                pack(folded(old[i]), delta, next_generation, false)
            } else {
                0
            }
        });
        let final_word = pack(folded(group), epsilon, next_generation, true);
        self.pending = changed;
        Ok(Repair {
            writer: self,
            prepared,
            final_word,
            next_generation,
            cursor: 0,
            done: !changed,
            cost: WriteCost {
                operand_loads: K + 1,
                prepared_words: K,
                stores: 0,
            },
        })
    }

    pub fn replace_group(&mut self, next: [u16; K]) -> Result<WriteCost, Error> {
        let mut repair = self.begin_group(next)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }

    pub fn replace_group_with_parameter(
        &mut self,
        next: [u16; K],
        epsilon: u16,
    ) -> Result<WriteCost, Error> {
        let mut repair = self.begin_group_with_parameter(next, epsilon)?;
        while repair.step().is_some() {}
        Ok(repair.cost())
    }

    /// A point operation uses its own cell as the final seal; the group word
    /// is not changed. The theorem's changed-row coverage is still satisfied.
    pub fn replace(&mut self, index: usize, next: u16) -> Result<WriteCost, Error> {
        if self.pending {
            return Err(Error::UnfinishedRepair);
        }
        let member = &self.cells.members[index];
        let old = member.load(load_order::<RA>());
        let group = self.cells.group.load(load_order::<RA>());
        let delta = folded(old) ^ folded(group) ^ next;
        let next_generation = self.reserve(delta != 0)?;
        if delta != 0 {
            member.store(
                pack(folded(old), delta, next_generation, true),
                store_order::<RA>(),
            );
            self.generation = next_generation;
        }
        Ok(WriteCost {
            operand_loads: 2,
            stores: usize::from(delta != 0),
            prepared_words: 0,
        })
    }

    /// User code executes before any physical mutation. A panic in prepare
    /// preserves the old committed group and does not consume a generation.
    pub fn update_with<F>(&mut self, prepare: F) -> Result<WriteCost, Error>
    where
        F: FnOnce([u16; K]) -> [u16; K],
    {
        if self.pending {
            return Err(Error::UnfinishedRepair);
        }
        let g = folded(self.cells.group.load(load_order::<RA>()));
        let current =
            std::array::from_fn(|i| folded(self.cells.members[i].load(load_order::<RA>())) ^ g);
        let next = prepare(current);
        let mut cost = self.replace_group(next)?;
        cost.operand_loads += K + 1;
        Ok(cost)
    }
}

impl<const K: usize, const RA: bool> Repair<'_, K, RA> {
    pub fn cost(&self) -> WriteCost {
        self.cost
    }

    pub fn step(&mut self) -> Option<Step> {
        if self.done {
            return None;
        }
        while self.cursor < K {
            let i = self.cursor;
            self.cursor += 1;
            if self.prepared[i] != 0 {
                self.writer.cells.members[i].store(self.prepared[i], store_order::<RA>());
                self.cost.stores += 1;
                return Some(Step::Install { member: i });
            }
        }
        self.writer
            .cells
            .group
            .store(self.final_word, store_order::<RA>());
        self.writer.generation = self.next_generation;
        self.writer.pending = false;
        self.done = true;
        self.cost.stores += 1;
        Some(Step::Commit)
    }
}

impl<const K: usize, const RA: bool> Drop for Repair<'_, K, RA> {
    fn drop(&mut self) {
        // Once a prepared repair is exposed, unwind completes its publication.
        // There are no allocations, user closures or fallible actions here.
        while self.step().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_members_and_group_are_exactly_one_line() {
        assert_eq!(size_of::<Cells<7>>(), 64);
        assert_eq!(align_of::<Cells<7>>(), 64);
        assert_eq!(size_of::<Cells<15>>(), 128);
    }

    #[test]
    fn every_split_state_preserves_group_atomicity() {
        let (mut w, r) = new::<3, false>([1, 2, 3]);
        let mut expected = [1, 2, 3];
        for code in 0..64 {
            let next = [
                (code & 3) as u16,
                ((code >> 2) & 3) as u16,
                ((code >> 4) & 3) as u16,
            ];
            let mut repair = w.begin_group(next).unwrap();
            while let Some(step) = repair.step() {
                if step == Step::Commit {
                    expected = next;
                }
                assert_eq!(r.read_all(), expected);
                for (i, &v) in expected.iter().enumerate() {
                    assert_eq!(r.read(i).0, v);
                }
            }
            drop(repair);
            w.replace(1, 17).unwrap();
            expected[1] = 17;
            assert_eq!(r.read_all(), expected);
        }
    }

    #[test]
    fn uniform_changes_have_one_store_and_arbitrary_changes_pay() {
        let (mut w, r) = new::<7, false>([0; 7]);
        assert_eq!(w.replace_group([9; 7]).unwrap().stores, 1);
        let next = [9, 8, 10, 11, 12, 13, 14];
        let deltas = next.map(|x| x ^ 9);
        let largest = deltas
            .iter()
            .filter(|&&x| x != 0)
            .map(|&x| deltas.iter().filter(|&&y| x == y).count())
            .max()
            .unwrap();
        assert_eq!(w.replace_group(next).unwrap().stores, 1 + 7 - largest);
        assert_eq!(r.read_all(), next);
        assert_eq!(w.replace_group(next).unwrap().stores, 0);
    }

    #[test]
    fn paused_first_collect_detects_later_modifications() {
        let (mut w, r) = new::<7, false>([0; 7]);
        let first = r.cells.members[0].load(Ordering::SeqCst);
        let g = r.cells.group.load(Ordering::SeqCst);
        for value in 1..20 {
            w.replace_group([value; 7]).unwrap();
        }
        let equal = first == r.cells.members[0].load(Ordering::SeqCst)
            && g == r.cells.group.load(Ordering::SeqCst);
        assert!(!equal);
        assert_eq!(r.read_all(), [19; 7]);
    }

    #[test]
    fn generation_exhaustion_changes_nothing() {
        let (mut w, r) = new::<7, false>([0; 7]);
        w.generation = MAX_GENERATION;
        assert_eq!(w.replace_group([1; 7]), Err(Error::GenerationExhausted));
        assert_eq!(w.replace(3, 1), Err(Error::GenerationExhausted));
        assert_eq!(w.replace_group([0; 7]).unwrap().stores, 0);
        assert_eq!(r.read_all(), [0; 7]);
    }

    #[test]
    fn preparation_panic_aborts_but_installed_repair_unwind_commits() {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let (mut w, r) = new::<3, false>([0; 3]);
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = w.update_with(|_| panic!("prepare"));
            }))
            .is_err()
        );
        assert_eq!(r.read_all(), [0; 3]);
        assert_eq!(w.generation, 0);
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let mut repair = w.begin_group([1, 2, 3]).unwrap();
                assert!(matches!(repair.step(), Some(Step::Install { .. })));
                panic!("after exposure");
            }))
            .is_err()
        );
        assert_eq!(r.read_all(), [1, 2, 3]);
    }

    #[test]
    fn forgotten_repair_blocks_new_writes() {
        let (mut w, _) = new::<3, false>([0; 3]);
        let mut repair = w.begin_group([1, 2, 3]).unwrap();
        assert!(matches!(repair.step(), Some(Step::Install { .. })));
        std::mem::forget(repair);
        assert_eq!(w.replace_group([4; 3]), Err(Error::UnfinishedRepair));
        assert_eq!(w.replace(0, 4), Err(Error::UnfinishedRepair));
    }

    fn threaded<const RA: bool>(uniform: bool) {
        let (mut w, r) = new::<7, RA>([0; 7]);
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|s| {
            for _ in 0..3 {
                let r = r.clone();
                let start = &start;
                s.spawn(move || {
                    start.wait();
                    for _ in 0..5000 {
                        let v = r.read_all();
                        for (i, &value) in v.iter().enumerate() {
                            let expected = if uniform { v[0] } else { v[0] * (i as u16 + 1) };
                            assert_eq!(value, expected);
                        }
                    }
                });
            }
            start.wait();
            for value in 1..5000 {
                let next = std::array::from_fn(|i| {
                    if uniform {
                        value
                    } else {
                        value * (i as u16 + 1)
                    }
                });
                if value % 257 == 0 {
                    // Deliberately pause the writer between the independently
                    // atomic correction stores and its final group seal.
                    let mut repair = w.begin_group(next).unwrap();
                    while repair.step().is_some() {
                        std::thread::yield_now();
                    }
                } else {
                    w.replace_group(next).unwrap();
                }
            }
        });
        assert_eq!(
            r.read_all(),
            std::array::from_fn(|i| { if uniform { 4999 } else { 4999 * (i as u16 + 1) } })
        );
    }

    #[test]
    fn threaded_sc_uniform_group_snapshots_are_never_torn() {
        threaded::<false>(true);
    }

    #[test]
    fn threaded_ra_uniform_group_snapshots_are_never_torn() {
        // Stress evidence does not itself establish the weak-memory proof.
        threaded::<true>(true);
    }

    #[test]
    fn threaded_sc_nonuniform_multistore_snapshots_are_never_torn() {
        threaded::<false>(false);
    }

    #[test]
    fn threaded_ra_nonuniform_multistore_snapshots_are_never_torn() {
        threaded::<true>(false);
    }

    #[test]
    fn missing_validation_and_seal_first_have_concrete_ghosts() {
        // [0,0] -> [1,2], epsilon=1, q_member=[0,3], q_group=1.
        // Combining an old member 1 with the committed group invents value 1.
        let old_member = pack(0, 0, 0, false);
        let committed_group = pack(0, 1, 1, true);
        assert_eq!(decode(old_member, committed_group), 1);
        assert!(![0, 2].contains(&decode(old_member, committed_group)));
        // This exact image also exists coherently if the group seal is stored
        // before member correction, so double collection cannot repair it.
    }

    #[test]
    fn rebase_preserves_values_allocation_and_reopens_generation_horizon() {
        let (mut w, r) = new::<7, true>([0; 7]);
        w.replace_group([1, 2, 3, 4, 5, 6, 7]).unwrap();
        w.replace(3, 91).unwrap();
        let expected = r.read_all();
        let address = Arc::as_ptr(&w.cells);
        w.generation = MAX_GENERATION;
        let (mut w, r) = match quiescent_rebase(w, r) {
            Ok(pair) => pair,
            Err(_) => panic!("sole reader must permit rebase"),
        };
        assert_eq!(Arc::as_ptr(&w.cells), address);
        assert_eq!(r.read_all(), expected);
        assert_eq!(w.generation, 0);
        assert_eq!(w.cells.group.load(Ordering::SeqCst), 0);
        for cell in &w.cells.members {
            assert_eq!(generation(cell.load(Ordering::SeqCst)), 0);
        }
        w.replace_group([42; 7]).unwrap();
        assert_eq!(w.generation, 1);
        assert_eq!(r.read_all(), [42; 7]);
    }

    #[test]
    fn paused_extra_reader_prevents_rebase() {
        let (mut w, r) = new::<7, false>([3; 7]);
        w.replace_group([4; 7]).unwrap();
        let extra = r.clone();
        let ready = std::sync::Barrier::new(2);
        let resume = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                let first = extra.cells.members[0].load(Ordering::SeqCst);
                ready.wait();
                resume.wait();
                assert_eq!(first, extra.cells.members[0].load(Ordering::SeqCst));
                assert_eq!(extra.read_all(), [4; 7]);
            });
            ready.wait();
            let (reason, w, r) = match quiescent_rebase(w, r) {
                Err(error) => error,
                Ok(_) => panic!("paused extra reader must prevent rebase"),
            };
            assert_eq!(reason, RebaseError::ReadersRemain);
            assert_eq!(w.generation, 1);
            assert_eq!(r.read_all(), [4; 7]);
            resume.wait();
        });
    }

    #[test]
    fn rebase_rejects_different_group_and_pending_repair() {
        let (w, r) = new::<3, false>([0; 3]);
        let (_, other) = new::<3, false>([9; 3]);
        let (reason, mut w, other) = match quiescent_rebase(w, other) {
            Err(error) => error,
            Ok(_) => panic!("mismatched group must be rejected"),
        };
        assert_eq!(reason, RebaseError::DifferentGroup);
        assert_eq!(other.read_all(), [9; 3]);
        assert_eq!(r.read_all(), [0; 3]);
        let mut repair = w.begin_group([1, 2, 3]).unwrap();
        assert!(matches!(repair.step(), Some(Step::Install { .. })));
        std::mem::forget(repair);
        let (reason, w, r) = match quiescent_rebase(w, r) {
            Err(error) => error,
            Ok(_) => panic!("pending repair must be rejected"),
        };
        assert_eq!(reason, RebaseError::PendingRepair);
        assert!(w.pending);
        assert_eq!(r.read_all(), [0; 3]);
    }

    fn explicit_parameter_prefixes<const RA: bool>() {
        let (mut w, r) = new::<3, RA>([0; 3]);
        let mut expected = [0; 3];
        for epsilon in [1, 2, 3, 7] {
            for code in 0..64 {
                let next = [
                    (code & 3) as u16,
                    ((code >> 2) & 3) as u16,
                    ((code >> 4) & 3) as u16,
                ];
                let deltas: [u16; 3] = std::array::from_fn(|i| expected[i] ^ next[i]);
                let stores = if expected == next {
                    0
                } else {
                    1 + deltas.iter().filter(|&&delta| delta != epsilon).count()
                };
                let mut repair = w.begin_group_with_parameter(next, epsilon).unwrap();
                while let Some(step) = repair.step() {
                    if step == Step::Commit {
                        expected = next;
                    }
                    assert_eq!(r.read_all(), expected);
                }
                assert_eq!(repair.cost().stores, stores);
            }
        }
    }

    #[test]
    fn explicit_parameters_preserve_every_publication_prefix() {
        explicit_parameter_prefixes::<false>();
        explicit_parameter_prefixes::<true>();
    }

    #[test]
    fn zero_parameter_rejects_changes_but_noops_never_install() {
        let (mut w, r) = new::<7, true>([5; 7]);
        for epsilon in [0, 1, 17] {
            assert_eq!(
                w.replace_group_with_parameter([5; 7], epsilon)
                    .unwrap()
                    .stores,
                0
            );
            assert_eq!(w.generation, 0);
        }
        let before_members: [u64; 7] =
            std::array::from_fn(|i| r.cells.members[i].load(Ordering::SeqCst));
        assert_eq!(
            w.replace_group_with_parameter([6; 7], 0),
            Err(Error::ZeroParameter)
        );
        assert_eq!(w.generation, 0);
        assert!(!w.pending);
        assert_eq!(r.cells.group.load(Ordering::SeqCst), 0);
        for (cell, old) in r.cells.members.iter().zip(before_members) {
            assert_eq!(cell.load(Ordering::SeqCst), old);
        }
        assert_eq!(r.read_all(), [5; 7]);
        w.generation = MAX_GENERATION;
        assert_eq!(
            w.replace_group_with_parameter([6; 7], 1),
            Err(Error::GenerationExhausted)
        );
        assert_eq!(r.read_all(), [5; 7]);
        assert_eq!(
            w.replace_group_with_parameter([5; 7], 17).unwrap().stores,
            0
        );
    }

    #[test]
    fn uniform_request_works_even_with_a_different_kernel_parameter() {
        let (mut w, r) = new::<7, false>([0; 7]);
        assert_eq!(w.replace_group_with_parameter([3; 7], 1).unwrap().stores, 8);
        assert_eq!(r.read_all(), [3; 7]);
        assert_eq!(w.replace_group_with_parameter([0; 7], 3).unwrap().stores, 1);
        assert_eq!(r.read_all(), [0; 7]);
    }

    #[test]
    fn line_support_can_improve_while_word_support_increases() {
        use std::collections::BTreeSet;
        let (mut w, r) = new::<24, true>([0; 24]);
        let next: [u16; 24] =
            std::array::from_fn(|i| if i < 8 || i == 15 || i == 23 { 1 } else { 2 });
        let addresses: [usize; 24] =
            std::array::from_fn(|i| std::ptr::from_ref(&r.cells.members[i]) as usize);
        let group_address = std::ptr::from_ref(&r.cells.group) as usize;
        assert_eq!(addresses[0] % 64, 0);
        let mut expected = [0; 24];
        // Toggle between the same logical pair in the same physical allocation.
        // Both requests have exactly the same deltas and cell-to-line mapping.
        for (epsilon, target, expected_stores, expected_lines) in
            [(1, next, 15, 3), (2, [0; 24], 11, 4)]
        {
            let mut lines = BTreeSet::new();
            let mut repair = w.begin_group_with_parameter(target, epsilon).unwrap();
            while let Some(step) = repair.step() {
                match step {
                    Step::Install { member } => {
                        lines.insert(addresses[member] / 64);
                    }
                    Step::Commit => {
                        lines.insert(group_address / 64);
                        expected = target;
                    }
                }
                assert_eq!(r.read_all(), expected);
            }
            assert_eq!(repair.cost().stores, expected_stores);
            assert_eq!(lines.len(), expected_lines);
        }
    }
}
