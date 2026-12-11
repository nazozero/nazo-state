use super::*;

/// HeavyKeeper counters and a bounded minimum heap of retained heavy hitters.
pub struct TopK<'a> {
    pub k: u32,
    pub width: u32,
    pub depth: u32,
    pub decay: f64,
    random: u64,
    buckets: Cow<'a, [u8]>,
    heap: Vec<TopKMember<'a>>,
}
#[derive(Default)]
pub struct TopKMember<'a> {
    pub item: Option<Cow<'a, [u8]>>,
    pub fingerprint: u32,
    pub count: u32,
}
impl<'a> TopK<'a> {
    pub fn new(k: u32, width: u32, depth: u32, decay: f64) -> io::Result<Self> {
        if k == 0 {
            return Err(invalid("TopK: invalid k"));
        }
        if width == 0 {
            return Err(invalid("TopK: invalid width"));
        }
        if depth == 0 {
            return Err(invalid("TopK: invalid depth"));
        }
        if !decay.is_finite() || decay <= 0. || decay > 1. {
            return Err(invalid("TopK: invalid decay value. must be '<= 1' & '> 0'"));
        }
        let bytes = (width as usize)
            .checked_mul(depth as usize)
            .and_then(|n| n.checked_mul(8))
            .ok_or_else(|| invalid("TopK: insufficient memory"))?;
        let mut heap = Vec::new();
        heap.try_reserve_exact(k as usize)
            .map_err(|_| invalid("TopK: insufficient memory"))?;
        heap.resize_with(k as usize, TopKMember::default);
        use std::hash::{BuildHasher, Hasher};
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        Ok(Self {
            k,
            width,
            depth,
            decay,
            random,
            buckets: Cow::Owned(zeros(bytes)?),
            heap,
        })
    }
    /// Restore counters and heap order without replaying the randomized stream.
    pub fn from_parts(
        k: u32,
        width: u32,
        depth: u32,
        decay: f64,
        buckets: Cow<'a, [u8]>,
        heap: Vec<TopKMember<'a>>,
    ) -> io::Result<Self> {
        let bytes = (width as usize)
            .checked_mul(depth as usize)
            .and_then(|n| n.checked_mul(8));
        if k == 0
            || width == 0
            || depth == 0
            || !(0. < decay && decay <= 1.)
            || bytes != Some(buckets.len())
            || heap.len() != k as usize
        {
            return Err(corrupt());
        }
        use std::hash::{BuildHasher, Hasher};
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        Ok(Self {
            k,
            width,
            depth,
            decay,
            random,
            buckets,
            heap,
        })
    }
    pub fn counters(&self) -> &[u8] {
        &self.buckets
    }
    pub fn members(&self) -> &[TopKMember<'a>] {
        &self.heap
    }
    /// A replayed Redis command supplies one seed for its whole item batch.
    pub fn set_seed(&mut self, seed: u64) {
        self.random = seed;
    }
    fn bucket(&self, at: usize) -> (u32, u32) {
        let bytes = &self.buckets[at * 8..at * 8 + 8];
        (
            u32::from_le_bytes(bytes[..4].try_into().expect("fingerprint")),
            u32::from_le_bytes(bytes[4..].try_into().expect("counter")),
        )
    }
    fn set_bucket(&mut self, at: usize, fp: u32, count: u32) {
        let bytes = &mut self.buckets.to_mut()[at * 8..at * 8 + 8];
        bytes[..4].copy_from_slice(&fp.to_le_bytes());
        bytes[4..].copy_from_slice(&count.to_le_bytes());
    }
    fn find(&self, item: &[u8], fingerprint: u32) -> Option<usize> {
        self.heap.iter().rposition(|m| {
            m.fingerprint == fingerprint && m.item.as_deref().unwrap_or_default() == item
        })
    }
    fn restore_heap(&mut self, mut at: usize) {
        if self.heap.len() < 2 || at > (self.heap.len() - 2) / 2 {
            return;
        }
        let child = |heap: &[TopKMember<'_>], at: usize| {
            let left = at * 2 + 1;
            if left + 1 < heap.len() && heap[left + 1].count < heap[left].count {
                left + 1
            } else {
                left
            }
        };
        let mut next = child(&self.heap, at);
        if self.heap[next].count > self.heap[at].count {
            return;
        }
        let root = std::mem::take(&mut self.heap[at]);
        loop {
            self.heap[at] = std::mem::take(&mut self.heap[next]);
            at = next;
            if at > (self.heap.len() - 2) / 2 {
                break;
            }
            next = child(&self.heap, at);
            if self.heap[next].count >= root.count {
                break;
            }
        }
        self.heap[at] = root;
    }
    fn random(&mut self) -> f64 {
        self.random = self.random.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.random;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 11) as f64 * (1. / 9007199254740992.)
    }
    pub fn add(&mut self, item: &[u8], amount: u32) -> Option<Vec<u8>> {
        let fingerprint = hash32(item, 1919);
        let mut maximum = 0;
        for row in 0..self.depth {
            let at = row as usize * self.width as usize + (hash32(item, row) % self.width) as usize;
            let (mut fp, mut count) = self.bucket(at);
            if count == 0 || fp == fingerprint {
                fp = fingerprint;
                count = count.wrapping_add(amount);
                maximum = maximum.max(count);
            } else if amount != 0 {
                let decay = self.decay;
                if decay == 1. {
                    // Every draw is strictly below one. Advance exactly until
                    // the first replacement, or until this batch is exhausted.
                    let draws = count.min(amount);
                    self.random = self
                        .random
                        .wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(u64::from(draws)));
                    if amount < count {
                        count -= amount;
                    } else {
                        fp = fingerprint;
                        count = amount - count + 1;
                        maximum = maximum.max(count);
                    }
                } else {
                    let likelihood_for = |count: u32| {
                        if count < 256 {
                            decay.powf(f64::from(count))
                        } else {
                            decay.powf(255.).powf(f64::from(count / 255))
                                * decay.powf(f64::from(count % 255))
                        }
                    };
                    let mut likelihood = likelihood_for(count);
                    if likelihood == 0. {
                        // Every draw is nonnegative, so an exact zero probability
                        // cannot change this counter. SplitMix64's mixed output
                        // does not feed back into its additive state transition.
                        self.random = self
                            .random
                            .wrapping_add(0x9e3779b97f4a7c15u64.wrapping_mul(u64::from(amount)));
                    } else {
                        for remaining in (1..=amount).rev() {
                            if self.random() < likelihood {
                                count -= 1;
                                if count == 0 {
                                    fp = fingerprint;
                                    count = remaining;
                                    maximum = maximum.max(count);
                                    break;
                                }
                                // A failed decay draw leaves the counter unchanged, so
                                // its probability is unchanged as well. Keep every RNG
                                // draw and the original floating-point expression.
                                if remaining != 1 {
                                    likelihood = likelihood_for(count);
                                }
                            }
                        }
                    }
                }
            }
            self.set_bucket(at, fp, count);
        }
        if maximum < self.heap[0].count {
            return None;
        }
        let at = self.find(item, fingerprint);
        if let Some(at) = at {
            self.heap[at].count = maximum;
            self.restore_heap(at);
            None
        } else {
            let old = self.heap[0].item.take().map(Cow::into_owned);
            self.heap[0] = TopKMember {
                item: Some(Cow::Owned(item.to_vec())),
                fingerprint,
                count: maximum,
            };
            self.restore_heap(0);
            old
        }
    }
    pub fn contains(&self, item: &[u8]) -> bool {
        self.find(item, hash32(item, 1919)).is_some()
    }
    pub fn count(&self, item: &[u8]) -> u32 {
        let fp = hash32(item, 1919);
        let minimum = if self.find(item, fp).is_some() {
            self.heap[0].count
        } else {
            0
        };
        (0..self.depth)
            .filter_map(|row| {
                let at =
                    row as usize * self.width as usize + (hash32(item, row) % self.width) as usize;
                let (actual, count) = self.bucket(at);
                (actual == fp && count >= minimum).then_some(count)
            })
            .max()
            .unwrap_or(0)
    }
    pub fn list(&self) -> Vec<(&[u8], u32)> {
        let mut rows: Vec<_> = self
            .heap
            .iter()
            .filter(|m| m.count != 0)
            .filter_map(|m| m.item.as_deref().map(|item| (item, m.count)))
            .collect();
        rows.sort_by_key(|a| std::cmp::Reverse(a.1));
        rows
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        for n in [self.k, self.width, self.depth] {
            out.extend(n.to_le_bytes());
        }
        out.extend(self.decay.to_bits().to_le_bytes());
        out.extend(self.random.to_le_bytes());
        append(out, &self.buckets)?;
        for member in &self.heap {
            out.extend(member.fingerprint.to_le_bytes());
            out.extend(member.count.to_le_bytes());
            out.push(u8::from(member.item.is_some()));
            if let Some(item) = &member.item {
                append(out, item)?;
            }
        }
        Ok(())
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let k = rd.u32()?;
        let width = rd.u32()?;
        let depth = rd.u32()?;
        let decay = rd.float()?;
        let random = rd.u64()?;
        let buckets = Cow::Borrowed(rd.bytes()?);
        if k == 0
            || width == 0
            || depth == 0
            || !(0. < decay && decay <= 1.)
            || u64::from(width)
                .checked_mul(u64::from(depth))
                .and_then(|n| n.checked_mul(8))
                != Some(buckets.len() as u64)
            || k as usize > rd.0.len() / 9
        {
            return Err(corrupt());
        }
        let mut heap = Vec::with_capacity(k as usize);
        for _ in 0..k {
            let fingerprint = rd.u32()?;
            let count = rd.u32()?;
            let [present] = take_array(&mut rd.0)?;
            let item = match present {
                0 => None,
                1 => Some(Cow::Borrowed(rd.bytes()?)),
                _ => return Err(corrupt()),
            };
            heap.push(TopKMember {
                fingerprint,
                count,
                item,
            });
        }
        Ok(Self {
            k,
            width,
            depth,
            decay,
            random,
            buckets,
            heap,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Frozen scalar algorithm from 3207c15d. This deliberately recalculates the
    // probability for every observation, independently of the production cache.
    fn reference_add(sketch: &mut TopK<'_>, item: &[u8], amount: u32) -> Option<Vec<u8>> {
        let fingerprint = hash32(item, 1919);
        let mut maximum = 0;
        for row in 0..sketch.depth {
            let at =
                row as usize * sketch.width as usize + (hash32(item, row) % sketch.width) as usize;
            let (mut fp, mut count) = sketch.bucket(at);
            if count == 0 || fp == fingerprint {
                fp = fingerprint;
                count = count.wrapping_add(amount);
                maximum = maximum.max(count);
            } else {
                for remaining in (1..=amount).rev() {
                    let likelihood = if count < 256 {
                        sketch.decay.powf(f64::from(count))
                    } else {
                        sketch.decay.powf(255.).powf(f64::from(count / 255))
                            * sketch.decay.powf(f64::from(count % 255))
                    };
                    if sketch.random() < likelihood {
                        count -= 1;
                        if count == 0 {
                            fp = fingerprint;
                            count = remaining;
                            maximum = maximum.max(count);
                            break;
                        }
                    }
                }
            }
            sketch.set_bucket(at, fp, count);
        }
        if maximum < sketch.heap[0].count {
            return None;
        }
        if let Some(at) = sketch.find(item, fingerprint) {
            sketch.heap[at].count = maximum;
            sketch.restore_heap(at);
            None
        } else {
            let old = sketch.heap[0].item.take().map(Cow::into_owned);
            sketch.heap[0] = TopKMember {
                item: Some(Cow::Owned(item.to_vec())),
                fingerprint,
                count: maximum,
            };
            sketch.restore_heap(0);
            old
        }
    }

    fn encoded(sketch: &TopK<'_>) -> Vec<u8> {
        let mut bytes = vec![crate::native::ESC, b'K'];
        sketch.encode(&mut bytes).unwrap();
        bytes
    }

    fn compare_stream(initial: TopK<'_>, observations: &[(&[u8], u32)]) {
        let raw = encoded(&initial);
        let Sketch::TopK(mut reference) = Sketch::open(&raw).unwrap() else {
            unreachable!()
        };
        let Sketch::TopK(mut candidate) = Sketch::open(&raw).unwrap() else {
            unreachable!()
        };
        for (step, &(item, amount)) in observations.iter().enumerate() {
            assert_eq!(
                candidate.add(item, amount),
                reference_add(&mut reference, item, amount),
                "eviction differs at step {step}, decay {:?}, amount {amount}",
                initial.decay,
            );
            assert_eq!(
                encoded(&candidate),
                encoded(&reference),
                "complete state (including RNG) differs at step {step}, decay {:?}, amount {amount}",
                initial.decay,
            );
            assert_eq!(candidate.list(), reference.list());
        }
    }

    #[test]
    fn decay_cache_preserves_seeded_state_and_evictions() {
        // Width one forces collisions; wider sketches exercise independent row
        // outcomes. Counts straddle both the probability-expression boundary
        // and replacement boundary. Tiny decays include subnormal underflow.
        for decay in [
            1.,
            0.999_999,
            0.99,
            0.9,
            0.5,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
        ] {
            for (k, width, depth) in [(1, 1, 1), (8, 1, 3), (8, 7, 5)] {
                for count in [0, 1, 254, 255, 256, 257, 1024, 65535, u32::MAX] {
                    for seed in [0, 1, 0x0123_4567_89ab_cdef, u64::MAX] {
                        let mut initial = TopK::new(k, width, depth, decay).unwrap();
                        initial.set_seed(seed);
                        initial.add(b"resident", count);
                        compare_stream(
                            initial,
                            &[
                                (b"resident", 0),
                                (b"challenger", 0),
                                (b"challenger", 1),
                                (b"other", 2),
                                (b"challenger", 257),
                                (b"resident", 17),
                                (b"", 0),
                                (b"a\0b", 5),
                            ],
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn decay_cache_preserves_large_increment_rng_continuation() {
        for (decay, count) in [(0.9, 256), (0.99, 1024), (0.999_999, 65535), (1., 65535)] {
            let mut initial = TopK::new(4, 1, 3, decay).unwrap();
            initial.set_seed(u64::MAX - 1);
            initial.add(b"resident", count);
            compare_stream(
                initial,
                &[
                    (b"challenger", 100_000),
                    (b"next", 100_000),
                    (b"resident", 1),
                    (b"after", 257),
                ],
            );
        }
    }

    #[test]
    fn decay_cache_preserves_counter_wrap_and_zero_increment() {
        let mut initial = TopK::new(1, 1, 3, 0.9).unwrap();
        initial.set_seed(7);
        initial.add(b"resident", u32::MAX);
        compare_stream(
            initial,
            &[
                (b"resident", 1),
                (b"challenger", 0),
                (b"challenger", u32::MAX),
                (b"challenger", 2),
                (b"next", 17),
            ],
        );
    }

    #[test]
    fn zero_probability_preserves_scalar_streams_and_rng_wrap() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        assert_ne!(hash32(b"resident", 1919), hash32(b"challenger", 1919));
        // Exercise both probability expressions. The second pair sits just
        // below the smallest positive f64 probability, not at an epsilon.
        for (decay, count) in [(f64::MIN_POSITIVE, 2), (0.5, 1075)] {
            let likelihood = if count < 256 {
                decay.powf(f64::from(count))
            } else {
                decay.powf(255.).powf(f64::from(count / 255)) * decay.powf(f64::from(count % 255))
            };
            assert_eq!(likelihood, 0.);
            for depth in [1, 3, 5] {
                for seed in [0, u64::MAX, 0u64.wrapping_sub(STEP)] {
                    for amount in [0, 1, 255, 1024, 100_000] {
                        let mut initial = TopK::new(2, 1, depth, decay).unwrap();
                        initial.add(b"resident", count);
                        initial.set_seed(seed);
                        compare_stream(
                            initial,
                            &[
                                (b"challenger", amount),
                                // The zero-probability collision leaves every
                                // resident counter unchanged. Wrap them to one
                                // so later collisions observe ordinary draws.
                                (b"resident", u32::MAX - count + 2),
                                (b"next", 7),
                                (b"resident", 3),
                                (b"challenger", 17),
                            ],
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn zero_probability_preserves_mixed_row_rng_order() {
        let mut initial = TopK::new(3, 1, 5, 0.5).unwrap();
        initial.add(b"resident", 1075);
        initial.set_seed(u64::MAX - 1);
        let resident = hash32(b"resident", 1919);
        initial.set_bucket(1, resident, 1);
        initial.set_bucket(2, hash32(b"challenger", 1919), 7);
        initial.set_bucket(3, resident, 0);
        initial.set_bucket(4, resident, 1074);
        compare_stream(
            initial,
            &[
                (b"challenger", 1024),
                (b"resident", 1),
                (b"challenger", 2),
                (b"after", 17),
            ],
        );
    }

    #[test]
    fn zero_probability_maximum_amount_preserves_mathematical_state() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        const COUNT: u32 = 2048;
        assert_eq!(
            0.5f64.powf(255.).powf(f64::from(COUNT / 255)) * 0.5f64.powf(f64::from(COUNT % 255)),
            0.,
        );
        assert_ne!(hash32(b"resident", 1919), hash32(b"challenger", 1919));
        for depth in [1, 3, 7] {
            for seed in [0, u64::MAX, 0u64.wrapping_sub(STEP)] {
                let mut initial = TopK::new(1, 1, depth, 0.5).unwrap();
                initial.add(b"resident", COUNT);
                initial.set_seed(seed);
                let raw = encoded(&initial);
                let Sketch::TopK(mut reference) = Sketch::open(&raw).unwrap() else {
                    unreachable!()
                };
                let Sketch::TopK(mut candidate) = Sketch::open(&raw).unwrap() else {
                    unreachable!()
                };
                // No 2^32-step reference loop: evaluate the additive recurrence
                // in a wider integer ring, then reduce it modulo 2^64. Every
                // counter and the positive heap minimum must remain unchanged.
                let state = (u128::from(seed)
                    + u128::from(STEP) * u128::from(u32::MAX) * u128::from(depth))
                    as u64;
                reference.set_seed(state);
                assert_eq!(candidate.add(b"challenger", u32::MAX), None);
                assert_eq!(encoded(&candidate), encoded(&reference));
                for (item, amount) in [
                    (b"resident".as_slice(), u32::MAX - COUNT + 2),
                    (b"next".as_slice(), 7),
                    (b"after".as_slice(), 17),
                ] {
                    assert_eq!(
                        candidate.add(item, amount),
                        reference_add(&mut reference, item, amount),
                    );
                    assert_eq!(encoded(&candidate), encoded(&reference));
                    assert_eq!(candidate.list(), reference.list());
                }
            }
        }
    }

    #[test]
    fn positive_subnormal_probability_preserves_zero_draw_success() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        // The next SplitMix64 state is zero, hence its mixed output is exactly
        // zero. Even the smallest positive probability must accept this draw.
        for (decay, count) in [(f64::from_bits(1), 1), (0.5, 1074)] {
            let likelihood = if count < 256 {
                decay.powf(f64::from(count))
            } else {
                decay.powf(255.).powf(f64::from(count / 255)) * decay.powf(f64::from(count % 255))
            };
            assert_eq!(likelihood.to_bits(), 1);
            let mut initial = TopK::new(1, 1, 1, decay).unwrap();
            initial.add(b"resident", count);
            initial.set_seed(0u64.wrapping_sub(STEP));
            compare_stream(
                initial,
                &[(b"challenger", 1), (b"next", 1), (b"resident", 1)],
            );
        }
    }

    #[test]
    fn probability_one_maximum_amount_preserves_first_hit() {
        for depth in [1, 3, 7] {
            let mut initial = TopK::new(1, 1, depth, 1.).unwrap();
            initial.add(b"resident", 1);
            initial.set_seed(u64::MAX);
            compare_stream(
                initial,
                &[
                    (b"challenger", u32::MAX),
                    (b"challenger", 1),
                    (b"next", 1),
                    (b"after", 17),
                ],
            );
        }
    }

    // Frozen production add from 6f3e7a0807; only receiver naming
    // and rustfmt whitespace differ. It has neither endpoint shortcut.
    fn parent_cached_add(sketch: &mut TopK<'_>, item: &[u8], amount: u32) -> Option<Vec<u8>> {
        let fingerprint = hash32(item, 1919);
        let mut maximum = 0;
        for row in 0..sketch.depth {
            let at =
                row as usize * sketch.width as usize + (hash32(item, row) % sketch.width) as usize;
            let (mut fp, mut count) = sketch.bucket(at);
            if count == 0 || fp == fingerprint {
                fp = fingerprint;
                count = count.wrapping_add(amount);
                maximum = maximum.max(count);
            } else if amount != 0 {
                let decay = sketch.decay;
                let likelihood_for = |count: u32| {
                    if count < 256 {
                        decay.powf(f64::from(count))
                    } else {
                        decay.powf(255.).powf(f64::from(count / 255))
                            * decay.powf(f64::from(count % 255))
                    }
                };
                let mut likelihood = likelihood_for(count);
                for remaining in (1..=amount).rev() {
                    if sketch.random() < likelihood {
                        count -= 1;
                        if count == 0 {
                            fp = fingerprint;
                            count = remaining;
                            maximum = maximum.max(count);
                            break;
                        }
                        // A failed decay draw leaves the counter unchanged, so
                        // its probability is unchanged as well. Keep every RNG
                        // draw and the original floating-point expression.
                        if remaining != 1 {
                            likelihood = likelihood_for(count);
                        }
                    }
                }
            }
            sketch.set_bucket(at, fp, count);
        }
        if maximum < sketch.heap[0].count {
            return None;
        }
        let at = sketch.find(item, fingerprint);
        if let Some(at) = at {
            sketch.heap[at].count = maximum;
            sketch.restore_heap(at);
            None
        } else {
            let old = sketch.heap[0].item.take().map(Cow::into_owned);
            sketch.heap[0] = TopKMember {
                item: Some(Cow::Owned(item.to_vec())),
                fingerprint,
                count: maximum,
            };
            sketch.restore_heap(0);
            old
        }
    }

    fn compare_endpoint_stream(initial: TopK<'_>, observations: &[(&[u8], u32)]) {
        let raw = encoded(&initial);
        let Sketch::TopK(mut reference) = Sketch::open(&raw).unwrap() else {
            unreachable!()
        };
        let Sketch::TopK(mut candidate) = Sketch::open(&raw).unwrap() else {
            unreachable!()
        };
        for &(item, amount) in observations {
            assert_eq!(
                candidate.add(item, amount),
                parent_cached_add(&mut reference, item, amount),
            );
            assert_eq!(encoded(&candidate), encoded(&reference));
            assert_eq!(candidate.list(), reference.list());
        }
        // Observe subsequent non-unit draws, after every prior unit transition
        // has updated the persisted additive state in the original row order.
        candidate.decay = 0.9;
        reference.decay = 0.9;
        for (item, amount) in [
            (b"later-a".as_slice(), 17),
            (b"later-b".as_slice(), 31),
            (b"resident".as_slice(), 1),
        ] {
            assert_eq!(
                candidate.add(item, amount),
                parent_cached_add(&mut reference, item, amount),
            );
            assert_eq!(encoded(&candidate), encoded(&reference));
            assert_eq!(candidate.list(), reference.list());
        }
    }

    #[test]
    fn unit_probability_matches_frozen_cached_parent_at_counter_boundaries() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        assert_ne!(hash32(b"resident", 1919), hash32(b"challenger", 1919));
        for (k, width, depth) in [(1, 1, 1), (4, 1, 3), (4, 7, 5)] {
            for count in [0, 1, 2, 254, 255, 256, 257, 1024, u32::MAX] {
                for seed in [0, u64::MAX, 0u64.wrapping_sub(STEP)] {
                    for amount in [0, 1, 2, 254, 255, 256, 257, 1023, 1024, 1025] {
                        let mut initial = TopK::new(k, width, depth, 1.).unwrap();
                        initial.add(b"resident", count);
                        initial.set_seed(seed);
                        compare_endpoint_stream(
                            initial,
                            &[
                                (b"challenger", amount),
                                (b"resident", 0),
                                (b"other", 17),
                                (b"challenger", 1),
                            ],
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn unit_probability_preserves_mixed_rows_heap_and_next_draws() {
        for k in [1, 4] {
            let mut initial = TopK::new(k, 1, 7, 1.).unwrap();
            initial.add(b"resident", 23);
            initial.set_seed(u64::MAX - 1);
            let resident = hash32(b"resident", 1919);
            for (row, count) in [0, 1, 255, 256, 1024, u32::MAX].into_iter().enumerate() {
                initial.set_bucket(row, resident, count);
            }
            initial.set_bucket(6, hash32(b"challenger", 1919), u32::MAX);
            compare_endpoint_stream(
                initial,
                &[
                    (b"challenger", 256),
                    (b"other", 17),
                    (b"resident", 0),
                    (b"challenger", 255),
                ],
            );
        }
    }

    #[test]
    fn unit_probability_maximum_amount_matches_first_hit_parent() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        for depth in [1, 3, 7] {
            for seed in [0, u64::MAX, 0u64.wrapping_sub(STEP)] {
                let mut initial = TopK::new(1, 1, depth, 1.).unwrap();
                initial.add(b"resident", 1);
                initial.set_seed(seed);
                // The frozen parent takes one draw per row, not u32::MAX
                // draws: the first hit replaces the bucket and exits its loop.
                compare_endpoint_stream(
                    initial,
                    &[(b"challenger", u32::MAX), (b"challenger", 1), (b"next", 1)],
                );
            }
        }
    }

    #[test]
    fn unit_probability_maximum_counter_matches_closed_state() {
        const STEP: u64 = 0x9e3779b97f4a7c15;
        let resident = hash32(b"resident", 1919);
        let challenger = hash32(b"challenger", 1919);
        assert_ne!(resident, challenger);
        // Explicit endpoint outcomes avoid executing billions of scalar draws.
        // The pre-existing heap minimum is larger than every resulting count,
        // so the parent leaves the entire heap and its resident item unchanged.
        for (old_count, amount, fp, count, draws) in [
            (u32::MAX, u32::MAX, challenger, 1, u32::MAX),
            (u32::MAX, u32::MAX - 1, resident, 1, u32::MAX - 1),
            (u32::MAX - 1, u32::MAX, challenger, 2, u32::MAX - 1),
        ] {
            for depth in [1, 3, 7] {
                for seed in [0, u64::MAX, 0u64.wrapping_sub(STEP)] {
                    let mut initial = TopK::new(1, 1, depth, 1.).unwrap();
                    initial.add(b"resident", old_count);
                    initial.set_seed(seed);
                    let raw = encoded(&initial);
                    let Sketch::TopK(mut reference) = Sketch::open(&raw).unwrap() else {
                        unreachable!()
                    };
                    let Sketch::TopK(mut candidate) = Sketch::open(&raw).unwrap() else {
                        unreachable!()
                    };
                    for row in 0..depth {
                        reference.set_bucket(row as usize, fp, count);
                    }
                    let state = (u128::from(seed)
                        + u128::from(STEP) * u128::from(draws) * u128::from(depth))
                        as u64;
                    reference.set_seed(state);
                    assert_eq!(candidate.add(b"challenger", amount), None);
                    assert_eq!(encoded(&candidate), encoded(&reference));
                    assert_eq!(candidate.list(), reference.list());
                    candidate.decay = 0.9;
                    reference.decay = 0.9;
                    for (item, amount) in [
                        (b"resident".as_slice(), 1),
                        (b"next".as_slice(), 7),
                        (b"challenger".as_slice(), 17),
                    ] {
                        assert_eq!(
                            candidate.add(item, amount),
                            parent_cached_add(&mut reference, item, amount),
                        );
                        assert_eq!(encoded(&candidate), encoded(&reference));
                        assert_eq!(candidate.list(), reference.list());
                    }
                }
            }
        }
    }
}
