//! Finite, sequential word-code experiments. Not a general state engine.
//!
//! Positions are fixed k-subsets of a 2k-element universe. Values form the
//! XOR group of u64 words. Construction and address-support storage are charged
//! separately. No API here supplies TTL, concurrency, native borrowed values,
//! arbitrary-key lookup, or persistence. See ../MODEL.md for proofs and scope.
#![forbid(unsafe_code)]

use std::mem::size_of;

/// Fixed support matrices. Small bounds are deliberate experimental scope.
#[derive(Debug)]
pub struct Shape {
    pub k: u32,
    pub d: u32,
    pub slots: Vec<u32>,
    pub hint_masks: Vec<u32>,
    pub writes: Vec<Vec<usize>>,
    pub reads_hint: Vec<Vec<usize>>,
    pub reads_data: Vec<Vec<usize>>,
}

impl Shape {
    pub fn new(k: u32, d: u32) -> Self {
        assert!((1..=6).contains(&k) && d < k);
        let masks = 0..(1_u32 << (2 * k));
        let slots: Vec<_> = masks.clone().filter(|x| x.count_ones() == k).collect();
        let hint_masks: Vec<_> = masks.filter(|x| x.count_ones() <= d).collect();
        let writes = slots
            .iter()
            .map(|s| {
                hint_masks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, u)| (s & u == 0).then_some(i))
                    .collect()
            })
            .collect();
        let reads_hint = slots
            .iter()
            .map(|s| {
                hint_masks
                    .iter()
                    .enumerate()
                    .filter_map(|(i, u)| (s & u == *u).then_some(i))
                    .collect()
            })
            .collect();
        let reads_data = slots
            .iter()
            .map(|s| {
                slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        let j = (s & !t).count_ones();
                        (j > d && binomial_odd(j - 1, d)).then_some(i)
                    })
                    .collect()
            })
            .collect();
        Self {
            k,
            d,
            slots,
            hint_masks,
            writes,
            reads_hint,
            reads_data,
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Coefficient of a pending delta in the hints used by this query.
    pub fn pending_coefficient(&self, query: usize, changed: usize) -> bool {
        let j = (self.slots[query] & !self.slots[changed]).count_ones();
        j == 0 || (j > self.d && binomial_odd(j - 1, self.d))
    }

    /// Exact Vec capacities + struct size, excluding allocator metadata/rounding.
    pub fn owned_capacity_bytes(&self) -> usize {
        fn nested(v: &Vec<Vec<usize>>) -> usize {
            v.capacity() * size_of::<Vec<usize>>()
                + v.iter()
                    .map(|r| r.capacity() * size_of::<usize>())
                    .sum::<usize>()
        }
        size_of::<Self>()
            + (self.slots.capacity() + self.hint_masks.capacity()) * size_of::<u32>()
            + nested(&self.writes)
            + nested(&self.reads_hint)
            + nested(&self.reads_data)
    }
}

/// Lucas's parity rule, for 0 <= r <= n; the expression also yields false at r>n.
pub fn binomial_odd(n: u32, r: u32) -> bool {
    r & !n == 0
}

pub trait WordStore {
    fn read(&self, slot: usize) -> u64;
    fn xor_update(&mut self, slot: usize, delta: u64);
    fn drain(&mut self) {}
    /// Owned vector capacities + struct; shared Shape is reported separately.
    fn owned_capacity_bytes(&self) -> Option<usize>;
}

pub struct Direct {
    data: Vec<u64>,
}

impl Direct {
    pub fn new(data: Vec<u64>) -> Self {
        Self { data }
    }
}

impl WordStore for Direct {
    #[inline]
    fn read(&self, slot: usize) -> u64 {
        self.data[slot]
    }
    #[inline]
    fn xor_update(&mut self, slot: usize, delta: u64) {
        self.data[slot] ^= delta;
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        Some(size_of::<Self>() + self.data.capacity() * size_of::<u64>())
    }
}

pub struct Eager<'a> {
    pub shape: &'a Shape,
    data: Vec<u64>,
    hints: Vec<u64>,
}

impl<'a> Eager<'a> {
    pub fn new(shape: &'a Shape, data: Vec<u64>) -> Self {
        assert_eq!(data.len(), shape.len());
        let mut result = Self {
            shape,
            data,
            hints: vec![0; shape.hint_masks.len()],
        };
        for slot in 0..shape.len() {
            result.apply_hint_delta(slot, result.data[slot]);
        }
        result
    }

    fn apply_hint_delta(&mut self, slot: usize, delta: u64) {
        for &hint in &self.shape.writes[slot] {
            self.hints[hint] ^= delta;
        }
    }
}

impl WordStore for Eager<'_> {
    #[inline]
    fn read(&self, slot: usize) -> u64 {
        let mut answer = 0;
        for &hint in &self.shape.reads_hint[slot] {
            answer ^= self.hints[hint];
        }
        for &other in &self.shape.reads_data[slot] {
            answer ^= self.data[other];
        }
        answer
    }
    #[inline]
    fn xor_update(&mut self, slot: usize, delta: u64) {
        self.data[slot] ^= delta;
        self.apply_hint_delta(slot, delta);
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        Some(size_of::<Self>() + (self.data.capacity() + self.hints.capacity()) * size_of::<u64>())
    }
}

/// Established complementary-pair parity control; one hint write per update.
pub struct PairParity {
    data: Vec<u64>,
    hints: Vec<u64>,
}

impl PairParity {
    pub fn new(data: Vec<u64>) -> Self {
        assert!(!data.is_empty() && data.len().is_multiple_of(2));
        // Shape's ascending masks pair with their complements in reverse order.
        let hints = (0..data.len() / 2)
            .map(|i| data[i] ^ data[data.len() - 1 - i])
            .collect();
        Self { data, hints }
    }
}

impl WordStore for PairParity {
    #[inline]
    fn read(&self, slot: usize) -> u64 {
        let other = self.data.len() - 1 - slot;
        self.hints[slot.min(other)] ^ self.data[other]
    }
    #[inline]
    fn xor_update(&mut self, slot: usize, delta: u64) {
        let other = self.data.len() - 1 - slot;
        self.data[slot] ^= delta;
        self.hints[slot.min(other)] ^= delta;
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        Some(size_of::<Self>() + (self.data.capacity() + self.hints.capacity()) * size_of::<u64>())
    }
}

/// Correct but deliberately literal deferred maintenance; includes bounded flush.
pub struct Lazy<'a> {
    inner: Eager<'a>,
    pending: Vec<(usize, u64)>,
    limit: usize,
}

impl<'a> Lazy<'a> {
    pub fn new(shape: &'a Shape, data: Vec<u64>, limit: usize) -> Self {
        assert!(limit > 0);
        Self {
            inner: Eager::new(shape, data),
            pending: Vec::with_capacity(limit),
            limit,
        }
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn flush(&mut self) {
        for &(slot, delta) in &self.pending {
            self.inner.apply_hint_delta(slot, delta);
        }
        self.pending.clear();
    }
}

impl WordStore for Lazy<'_> {
    #[inline]
    fn read(&self, slot: usize) -> u64 {
        let mut answer = self.inner.read(slot);
        for &(changed, delta) in &self.pending {
            if self.inner.shape.pending_coefficient(slot, changed) {
                answer ^= delta;
            }
        }
        answer
    }
    #[inline]
    fn xor_update(&mut self, slot: usize, delta: u64) {
        if self.pending.len() == self.limit {
            self.flush();
        }
        self.inner.data[slot] ^= delta;
        self.pending.push((slot, delta));
    }
    fn drain(&mut self) {
        self.flush();
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        Some(
            size_of::<Self>() + self.inner.owned_capacity_bytes().unwrap() - size_of::<Eager<'_>>()
                + self.pending.capacity() * size_of::<(usize, u64)>(),
        )
    }
}

/// A fixed, validated clique-cover parity representation (established prior art).
pub struct GroupParity {
    data: Vec<u64>,
    hints: Vec<u64>,
    groups: Vec<Vec<usize>>,
    owner: Vec<usize>,
}

impl GroupParity {
    pub fn new(shape: &Shape, groups: Vec<Vec<usize>>, data: Vec<u64>) -> Self {
        assert_eq!(data.len(), shape.len());
        let mut owner = vec![usize::MAX; data.len()];
        for (g, group) in groups.iter().enumerate() {
            assert!(!group.is_empty());
            for &i in group {
                assert_eq!(owner[i], usize::MAX);
                owner[i] = g;
                for &j in group {
                    assert!(i == j || (shape.slots[i] & !shape.slots[j]).count_ones() > shape.d);
                }
            }
        }
        assert!(owner.iter().all(|&g| g != usize::MAX));
        let hints = groups
            .iter()
            .map(|g| g.iter().fold(0, |v, &i| v ^ data[i]))
            .collect();
        Self {
            data,
            hints,
            groups,
            owner,
        }
    }

    /// Six-color witness for J(6,3). Uses masks, not another checker's index order.
    pub fn johnson_6_3(shape: &Shape, data: Vec<u64>) -> Self {
        assert_eq!((shape.k, shape.d), (3, 1));
        let triples = [
            vec![[0, 1, 2], [0, 4, 5], [1, 3, 5], [2, 3, 4]],
            vec![[0, 1, 3], [0, 2, 4], [1, 4, 5], [2, 3, 5]],
            vec![[0, 1, 4], [0, 3, 5], [1, 2, 3], [2, 4, 5]],
            vec![[0, 1, 5], [0, 2, 3], [1, 2, 4], [3, 4, 5]],
            vec![[0, 2, 5], [0, 3, 4]],
            vec![[1, 2, 5], [1, 3, 4]],
        ];
        let groups = triples
            .into_iter()
            .map(|g| {
                g.into_iter()
                    .map(|a| {
                        let m = a.into_iter().fold(0_u32, |m, b| m | (1 << b));
                        shape.slots.binary_search(&m).unwrap()
                    })
                    .collect()
            })
            .collect();
        Self::new(shape, groups, data)
    }
}

impl WordStore for GroupParity {
    #[inline]
    fn read(&self, slot: usize) -> u64 {
        let g = self.owner[slot];
        let mut value = self.hints[g];
        for &i in &self.groups[g] {
            if i != slot {
                value ^= self.data[i];
            }
        }
        value
    }
    #[inline]
    fn xor_update(&mut self, slot: usize, delta: u64) {
        self.data[slot] ^= delta;
        self.hints[self.owner[slot]] ^= delta;
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        Some(
            size_of::<Self>()
                + (self.data.capacity() + self.hints.capacity()) * size_of::<u64>()
                + self.owner.capacity() * size_of::<usize>()
                + self.groups.capacity() * size_of::<Vec<usize>>()
                + self
                    .groups
                    .iter()
                    .map(|g| g.capacity() * size_of::<usize>())
                    .sum::<usize>(),
        )
    }
}

#[cfg(feature = "engine-control")]
pub struct NazoControl(nazo_state::Store<usize, u64>);

#[cfg(feature = "engine-control")]
impl NazoControl {
    pub fn new(data: Vec<u64>) -> Self {
        let store = nazo_state::Store::with_shards(data.len(), 1);
        for (i, value) in data.into_iter().enumerate() {
            store.insert(i, value);
        }
        Self(store)
    }
}

#[cfg(feature = "engine-control")]
impl WordStore for NazoControl {
    fn read(&self, slot: usize) -> u64 {
        self.0.read(&slot, |v| *v.unwrap())
    }
    fn xor_update(&mut self, slot: usize, delta: u64) {
        self.0.update(slot, |v| {
            (nazo_state::Change::set(*v.unwrap().value ^ delta), ())
        });
    }
    fn owned_capacity_bytes(&self) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binom(n: u32, r: u32) -> u64 {
        if r > n {
            return 0;
        }
        (0..r).fold(1, |c, i| c * u64::from(n - i) / u64::from(i + 1))
    }

    #[test]
    fn lucas_matches_independent_integer_binomials() {
        for n in 0..32 {
            for r in 0..32 {
                assert_eq!(binomial_odd(n, r), binom(n, r) % 2 == 1);
            }
        }
    }

    #[test]
    fn all_small_basis_vectors_recover_exactly() {
        for k in 1..=5 {
            for d in 0..k {
                let shape = Shape::new(k, d);
                for changed in 0..shape.len() {
                    let mut values = vec![0; shape.len()];
                    values[changed] = u64::MAX;
                    let code = Eager::new(&shape, values);
                    for query in 0..shape.len() {
                        assert_eq!(
                            code.read(query),
                            if query == changed { u64::MAX } else { 0 },
                            "k={k},d={d},q={query},t={changed}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn support_sizes_match_combinatorial_costs_and_forbidden_slots_are_absent() {
        for k in 1..=6 {
            for d in 0..k {
                let s = Shape::new(k, d);
                let f = (0..=d).map(|i| binom(k, i)).sum::<u64>() as usize;
                let a = (d + 1..=k)
                    .filter(|&j| binom(j - 1, d) % 2 == 1)
                    .map(|j| binom(k, j).pow(2))
                    .sum::<u64>() as usize;
                assert_eq!(
                    s.hint_masks.len(),
                    (0..=d).map(|i| binom(2 * k, i)).sum::<u64>() as usize
                );
                for q in 0..s.len() {
                    assert_eq!(s.writes[q].len(), f);
                    assert_eq!(s.reads_hint[q].len(), f);
                    assert_eq!(s.reads_data[q].len(), a);
                    for &t in &s.reads_data[q] {
                        assert!((s.slots[q] & !s.slots[t]).count_ones() > d);
                    }
                    assert_eq!(s.slots[q] ^ s.slots[s.len() - 1 - q], (1 << (2 * k)) - 1);
                }
            }
        }
    }

    #[test]
    fn eager_lazy_and_parity_match_independent_mutation_oracle() {
        let mut seed = 0x2ca0_2026_1129_u64;
        for k in 1..=4 {
            for d in 0..k {
                for limit in [1, 3, 17] {
                    let s = Shape::new(k, d);
                    let mut expected: Vec<_> = (0..s.len())
                        .map(|i| (i as u64).wrapping_mul(0x9e3779b97f4a7c15))
                        .collect();
                    let mut eager = Eager::new(&s, expected.clone());
                    let mut lazy = Lazy::new(&s, expected.clone(), limit);
                    let mut pair = PairParity::new(expected.clone());
                    for step in 0..1200 {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        let slot = seed as usize % s.len();
                        let delta = if step % 13 == 0 {
                            0
                        } else {
                            seed.rotate_left(23)
                        };
                        expected[slot] ^= delta;
                        eager.xor_update(slot, delta);
                        lazy.xor_update(slot, delta);
                        pair.xor_update(slot, delta);
                        if step % 29 == 0 {
                            lazy.drain();
                        }
                        for (q, &v) in expected.iter().enumerate() {
                            assert_eq!(eager.read(q), v);
                            assert_eq!(lazy.read(q), v);
                            assert_eq!(pair.read(q), v);
                        }
                        assert!(lazy.pending_len() <= limit);
                    }
                    lazy.drain();
                    assert_eq!(lazy.pending_len(), 0);
                    for (q, &v) in expected.iter().enumerate() {
                        assert_eq!(lazy.read(q), v);
                    }
                }
            }
        }
    }

    #[test]
    fn mixed_hint_publication_returns_a_value_that_never_existed() {
        let s = Shape::new(2, 1);
        let query = s.slots.iter().position(|&m| m == 0b0011).unwrap();
        let changed = s.slots.iter().position(|&m| m == 0b0101).unwrap();
        let empty_hint = s.hint_masks.iter().position(|&m| m == 0).unwrap();
        let mut code = Eager::new(&s, vec![0; s.len()]);
        code.data[changed] = 1;
        code.hints[empty_hint] = 1; // Pause partway through the writer's hint loop.
        assert_eq!(code.data[query], 0);
        assert_eq!(code.read(query), 1); // No legal linearization point for this value.
        for &h in &s.writes[changed] {
            if h != empty_hint {
                code.hints[h] ^= 1;
            }
        }
        assert_eq!(code.read(query), 0);
    }

    #[test]
    fn uncorrected_stale_hint_is_wrong_and_lazy_correction_repairs_it() {
        let s = Shape::new(3, 1);
        let mut lazy = Lazy::new(&s, vec![0; s.len()], 8);
        lazy.xor_update(0, 0xdead_beef);
        assert_ne!(lazy.inner.read(0), 0xdead_beef);
        assert_eq!(lazy.read(0), 0xdead_beef);
        lazy.flush();
        assert_eq!(lazy.inner.read(0), 0xdead_beef);
    }

    #[test]
    fn six_group_witness_recovers_each_word_through_mutations() {
        let s = Shape::new(3, 1);
        let mut data = vec![0; s.len()];
        let mut code = GroupParity::johnson_6_3(&s, data.clone());
        for t in 0..200 {
            let i = t % s.len();
            let delta = (t as u64).wrapping_mul(0x9e3779b97f4a7c15);
            data[i] ^= delta;
            code.xor_update(i, delta);
            for (j, &v) in data.iter().enumerate() {
                assert_eq!(code.read(j), v);
            }
        }
        assert_eq!(code.hints.len(), 6);
    }
}
