//! Exact eight-entry pages for a finite interpolation experiment.
//!
//! This is a sequential storage *kernel*, not a TTL, transaction, persistence or
//! concurrency implementation. No novelty or performance claim is made here.
//! Keys are exact `u64` values, values are native and need not implement `Clone`.
//!
//! All variants accept an already computed hash. The caller must supply the same
//! hash for the same key on every call, including overwrites. Arbitrary collisions
//! between different keys are supported. Hash construction/security is outside
//! this experiment; timing must supply identical prehashes to all variants.
//!
//! `resident_bytes` includes the page object and requested table allocations. It
//! excludes allocator bookkeeping and allocations owned internally by `V`.
//! Diagnostics are compiled out unless the `diagnostics` feature is selected.

#![forbid(unsafe_code)]

use hashbrown::HashTable;
use std::mem::{replace, size_of, size_of_val};

pub const CAPACITY: usize = 8;
pub const MODULUS: u16 = 251;

/// An insertion rejected at capacity. The input remains owned by the caller.
#[derive(Debug, PartialEq, Eq)]
pub struct Full<V> {
    pub key: u64,
    pub prehash: u64,
    pub value: V,
}

/// A minimal monomorphized interface used by the experiment's matched controls.
pub trait Page<V>: Default {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn get(&self, key: u64, prehash: u64) -> Option<&V>;
    fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>>;
    fn remove(&mut self, key: u64, prehash: u64) -> Option<V>;
    fn resident_bytes(&self) -> usize;
    fn check_invariants(&self) -> Result<(), &'static str>;
}

// Structure-of-arrays storage is shared by the six fixed-page variants.
// The key scan therefore does not require dereferencing native payloads.
struct Slots<V> {
    keys: [u64; CAPACITY],
    hashes: [u64; CAPACITY],
    values: [Option<V>; CAPACITY],
    occupied: u8,
}

impl<V> Slots<V> {
    fn new() -> Self {
        Self {
            keys: [0; CAPACITY],
            hashes: [0; CAPACITY],
            values: std::array::from_fn(|_| None),
            occupied: 0,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.occupied.count_ones() as usize
    }

    #[inline]
    fn empty_slot(&self) -> Option<usize> {
        let free = !self.occupied;
        (free != 0).then(|| free.trailing_zeros() as usize)
    }

    #[inline]
    fn contains_slot(&self, slot: usize) -> bool {
        self.occupied & (1_u8 << slot) != 0
    }

    #[inline]
    fn find_scalar(&self, key: u64) -> Option<usize> {
        let mut live = self.occupied;
        while live != 0 {
            let slot = live.trailing_zeros() as usize;
            live &= live - 1;
            if self.keys[slot] == key {
                return Some(slot);
            }
        }
        None
    }

    #[inline]
    fn insert_at(&mut self, slot: usize, key: u64, prehash: u64, value: V) {
        debug_assert!(!self.contains_slot(slot));
        self.keys[slot] = key;
        self.hashes[slot] = prehash;
        self.values[slot] = Some(value);
        self.occupied |= 1 << slot;
    }

    #[inline]
    fn remove_at(&mut self, slot: usize) -> Option<V> {
        self.occupied &= !(1 << slot);
        self.values[slot].take()
    }

    fn check_invariants(&self) -> Result<(), &'static str> {
        for i in 0..CAPACITY {
            if self.contains_slot(i) != self.values[i].is_some() {
                return Err("occupied bit and native value disagree");
            }
            if self.contains_slot(i) {
                for j in 0..i {
                    if self.contains_slot(j) && self.keys[j] == self.keys[i] {
                        return Err("duplicate exact key");
                    }
                }
            }
        }
        Ok(())
    }
}

#[inline]
pub fn residue(prehash: u64) -> u8 {
    (prehash % u64::from(MODULUS)) as u8
}

#[inline]
fn add(a: u8, b: u8) -> u8 {
    let value = u16::from(a) + u16::from(b);
    if value >= MODULUS {
        (value - MODULUS) as u8
    } else {
        value as u8
    }
}

#[inline]
fn sub(a: u8, b: u8) -> u8 {
    if a >= b {
        a - b
    } else {
        (u16::from(a) + MODULUS - u16::from(b)) as u8
    }
}

#[inline]
fn mul(a: u8, b: u8) -> u8 {
    (u16::from(a) * u16::from(b) % MODULUS) as u8
}

const fn inverse_table() -> [u8; MODULUS as usize] {
    let mut inverses = [0; MODULUS as usize];
    inverses[1] = 1;
    let mut i = 2;
    while i < MODULUS as usize {
        inverses[i] = (MODULUS as usize
            - (MODULUS as usize / i) * inverses[MODULUS as usize % i] as usize % MODULUS as usize)
            as u8;
        i += 1;
    }
    inverses
}

const INVERSES: [u8; MODULUS as usize] = inverse_table();

#[inline]
fn inverse(nonzero: u8) -> u8 {
    debug_assert_ne!(nonzero, 0);
    INVERSES[usize::from(nonzero)]
}

/// Evaluate coefficients in ascending degree order. An empty polynomial is zero.
#[inline]
fn evaluate(coefficients: &[u8], x: u8) -> u8 {
    let Some((&leading, rest)) = coefficients.split_last() else {
        return 0;
    };
    let mut value = leading;
    for &coefficient in rest.iter().rev() {
        value = add(mul(value, x), coefficient);
    }
    value
}

fn divide_by_root(p: &[u8; CAPACITY + 1], degree: usize, root: u8) -> [u8; CAPACITY + 1] {
    debug_assert!((1..=CAPACITY).contains(&degree));
    let mut quotient = [0; CAPACITY + 1];
    quotient[degree - 1] = p[degree];
    for i in (1..degree).rev() {
        quotient[i - 1] = add(p[i], mul(root, quotient[i]));
    }
    debug_assert_eq!(add(p[0], mul(root, quotient[0])), 0);
    quotient
}

#[inline]
fn byte_at(bytes: u64, slot: usize) -> u8 {
    (bytes >> (slot * 8)) as u8
}

#[inline]
fn set_byte(bytes: &mut u64, slot: usize, byte: u8) {
    let shift = slot * 8;
    *bytes = (*bytes & !(0xff_u64 << shift)) | (u64::from(byte) << shift);
}

/// A copy of all algebraic routing metadata, for independent finite analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metadata {
    pub characteristic: [u8; CAPACITY + 1],
    pub locator: [u8; CAPACITY],
    pub roots: u8,
    pub occupied_mask: u8,
    pub representative_mask: u8,
    /// Bits mark representatives whose residues have at least two exact keys.
    pub collision_mask: u8,
    /// Slot zero is the low byte; unoccupied slots contain zero.
    pub residues: u64,
}

/// Metadata-maintenance work only: excludes the initial exact-key lookup,
/// native payload operations, and any explicit diagnostic invariant checks.
/// All fields and counter increments are absent in builds without `diagnostics`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdateStats {
    pub distinct_root_insertions: u64,
    pub distinct_root_removals: u64,
    pub representative_changes: u64,
    pub collision_insertions: u64,
    pub residue_slot_checks: u64,
    pub metadata_multiplications: u64,
    pub modular_inversions: u64,
}

/// Characteristic polynomial P and interpolation locator Q over F_251.
///
/// At each distinct live residue r, P(r)=0 and Q(r)=representative_slot+1.
/// Representatives persist until removed; insertion/removal never relocates a
/// different value. Queries inspect only Q; exact keys reject nonroot outputs.
/// Residue collisions have an exact fallback confined to matching residues.
pub struct AlgebraPage<V> {
    slots: Slots<V>,
    p: [u8; CAPACITY + 1],
    q: [u8; CAPACITY],
    residues: u64,
    roots: u8,
    representatives: u8,
    collisions: u8,
    #[cfg(feature = "diagnostics")]
    stats: UpdateStats,
}

impl<V> Default for AlgebraPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> AlgebraPage<V> {
    pub fn new() -> Self {
        let mut p = [0; CAPACITY + 1];
        p[0] = 1;
        Self {
            slots: Slots::new(),
            p,
            q: [0; CAPACITY],
            residues: 0,
            roots: 0,
            representatives: 0,
            collisions: 0,
            #[cfg(feature = "diagnostics")]
            stats: UpdateStats::default(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.slots.occupied == 0
    }

    /// The field-valued output, including outputs outside the slot-label range.
    #[inline]
    pub fn locator_label(&self, prehash: u64) -> u8 {
        evaluate(&self.q[..usize::from(self.roots)], residue(prehash))
    }

    #[inline]
    fn find_slot(&self, key: u64, prehash: u64) -> Option<usize> {
        let r = residue(prehash);
        let label = evaluate(&self.q[..usize::from(self.roots)], r);
        self.slot_for_label(key, r, label)
    }

    #[inline]
    fn slot_for_label(&self, key: u64, r: u8, label: u8) -> Option<usize> {
        if label == 0 || usize::from(label) > CAPACITY {
            return None;
        }
        let slot = usize::from(label - 1);
        let bit = 1 << slot;
        // A nonroot may evaluate to an occupied nonrepresentative label.
        // Reject it before reading keys or native payload storage.
        if self.representatives & bit == 0 {
            return None;
        }
        if self.slots.keys[slot] == key {
            return Some(slot);
        }
        if self.collisions & bit == 0 {
            return None;
        }
        let mut remaining = self.slots.occupied & !bit;
        while remaining != 0 {
            let next = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            if byte_at(self.residues, next) == r && self.slots.keys[next] == key {
                return Some(next);
            }
        }
        None
    }

    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.slots.values[self.find_slot(key, prehash)?].as_ref()
    }

    /// The current physical slot. Stable while the entry remains in this page.
    pub fn slot_of(&self, key: u64, prehash: u64) -> Option<usize> {
        self.find_slot(key, prehash)
    }

    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        if let Some(slot) = self.find_slot(key, prehash) {
            debug_assert_eq!(
                self.slots.hashes[slot], prehash,
                "prehash changed for a live key"
            );
            return Ok(self.slots.values[slot].replace(value));
        }
        let Some(slot) = self.slots.empty_slot() else {
            return Err(Full {
                key,
                prehash,
                value,
            });
        };
        let r = residue(prehash);
        let mut representatives = self.representatives;
        let mut existing = None;
        #[cfg(feature = "diagnostics")]
        let mut checks = 0_u64;
        while representatives != 0 {
            let representative = representatives.trailing_zeros() as usize;
            representatives &= representatives - 1;
            #[cfg(feature = "diagnostics")]
            {
                checks += 1;
            }
            if byte_at(self.residues, representative) == r {
                existing = Some(representative);
                break;
            }
        }
        #[cfg(feature = "diagnostics")]
        let mut work = UpdateStats {
            residue_slot_checks: checks,
            ..UpdateStats::default()
        };
        if let Some(representative) = existing {
            self.collisions |= 1 << representative;
            #[cfg(feature = "diagnostics")]
            {
                work.collision_insertions = 1;
            }
        } else {
            let degree = usize::from(self.roots);
            let denominator = evaluate(&self.p[..=degree], r);
            let delta = sub((slot + 1) as u8, evaluate(&self.q[..degree], r));
            let factor = mul(delta, inverse(denominator));
            // Q' = Q + ((label-Q(r))/P(r)) P.
            for i in 0..=degree {
                self.q[i] = add(self.q[i], mul(factor, self.p[i]));
            }
            // P' = (X-r) P, descending so old coefficients remain available.
            self.p[degree + 1] = self.p[degree];
            for i in (1..=degree).rev() {
                self.p[i] = sub(self.p[i - 1], mul(r, self.p[i]));
            }
            self.p[0] = sub(0, mul(r, self.p[0]));
            self.roots += 1;
            self.representatives |= 1 << slot;
            #[cfg(feature = "diagnostics")]
            {
                work.distinct_root_insertions = 1;
                work.modular_inversions = 1;
                work.metadata_multiplications = (3 * degree + 3 + degree.saturating_sub(1)) as u64;
            }
        }
        self.slots.insert_at(slot, key, prehash, value);
        set_byte(&mut self.residues, slot, r);
        #[cfg(feature = "diagnostics")]
        self.record(work);
        Ok(None)
    }

    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        let slot = self.find_slot(key, prehash)?;
        let r = byte_at(self.residues, slot);
        let bit = 1 << slot;
        let removed = self.slots.remove_at(slot);
        set_byte(&mut self.residues, slot, 0);

        let mut same_residue = 0_u8;
        let mut remaining = self.slots.occupied;
        #[cfg(feature = "diagnostics")]
        let mut checks = 0;
        while remaining != 0 {
            let next = remaining.trailing_zeros() as usize;
            remaining &= remaining - 1;
            #[cfg(feature = "diagnostics")]
            {
                checks += 1;
            }
            if byte_at(self.residues, next) == r {
                same_residue |= 1 << next;
            }
        }
        #[cfg(feature = "diagnostics")]
        let mut work = UpdateStats {
            residue_slot_checks: checks,
            ..UpdateStats::default()
        };
        if same_residue == 0 {
            debug_assert_ne!(self.representatives & bit, 0);
            let degree = usize::from(self.roots);
            let quotient = divide_by_root(&self.p, degree, r);
            // deg Q < degree, so monic remainder needs one coefficient sweep.
            let leading = self.q[degree - 1];
            for (i, &coefficient) in quotient.iter().enumerate().take(degree) {
                self.q[i] = sub(self.q[i], mul(leading, coefficient));
            }
            self.p = quotient;
            self.roots -= 1;
            self.representatives &= !bit;
            self.collisions &= !bit;
            #[cfg(feature = "diagnostics")]
            {
                work.distinct_root_removals = 1;
                work.metadata_multiplications = (2 * degree - 1) as u64;
            }
        } else if self.representatives & bit != 0 {
            let successor = same_residue.trailing_zeros() as usize;
            let successor_bit = 1 << successor;
            let degree = usize::from(self.roots);
            let cofactor = divide_by_root(&self.p, degree, r);
            let denominator = evaluate(&cofactor[..degree], r);
            let delta = sub((successor + 1) as u8, (slot + 1) as u8);
            let factor = mul(delta, inverse(denominator));
            // The cofactor is zero at every other root, preserving their labels.
            for (i, &coefficient) in cofactor.iter().enumerate().take(degree) {
                self.q[i] = add(self.q[i], mul(factor, coefficient));
            }
            self.representatives = (self.representatives & !bit) | successor_bit;
            self.collisions &= !bit;
            if same_residue.count_ones() > 1 {
                self.collisions |= successor_bit;
            }
            #[cfg(feature = "diagnostics")]
            {
                work.representative_changes = 1;
                work.modular_inversions = 1;
                work.metadata_multiplications = (3 * degree - 1) as u64;
            }
        } else if same_residue.count_ones() == 1 {
            // Only the representative remains; its bit is the unique live bit.
            self.collisions &= !same_residue;
        }
        #[cfg(feature = "diagnostics")]
        self.record(work);
        removed
    }

    #[inline]
    #[cfg(feature = "diagnostics")]
    fn record(&mut self, work: UpdateStats) {
        self.stats.distinct_root_insertions += work.distinct_root_insertions;
        self.stats.distinct_root_removals += work.distinct_root_removals;
        self.stats.representative_changes += work.representative_changes;
        self.stats.collision_insertions += work.collision_insertions;
        self.stats.residue_slot_checks += work.residue_slot_checks;
        self.stats.metadata_multiplications += work.metadata_multiplications;
        self.stats.modular_inversions += work.modular_inversions;
    }

    pub fn stats(&self) -> UpdateStats {
        #[cfg(feature = "diagnostics")]
        {
            self.stats
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            UpdateStats::default()
        }
    }

    pub fn metadata(&self) -> Metadata {
        Metadata {
            characteristic: self.p,
            locator: self.q,
            roots: self.roots,
            occupied_mask: self.slots.occupied,
            representative_mask: self.representatives,
            collision_mask: self.collisions,
            residues: self.residues,
        }
    }

    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }

    /// Exact finite certificate checks, deliberately outside production paths.
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.slots.check_invariants()?;
        let degree = usize::from(self.roots);
        if degree > CAPACITY || self.representatives.count_ones() as usize != degree {
            return Err("root count and representative count disagree");
        }
        if self.representatives & !self.slots.occupied != 0 {
            return Err("unoccupied representative");
        }
        if self.collisions & !self.representatives != 0 {
            return Err("collision bit outside representatives");
        }
        if self.p[degree] != 1
            || self.p[degree + 1..].iter().any(|&x| x != 0)
            || self.q[degree..].iter().any(|&x| x != 0)
            || self
                .p
                .iter()
                .chain(&self.q)
                .any(|&x| u16::from(x) >= MODULUS)
        {
            return Err("invalid coefficient, degree or monicity");
        }
        for r in 0..MODULUS as u8 {
            let mut matches = 0_u8;
            for slot in 0..CAPACITY {
                if self.slots.contains_slot(slot) {
                    if byte_at(self.residues, slot) != residue(self.slots.hashes[slot]) {
                        return Err("stored residue differs from supplied hash");
                    }
                    if byte_at(self.residues, slot) == r {
                        matches |= 1 << slot;
                    }
                } else if byte_at(self.residues, slot) != 0 {
                    return Err("unoccupied residue byte is not zero");
                }
            }
            if (evaluate(&self.p[..=degree], r) == 0) != (matches != 0) {
                return Err("characteristic roots differ from live residues");
            }
            if matches != 0 {
                let representatives = self.representatives & matches;
                if representatives.count_ones() != 1 {
                    return Err("a residue lacks a unique representative");
                }
                let representative = representatives.trailing_zeros() as usize;
                if evaluate(&self.q[..degree], r) != (representative + 1) as u8 {
                    return Err("locator does not return the representative");
                }
                if (self.collisions & representatives != 0) != (matches.count_ones() > 1) {
                    return Err("collision bit differs from exact residue count");
                }
            }
        }
        for slot in 0..CAPACITY {
            if self.slots.contains_slot(slot)
                && self.find_slot(self.slots.keys[slot], self.slots.hashes[slot]) != Some(slot)
            {
                return Err("a live exact key cannot be located");
            }
        }
        Ok(())
    }
}

/// C1 with its predicted representative's cached residue checked before keys.
///
/// This read-path ablation has exactly the inner page's storage and mutations.
/// The selected-lane residue guard rejects every absent residue without tuning.
#[repr(transparent)]
pub struct GuardedAlgebraPage<V> {
    inner: AlgebraPage<V>,
}

impl<V> Default for GuardedAlgebraPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> GuardedAlgebraPage<V> {
    pub fn new() -> Self {
        Self {
            inner: AlgebraPage::new(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    #[inline]
    pub fn locator_label(&self, prehash: u64) -> u8 {
        self.inner.locator_label(prehash)
    }

    #[inline]
    fn guarded_label(&self, r: u8) -> Option<u8> {
        let label = evaluate(&self.inner.q[..usize::from(self.inner.roots)], r);
        if label == 0 || usize::from(label) > CAPACITY {
            return None;
        }
        let slot = usize::from(label - 1);
        if self.inner.representatives & (1 << slot) == 0 || byte_at(self.inner.residues, slot) != r
        {
            return None;
        }
        Some(label)
    }

    #[inline]
    fn find_slot(&self, key: u64, prehash: u64) -> Option<usize> {
        let r = residue(prehash);
        let label = self.guarded_label(r)?;
        self.inner.slot_for_label(key, r, label)
    }

    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.inner.slots.values[self.find_slot(key, prehash)?].as_ref()
    }

    pub fn slot_of(&self, key: u64, prehash: u64) -> Option<usize> {
        self.find_slot(key, prehash)
    }

    #[inline]
    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        self.inner.insert(key, prehash, value)
    }

    #[inline]
    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        self.inner.remove(key, prehash)
    }

    pub fn metadata(&self) -> Metadata {
        self.inner.metadata()
    }

    pub fn stats(&self) -> UpdateStats {
        self.inner.stats()
    }

    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }

    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.inner.check_invariants()
    }
}

/// Selector work, present only in a separate diagnostics build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TuningStats {
    pub retunes: u64,
    pub nonroot_inversions: u64,
    pub histogram_increments: u64,
    pub metadata_multiplications: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TunedMetadata {
    pub base: Metadata,
    pub locator: [u8; CAPACITY + 1],
    /// Zero for the zero polynomial; otherwise its actual degree plus one.
    pub coefficient_count: u8,
    pub selected_c: u8,
    /// Exact count among the 251 field inputs, excluding live roots.
    pub false_representative_preimages: u16,
}

/// Q+cP selected by exhaustive finite-field counting to reject negative inputs.
///
/// For m distinct roots, the selected polynomial has at most m-1 nonroot
/// preimages of valid representative labels. It is exact only because a full
/// key comparison and residue-collision fallback finish every lookup. The
/// selector's complete cost is charged on mutations that change P or Q.
pub struct TunedPage<V> {
    inner: AlgebraPage<V>,
    q: [u8; CAPACITY + 1],
    coefficient_count: u8,
    selected_c: u8,
    false_preimages: u16,
    #[cfg(feature = "diagnostics")]
    tuning_stats: TuningStats,
}

impl<V> Default for TunedPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> TunedPage<V> {
    pub fn new() -> Self {
        Self {
            inner: AlgebraPage::new(),
            q: [0; CAPACITY + 1],
            coefficient_count: 0,
            selected_c: 0,
            false_preimages: 0,
            #[cfg(feature = "diagnostics")]
            tuning_stats: TuningStats::default(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    #[inline]
    pub fn locator_label(&self, prehash: u64) -> u8 {
        evaluate(
            &self.q[..usize::from(self.coefficient_count)],
            residue(prehash),
        )
    }

    #[inline]
    fn find_slot(&self, key: u64, prehash: u64) -> Option<usize> {
        let r = residue(prehash);
        let label = evaluate(&self.q[..usize::from(self.coefficient_count)], r);
        self.inner.slot_for_label(key, r, label)
    }

    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.inner.slots.values[self.find_slot(key, prehash)?].as_ref()
    }

    pub fn slot_of(&self, key: u64, prehash: u64) -> Option<usize> {
        self.find_slot(key, prehash)
    }

    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        let before = (self.inner.roots, self.inner.representatives);
        let result = self.inner.insert(key, prehash, value);
        // Single-entry mutations change P iff they change its degree, and
        // change Q otherwise iff a representative's label changes.
        if before != (self.inner.roots, self.inner.representatives) {
            self.retune();
        }
        result
    }

    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        let before = (self.inner.roots, self.inner.representatives);
        let result = self.inner.remove(key, prehash);
        if before != (self.inner.roots, self.inner.representatives) {
            self.retune();
        }
        result
    }

    fn retune(&mut self) {
        #[cfg(feature = "diagnostics")]
        {
            self.tuning_stats.retunes += 1;
        }
        let degree = usize::from(self.inner.roots);
        if degree == 0 {
            self.q = [0; CAPACITY + 1];
            self.coefficient_count = 0;
            self.selected_c = 0;
            self.false_preimages = 0;
            return;
        }
        if degree <= 2 {
            self.q = [0; CAPACITY + 1];
            self.coefficient_count = 2;
            self.false_preimages = 0;
            if degree == 1 {
                // Q is constant. Every nonzero c gives an affine bijection,
                // so c=1 is the first minimum; Q+P needs only one addition.
                self.selected_c = 1;
                self.q[0] = add(self.inner.q[0], self.inner.p[0]);
                self.q[1] = 1;
            } else {
                // Two distinct labels make Q itself an affine bijection.
                // Its c=0 already has no false representative preimages.
                self.selected_c = 0;
                self.q[..2].copy_from_slice(&self.inner.q[..2]);
            }
            return;
        }

        // Each nonroot x and valid label s identifies exactly one bad c:
        // (s-Q(x))/P(x). This counts every false representative preimage once.
        let mut histogram = [0_u16; MODULUS as usize];
        for x in 0..MODULUS as u8 {
            let px = evaluate(&self.inner.p[..=degree], x);
            if px == 0 {
                continue;
            }
            let qx = evaluate(&self.inner.q[..degree], x);
            let inverse_px = inverse(px);
            let mut representatives = self.inner.representatives;
            while representatives != 0 {
                let slot = representatives.trailing_zeros() as usize;
                representatives &= representatives - 1;
                let c = mul(sub((slot + 1) as u8, qx), inverse_px);
                histogram[usize::from(c)] += 1;
            }
        }
        let mut selected = 0;
        for c in 1..MODULUS as usize {
            if histogram[c] < histogram[selected] {
                selected = c;
            }
        }
        self.selected_c = selected as u8;
        self.false_preimages = histogram[selected];
        self.q = [0; CAPACITY + 1];
        for i in 0..=degree {
            let q = self.inner.q.get(i).copied().unwrap_or(0);
            self.q[i] = add(q, mul(self.selected_c, self.inner.p[i]));
        }
        let mut count = degree + 1;
        while count != 0 && self.q[count - 1] == 0 {
            count -= 1;
        }
        self.coefficient_count = count as u8;
        #[cfg(feature = "diagnostics")]
        {
            let nonroots = MODULUS as usize - degree;
            self.tuning_stats.nonroot_inversions += nonroots as u64;
            self.tuning_stats.histogram_increments += (nonroots * degree) as u64;
            self.tuning_stats.metadata_multiplications +=
                (MODULUS as usize * degree + nonroots * (2 * degree - 1) + degree + 1) as u64;
        }
    }

    /// Base P/Q metadata, before the Q+cP change of representative polynomial.
    pub fn metadata(&self) -> Metadata {
        self.inner.metadata()
    }

    pub fn tuned_metadata(&self) -> TunedMetadata {
        TunedMetadata {
            base: self.inner.metadata(),
            locator: self.q,
            coefficient_count: self.coefficient_count,
            selected_c: self.selected_c,
            false_representative_preimages: self.false_preimages,
        }
    }

    pub fn stats(&self) -> UpdateStats {
        self.inner.stats()
    }

    pub fn tuning_stats(&self) -> TuningStats {
        #[cfg(feature = "diagnostics")]
        {
            self.tuning_stats
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            TuningStats::default()
        }
    }

    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }

    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.inner.check_invariants()?;
        let degree = usize::from(self.inner.roots);
        let count = usize::from(self.coefficient_count);
        if count > CAPACITY + 1
            || count > degree + 1
            || self.q[count..].iter().any(|&coefficient| coefficient != 0)
            || (count != 0 && self.q[count - 1] == 0)
            || self
                .q
                .iter()
                .any(|&coefficient| u16::from(coefficient) >= MODULUS)
            || u16::from(self.selected_c) >= MODULUS
        {
            return Err("invalid or untrimmed tuned locator");
        }
        if degree == 0 {
            if count != 0 || self.selected_c != 0 || self.false_preimages != 0 {
                return Err("nonempty tuned metadata for empty page");
            }
            return Ok(());
        }
        let mut false_preimages = 0_u16;
        for x in 0..MODULUS as u8 {
            let px = evaluate(&self.inner.p[..=degree], x);
            let qx = evaluate(&self.inner.q[..degree], x);
            let label = evaluate(&self.q[..count], x);
            if label != add(qx, mul(self.selected_c, px)) {
                return Err("tuned locator differs from Q+cP");
            }
            if label != 0
                && usize::from(label) <= CAPACITY
                && self.inner.representatives & (1 << (label - 1)) != 0
                && px != 0
            {
                false_preimages += 1;
            }
        }
        if false_preimages != self.false_preimages || usize::from(false_preimages) >= degree {
            return Err("tuned representative preimage bound failed");
        }
        for slot in 0..CAPACITY {
            if self.inner.slots.contains_slot(slot)
                && self.find_slot(self.inner.slots.keys[slot], self.inner.slots.hashes[slot])
                    != Some(slot)
            {
                return Err("tuned locator cannot find a live exact key");
            }
        }
        Ok(())
    }
}

/// Exact contiguous full-key scan, without hash or polynomial arithmetic.
pub struct ScalarPage<V> {
    slots: Slots<V>,
}

impl<V> Default for ScalarPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> ScalarPage<V> {
    pub fn new() -> Self {
        Self {
            slots: Slots::new(),
        }
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.slots.occupied == 0
    }
    #[inline]
    pub fn get(&self, key: u64, _prehash: u64) -> Option<&V> {
        self.slots.values[self.slots.find_scalar(key)?].as_ref()
    }
    pub fn slot_of(&self, key: u64, _prehash: u64) -> Option<usize> {
        self.slots.find_scalar(key)
    }
    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        if let Some(slot) = self.slots.find_scalar(key) {
            debug_assert_eq!(
                self.slots.hashes[slot], prehash,
                "prehash changed for a live key"
            );
            return Ok(self.slots.values[slot].replace(value));
        }
        let Some(slot) = self.slots.empty_slot() else {
            return Err(Full {
                key,
                prehash,
                value,
            });
        };
        self.slots.insert_at(slot, key, prehash, value);
        Ok(None)
    }
    pub fn remove(&mut self, key: u64, _prehash: u64) -> Option<V> {
        let slot = self.slots.find_scalar(key)?;
        self.slots.remove_at(slot)
    }
    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.slots.check_invariants()
    }
}

/// High bits marking potential zero bytes. The subtraction can mark an
/// additional adjacent byte through a borrow, but never misses a zero byte.
/// Callers must verify the exact key and occupancy for every candidate.
#[inline]
pub fn swar_zero_candidates(x: u64) -> u64 {
    x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080
}

/// An eight-bit tag per slot, packed in one u64; exact full keys finish lookup.
pub struct SwarPage<V> {
    slots: Slots<V>,
    tags: u64,
}

impl<V> Default for SwarPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> SwarPage<V> {
    pub fn new() -> Self {
        Self {
            slots: Slots::new(),
            tags: 0,
        }
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.slots.occupied == 0
    }
    #[inline]
    fn find_slot(&self, key: u64, prehash: u64) -> Option<usize> {
        let tag = prehash >> 56;
        let repeated = tag * 0x0101_0101_0101_0101;
        let mut candidates = swar_zero_candidates(self.tags ^ repeated);
        while candidates != 0 {
            let slot = candidates.trailing_zeros() as usize / 8;
            candidates &= candidates - 1;
            if self.slots.contains_slot(slot) && self.slots.keys[slot] == key {
                return Some(slot);
            }
        }
        None
    }
    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.slots.values[self.find_slot(key, prehash)?].as_ref()
    }
    pub fn slot_of(&self, key: u64, prehash: u64) -> Option<usize> {
        self.find_slot(key, prehash)
    }
    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        if let Some(slot) = self.find_slot(key, prehash) {
            debug_assert_eq!(
                self.slots.hashes[slot], prehash,
                "prehash changed for a live key"
            );
            return Ok(self.slots.values[slot].replace(value));
        }
        let Some(slot) = self.slots.empty_slot() else {
            return Err(Full {
                key,
                prehash,
                value,
            });
        };
        self.slots.insert_at(slot, key, prehash, value);
        set_byte(&mut self.tags, slot, (prehash >> 56) as u8);
        Ok(None)
    }
    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        let slot = self.find_slot(key, prehash)?;
        set_byte(&mut self.tags, slot, 0);
        self.slots.remove_at(slot)
    }
    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.slots.check_invariants()?;
        for slot in 0..CAPACITY {
            let expected = if self.slots.contains_slot(slot) {
                (self.slots.hashes[slot] >> 56) as u8
            } else {
                0
            };
            if byte_at(self.tags, slot) != expected {
                return Err("tag differs from stored hash");
            }
        }
        Ok(())
    }
}

/// The same SWAR page with tags matched to the algebraic F_251 residues.
///
/// Its sole inner field keeps the original SWAR layout. Every keyed call maps
/// the supplied prehash to `(prehash % 251) << 56` so the high-byte tag is exactly
/// the algebraic residue. This is a control transformation, not a hash function.
#[repr(transparent)]
pub struct ResidueSwarPage<V> {
    inner: SwarPage<V>,
}

impl<V> Default for ResidueSwarPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> ResidueSwarPage<V> {
    pub fn new() -> Self {
        Self {
            inner: SwarPage::new(),
        }
    }

    #[inline]
    fn tag_hash(prehash: u64) -> u64 {
        u64::from(residue(prehash)) << 56
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.inner.get(key, Self::tag_hash(prehash))
    }

    pub fn slot_of(&self, key: u64, prehash: u64) -> Option<usize> {
        self.inner.slot_of(key, Self::tag_hash(prehash))
    }

    #[inline]
    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        self.inner
            .insert(key, Self::tag_hash(prehash), value)
            .map_err(|full| Full {
                key: full.key,
                prehash,
                value: full.value,
            })
    }

    #[inline]
    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        self.inner.remove(key, Self::tag_hash(prehash))
    }

    pub fn resident_bytes(&self) -> usize {
        size_of_val(self)
    }

    pub fn check_invariants(&self) -> Result<(), &'static str> {
        self.inner.check_invariants()
    }
}

struct HashedEntry<V> {
    key: u64,
    prehash: u64,
    value: V,
}

/// Hashbrown's safe raw-hash HashTable interface, capped at the same eight keys.
/// Allocation is performed at construction and included in resident byte counts.
pub struct HashbrownPage<V> {
    table: HashTable<HashedEntry<V>>,
}

impl<V> Default for HashbrownPage<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> HashbrownPage<V> {
    pub fn new() -> Self {
        Self {
            table: HashTable::with_capacity(CAPACITY),
        }
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.table.len()
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }
    #[inline]
    pub fn get(&self, key: u64, prehash: u64) -> Option<&V> {
        self.table
            .find(prehash, |entry| entry.key == key)
            .map(|entry| &entry.value)
    }
    pub fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
        if let Some(entry) = self.table.find_mut(prehash, |entry| entry.key == key) {
            debug_assert_eq!(entry.prehash, prehash, "prehash changed for a live key");
            return Ok(Some(replace(&mut entry.value, value)));
        }
        if self.len() == CAPACITY {
            return Err(Full {
                key,
                prehash,
                value,
            });
        }
        self.table.insert_unique(
            prehash,
            HashedEntry {
                key,
                prehash,
                value,
            },
            |entry| entry.prehash,
        );
        Ok(None)
    }
    pub fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
        self.table
            .find_entry(prehash, |entry| entry.key == key)
            .ok()
            .map(|entry| entry.remove().0.value)
    }
    pub fn resident_bytes(&self) -> usize {
        size_of_val(self) + self.table.allocation_size()
    }
    pub fn allocated_bytes(&self) -> usize {
        self.table.allocation_size()
    }
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        if self.len() > CAPACITY {
            return Err("control exceeded page capacity");
        }
        for entry in &self.table {
            if self
                .table
                .iter()
                .filter(|other| other.key == entry.key)
                .count()
                != 1
            {
                return Err("duplicate exact key");
            }
            if self.get(entry.key, entry.prehash).is_none() {
                return Err("live key cannot be located");
            }
        }
        if self.resident_bytes() < size_of::<Self>() {
            return Err("resident byte count underflow");
        }
        Ok(())
    }
}

macro_rules! impl_page {
    ($page:ident) => {
        impl<V> Page<V> for $page<V> {
            #[inline]
            fn len(&self) -> usize {
                self.len()
            }
            #[inline]
            fn get(&self, key: u64, prehash: u64) -> Option<&V> {
                self.get(key, prehash)
            }
            #[inline]
            fn insert(&mut self, key: u64, prehash: u64, value: V) -> Result<Option<V>, Full<V>> {
                self.insert(key, prehash, value)
            }
            #[inline]
            fn remove(&mut self, key: u64, prehash: u64) -> Option<V> {
                self.remove(key, prehash)
            }
            fn resident_bytes(&self) -> usize {
                self.resident_bytes()
            }
            fn check_invariants(&self) -> Result<(), &'static str> {
                self.check_invariants()
            }
        }
    };
}
impl_page!(AlgebraPage);
impl_page!(GuardedAlgebraPage);
impl_page!(TunedPage);
impl_page!(ScalarPage);
impl_page!(SwarPage);
impl_page!(ResidueSwarPage);
impl_page!(HashbrownPage);

#[cfg(test)]
mod field_tests {
    use super::*;

    #[test]
    fn exhaustive_field_arithmetic_and_inverses() {
        for a in 0..MODULUS as u8 {
            for b in 0..MODULUS as u8 {
                assert_eq!(
                    u16::from(add(a, b)),
                    (u16::from(a) + u16::from(b)) % MODULUS
                );
                assert_eq!(
                    u16::from(sub(a, b)),
                    (u16::from(a) + MODULUS - u16::from(b)) % MODULUS
                );
                assert_eq!(u16::from(mul(a, b)), u16::from(a) * u16::from(b) % MODULUS);
            }
            if a != 0 {
                assert_eq!(mul(a, inverse(a)), 1);
            }
        }
    }

    #[test]
    fn guarded_read_path_accepts_exactly_live_residues_and_native_collision_keys() {
        #[derive(Debug, PartialEq)]
        struct Native(u64);

        let mut guarded = GuardedAlgebraPage::new();
        let mut scalar = ScalarPage::new();
        let hashes = [0, 251, 1, 252, 249, 500, 250, 501];
        for (key, &hash) in hashes.iter().enumerate() {
            assert_eq!(
                guarded.insert(key as u64, hash, Native(key as u64)),
                Ok(None)
            );
            assert_eq!(
                scalar.insert(key as u64, hash, Native(key as u64)),
                Ok(None)
            );
        }
        for deleted in 0..=CAPACITY {
            for r in 0..MODULUS as u8 {
                let live_residue = hashes[deleted..].iter().any(|&hash| residue(hash) == r);
                assert_eq!(guarded.guarded_label(r).is_some(), live_residue);
                assert_eq!(
                    guarded.get(u64::MAX, u64::from(r)),
                    scalar.get(u64::MAX, u64::from(r))
                );
            }
            for (key, &hash) in hashes.iter().enumerate() {
                assert_eq!(guarded.get(key as u64, hash), scalar.get(key as u64, hash));
            }
            guarded.check_invariants().unwrap();
            assert_eq!(guarded.resident_bytes(), size_of::<AlgebraPage<Native>>());
            if deleted < CAPACITY {
                assert_eq!(
                    guarded.remove(deleted as u64, hashes[deleted]),
                    scalar.remove(deleted as u64, hashes[deleted])
                );
            }
        }
    }
}
