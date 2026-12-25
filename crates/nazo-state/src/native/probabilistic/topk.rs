use super::{Cow, Reader, append, corrupt, hash32, invalid, io, take_array, zeros};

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
        Self::new_impl::<false>(k, width, depth, decay, 0)
    }
    pub fn new_bounded(
        k: u32,
        width: u32,
        depth: u32,
        decay: f64,
        byte_limit: usize,
    ) -> io::Result<Self> {
        Self::new_impl::<true>(k, width, depth, decay, byte_limit)
    }
    fn new_impl<const BOUNDED: bool>(
        k: u32,
        width: u32,
        depth: u32,
        decay: f64,
        byte_limit: usize,
    ) -> io::Result<Self> {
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
        if BOUNDED
            && bytes
                .saturating_add((k as usize).saturating_mul(std::mem::size_of::<TopKMember<'_>>()))
                .saturating_add(34)
                > byte_limit
        {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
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
    pub fn add_bounded(
        &mut self,
        item: &[u8],
        amount: u32,
        byte_limit: usize,
        work: &mut usize,
        bytes: &mut usize,
        reply_bytes: &mut usize,
    ) -> io::Result<Option<Vec<u8>>> {
        let charge = |left: &mut usize, n| -> io::Result<()> {
            *left = left
                .checked_sub(n)
                .ok_or_else(|| crate::resource_limit("sketch update exceeds work budget"))?;
            Ok(())
        };
        let depth = self.depth as usize;
        let k = self.k as usize;
        // Charge the two row passes, worst-case member comparisons and heap
        // repair. Preflight the actual colliding rows before the RNG mutates.
        charge(
            work,
            depth
                .saturating_mul(2)
                .saturating_add(k.saturating_mul(2))
                .saturating_add(k.checked_ilog2().unwrap_or(0) as usize + 1),
        )?;
        charge(
            bytes,
            item.len().saturating_mul(
                depth
                    .saturating_mul(2)
                    .saturating_add(k.saturating_mul(2))
                    .saturating_add(2),
            ),
        )?;
        let fingerprint = hash32(item, 1919);
        let collisions = (0..self.depth)
            .filter(|row| {
                let at = *row as usize * self.width as usize
                    + (hash32(item, *row) % self.width) as usize;
                let (fp, count) = self.bucket(at);
                count != 0 && fp != fingerprint
            })
            .count();
        charge(work, collisions.saturating_mul(amount as usize))?;
        let existing = self.find(item, fingerprint).is_some();
        let root_bytes = self.heap[0].item.as_ref().map_or(0, |m| m.len());
        let payload = self
            .heap
            .iter()
            .filter_map(|m| m.item.as_ref())
            .fold(0usize, |n, m| n.saturating_add(m.len()).saturating_add(4));
        let total = self
            .buckets
            .len()
            .saturating_add(34)
            .saturating_add(k.saturating_mul(std::mem::size_of::<TopKMember<'_>>()))
            .saturating_add(payload);
        if total.saturating_add(if existing {
            0
        } else {
            item.len().saturating_add(4).saturating_sub(root_bytes)
        }) > byte_limit
        {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        // The root is the only possible evicted item. Bound retained replies
        // before allocating/copying one across multiple updates.
        if !existing && reply_bytes.saturating_add(root_bytes).saturating_add(16) > byte_limit {
            return Err(crate::resource_limit("command reply exceeds budget"));
        }
        let value = self.add(item, amount);
        *reply_bytes = reply_bytes
            .saturating_add(value.as_ref().map_or(0, Vec::len))
            .saturating_add(16);
        Ok(value)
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
#[path = "../../../tests/unit/native/probabilistic/topk.rs"]
mod tests;
