//! Strong direct control: ordinary native Swiss tables, logical hash-group gates.
//! Internal bucket relocation cannot change logical gate membership. Only a
//! change in the group count redistributes members, under the exclusive guard.
use hashbrown::HashTable;
use std::borrow::Borrow;
use std::time::Instant;

#[derive(Debug)]
pub(crate) struct Record<K, V> {
    pub(crate) hash: u64,
    pub(crate) key: K,
    pub(crate) value: V,
    pub(crate) expires_at: Option<Instant>,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct StorageStats {
    pub resident_records: usize,
    pub physical_cells: usize,
    pub cell_capacity: usize,
    pub cell_stride_bytes: usize,
    pub cell_capacity_bytes: usize,
    pub auxiliary_capacity_bytes: usize,
}

pub(crate) struct RegionMap<K, V, const TARGET: usize> {
    groups: Vec<HashTable<Record<K, V>>>,
    deadlines: Vec<Option<Instant>>,
    pub(crate) next_expiry: Option<Instant>,
    len: usize,
}

#[inline]
fn lower(bound: &mut Option<Instant>, incoming: Option<Instant>) {
    if let Some(d) = incoming {
        *bound = Some(bound.map_or(d, |old| old.min(d)));
    }
}

#[inline]
fn leaf_hash(hash: u64, bits: u32) -> u64 {
    // Preserve hashbrown's high seven fingerprint bits. Merely shifting would
    // zero H2; rotating would move fixed group bits into H2. Low bucket bits
    // instead use the remaining bits after the group's low-bit prefix.
    const TAG: u64 = 0xfe00_0000_0000_0000;
    ((hash >> bits) & !TAG) | (hash & TAG)
}

impl<K: Eq, V, const TARGET: usize> RegionMap<K, V, TARGET> {
    pub(crate) fn new(capacity: usize) -> Self {
        assert!(TARGET.is_power_of_two());
        let count = capacity.div_ceil(TARGET).max(1).next_power_of_two();
        let per = capacity.div_ceil(count);
        Self {
            groups: (0..count).map(|_| HashTable::with_capacity(per)).collect(),
            deadlines: vec![None; count],
            next_expiry: None,
            len: 0,
        }
    }
    #[inline]
    pub(crate) fn group_for(&self, hash: u64) -> usize {
        hash as usize & (self.groups.len() - 1)
    }
    #[inline]
    fn bits(&self) -> u32 {
        self.groups.len().trailing_zeros()
    }
    pub(crate) fn len(&self) -> usize {
        self.len
    }
    pub(crate) fn storage_stats(&self) -> StorageStats {
        StorageStats {
            resident_records: self.len,
            physical_cells: self.groups.len(),
            cell_capacity: self.groups.iter().map(HashTable::capacity).sum(),
            cell_stride_bytes: std::mem::size_of::<Record<K, V>>(),
            cell_capacity_bytes: self.groups.iter().map(HashTable::allocation_size).sum(),
            auxiliary_capacity_bytes: self.groups.capacity()
                * std::mem::size_of::<HashTable<Record<K, V>>>()
                + self.deadlines.capacity() * std::mem::size_of::<Option<Instant>>(),
        }
    }
    #[inline]
    pub(crate) fn get(&self, at: (usize, usize)) -> Option<&Record<K, V>> {
        self.groups.get(at.0)?.get_bucket(at.1)
    }
    #[inline]
    pub(crate) fn find_record<Q: Eq + ?Sized>(&self, hash: u64, key: &Q) -> Option<&Record<K, V>>
    where
        K: Borrow<Q>,
    {
        self.groups[self.group_for(hash)].find(leaf_hash(hash, self.bits()), |r| {
            r.hash == hash && r.key.borrow() == key
        })
    }
    #[inline]
    pub(crate) fn find<Q: Eq + ?Sized>(&self, hash: u64, key: &Q) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        let group = self.group_for(hash);
        self.groups[group]
            .find_bucket_index(leaf_hash(hash, self.bits()), |r| {
                r.hash == hash && r.key.borrow() == key
            })
            .map(|bucket| (group, bucket))
    }
    #[inline]
    pub(crate) fn resolve<Q: Eq + ?Sized>(
        &self,
        hint: Option<(usize, usize)>,
        hash: u64,
        key: &Q,
    ) -> Option<(usize, usize)>
    where
        K: Borrow<Q>,
    {
        if let Some(at) = hint
            && at.0 == self.group_for(hash)
            && self
                .get(at)
                .is_some_and(|r| r.hash == hash && r.key.borrow() == key)
        {
            return Some(at);
        }
        self.find(hash, key)
    }
    // Reserve by the actual declared new-key hashes before the WAL decision.
    // There is no heap-side per-group counting structure: a fixed N declaration
    // is counted directly, as in the inherited exact-key duplicate check.
    pub(crate) fn reserve_hashes<const N: usize>(&mut self, hashes: [Option<u64>; N]) {
        let additional = hashes.iter().flatten().count();
        if additional == 0 {
            return;
        }
        let count = self
            .len
            .checked_add(additional)
            .expect("capacity overflow")
            .div_ceil(TARGET)
            .max(1)
            .next_power_of_two();
        if count > self.groups.len() {
            let replacement = (0..count)
                .map(|_| HashTable::with_capacity(TARGET))
                .collect();
            let old = std::mem::replace(&mut self.groups, replacement);
            self.deadlines = vec![None; count];
            self.next_expiry = None;
            for group in old {
                for record in group {
                    self.place(record);
                }
            }
        }
        let ids = hashes.map(|h| h.map(|h| self.group_for(h)));
        let bits = self.bits();
        for (i, id) in ids.iter().enumerate() {
            let Some(id) = id else { continue };
            if ids[..i].contains(&Some(*id)) {
                continue;
            }
            let needed = ids.iter().filter(|x| **x == Some(*id)).count();
            self.groups[*id].reserve(needed, |r| leaf_hash(r.hash, bits));
        }
    }
    fn place(&mut self, record: Record<K, V>) {
        let group = self.group_for(record.hash);
        let bits = self.bits();
        lower(&mut self.deadlines[group], record.expires_at);
        lower(&mut self.next_expiry, record.expires_at);
        self.groups[group].insert_unique(leaf_hash(record.hash, bits), record, |r| {
            leaf_hash(r.hash, bits)
        });
    }
    pub(crate) fn insert_absent(
        &mut self,
        key: K,
        hash: u64,
        value: V,
        expires_at: Option<Instant>,
    ) {
        // Caller reserves the actual group before durability. A bucket resize
        // inside reserve is safe because its whole group membership is unchanged.
        debug_assert!(
            self.groups[self.group_for(hash)].capacity() > self.groups[self.group_for(hash)].len()
        );
        self.place(Record {
            hash,
            key,
            value,
            expires_at,
        });
        self.len += 1;
    }
    pub(crate) fn replace(
        &mut self,
        at: (usize, usize),
        value: V,
        expires_at: Option<Instant>,
    ) -> V {
        lower(&mut self.next_expiry, expires_at);
        lower(&mut self.deadlines[at.0], expires_at);
        let r = self.groups[at.0].get_bucket_mut(at.1).unwrap();
        r.expires_at = expires_at;
        std::mem::replace(&mut r.value, value)
    }
    pub(crate) fn renew(&mut self, at: (usize, usize), expires_at: Option<Instant>) {
        lower(&mut self.next_expiry, expires_at);
        lower(&mut self.deadlines[at.0], expires_at);
        self.groups[at.0].get_bucket_mut(at.1).unwrap().expires_at = expires_at;
    }
    pub(crate) fn remove(&mut self, at: (usize, usize)) -> Record<K, V> {
        self.len -= 1;
        self.groups[at.0]
            .get_bucket_entry(at.1)
            .ok()
            .unwrap()
            .remove()
            .0
    }
    pub(crate) fn sweep(&mut self, now: Instant) -> (usize, usize, Vec<Record<K, V>>) {
        let mut examined = 0;
        let mut due = 0;
        let mut retired = Vec::new();
        let mut next = None;
        for (group, gate) in self.groups.iter_mut().zip(&mut self.deadlines) {
            if gate.is_some_and(|d| d <= now) {
                due += 1;
                examined += group.len();
                let mut exact = None;
                retired.extend(group.extract_if(|r| {
                    if r.expires_at.is_some_and(|d| d <= now) {
                        true
                    } else {
                        lower(&mut exact, r.expires_at);
                        false
                    }
                }));
                *gate = exact;
            }
            lower(&mut next, *gate);
        }
        self.len -= retired.len();
        self.next_expiry = next;
        (examined, due, retired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;
    #[test]
    fn high_tags_survive_prefix_removal() {
        for bits in 0..20 {
            for tag in 0..128u64 {
                let hash = (tag << 57) | 0x0012_3456_789a_bcde;
                assert_eq!(leaf_hash(hash, bits) >> 57, tag);
                assert_eq!(leaf_hash(hash, bits) & 1023, (hash >> bits) & 1023);
            }
        }
    }
    #[test]
    fn colliding_bucket_growth_and_global_regrouping_preserve_sparse_deadlines() {
        let mut m = RegionMap::<u64, u64, 16>::new(0);
        let now = Instant::now();
        let future = now + Duration::from_secs(1000);
        for key in 0..513 {
            m.reserve_hashes([Some(0)]);
            m.insert_absent(key, 0, key, Some(if key == 7 { now } else { future }));
        }
        assert!(m.groups.len() > 1);
        assert_eq!(m.find(0, &999), None);
        let stale = m.find(0, &9).unwrap();
        let old = m.remove(stale);
        assert_eq!(old.value, 9);
        m.reserve_hashes([Some(0)]);
        m.insert_absent(777, 0, 777, Some(future));
        assert_eq!(m.resolve(Some(stale), 0, &9), None);
        let (_, _, dead) = m.sweep(now);
        assert_eq!(dead.len(), 1);
        assert_eq!(dead[0].key, 7);
        assert_eq!(m.len(), 512);
        for key in 0..513 {
            assert_eq!(m.find(0, &key).is_some(), key != 7 && key != 9);
        }
    }
    #[test]
    fn exact_native_death_and_hash_aware_batch_reservation() {
        struct Payload(Arc<AtomicUsize>);
        impl Drop for Payload {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let deaths = Arc::new(AtomicUsize::new(0));
        let mut m = RegionMap::<u64, Payload, 16>::new(0);
        for block in 0..20u64 {
            let hashes = std::array::from_fn::<_, 8, _>(|i| Some(block * 8 + i as u64));
            m.reserve_hashes(hashes);
            let before: usize = m.groups.iter().map(HashTable::allocation_size).sum();
            for h in hashes.into_iter().flatten() {
                m.insert_absent(h, h, Payload(deaths.clone()), None);
            }
            let after: usize = m.groups.iter().map(HashTable::allocation_size).sum();
            assert_eq!(
                before, after,
                "no bucket allocation after batch reservation"
            );
        }
        assert_eq!(deaths.load(Ordering::Relaxed), 0);
        drop(m);
        assert_eq!(deaths.load(Ordering::Relaxed), 160);
    }
}
