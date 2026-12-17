use super::super::RetiredPayload;
use super::ranks::Ranks;
use super::*;
use crate::native::{ScoreEdit, ScoreEdits, ScoreView};
pub struct NativeZSet {
    rows: Ranks<128>,
    suffix: Box<[u8]>,
    image: OnceLock<Box<[u8]>>,
    totals: Arc<Totals>,
}
impl NativeZSet {
    pub(crate) fn visit_range(
        &self,
        mut range: std::ops::Range<usize>,
        mut visit: impl FnMut(&[u8], f64) -> io::Result<()>,
    ) -> io::Result<()> {
        while !range.is_empty() {
            let (start, block) = self.rows.block(range.start);
            let end = range.end.min(start + block.len());
            for i in range.start - start..end - start {
                let id = block.at(i);
                let (k, s) = self.rows.entry(id);
                visit(k, s)?;
            }
            range.start = end;
        }
        Ok(())
    }
    pub(crate) fn block(&self, i: usize) -> (usize, &Ids) {
        self.rows.block(i)
    }
    #[inline]
    pub(crate) fn by_id(&self, id: u32) -> (&[u8], f64) {
        self.rows.entry(id)
    }

    pub(crate) fn canonical_len(&self) -> usize {
        6 + self.rows.width
    }
    pub(super) fn len(&self) -> usize {
        self.canonical_len() + self.suffix.len()
    }
    pub(super) fn owner_bytes(&self) -> usize {
        size_of::<Container>() + self.suffix.len() + self.rows.bytes()
    }
    pub(super) fn suffix(&self) -> &[u8] {
        &self.suffix
    }
    pub(super) fn invalidate(&mut self) -> Option<Box<[u8]>> {
        let image = self.image.take()?;
        self.totals.resident_delta(image.len().wrapping_neg());
        Some(image)
    }
    pub(crate) fn write_zset(&self, out: &mut impl io::Write) -> io::Result<()> {
        let n = self.rows.len();
        out.write_all(&[crate::native::ESC, b'z'])?;
        out.write_all(&(n as u32).to_le_bytes())?;
        if n < 128 || self.rows.width > u32::MAX as usize {
            return self.rows.visit(false, |id| {
                let (k, v) = self.rows.entry(id);
                out.write_all(&v.to_le_bytes())?;
                let l = (k.len() as u32).to_le_bytes();
                out.write_all(&l)?;
                out.write_all(k)?;
                out.write_all(&l)
            });
        }
        // Canonical ordinals depend on name order, not on physical ids. No
        // member payload is copied to build the translation for a snapshot.
        let mut ids = vec![0u32; n];
        let mut off = 0u32;
        let mut i = 0;
        self.rows.visit(true, |id| {
            ids[id as usize] = i;
            i += 1;
            out.write_all(&off.to_le_bytes())?;
            off += 8 + self.rows.entry(id).0.len() as u32;
            Ok(())
        })?;
        self.rows
            .visit(false, |id| out.write_all(&ids[id as usize].to_le_bytes()))?;
        self.rows.visit(true, |id| {
            let (k, s) = self.rows.entry(id);
            out.write_all(&s.to_le_bytes())?;
            out.write_all(k)
        })
    }
    pub(super) fn encode(&self) -> Box<[u8]> {
        let mut raw = Vec::with_capacity(self.len());
        self.write_zset(&mut raw).unwrap();
        raw.extend_from_slice(&self.suffix);
        raw.into_boxed_slice()
    }
    pub(super) fn image(&self) -> &[u8] {
        self.image.get_or_init(|| {
            let b = self.encode();
            self.totals.resident_delta(b.len());
            b
        })
    }
    pub(super) fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }
    pub(in crate::byte_memory) fn borrow_zset(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
    pub(super) fn projected(&self, ops: &ScoreEdits) -> io::Result<usize> {
        let mut n = self.rows.len();
        let mut size = self.canonical_len();
        let mut seen = std::collections::BTreeSet::new();
        for (k, s) in ops {
            if (ops.len() > 1 && !seen.insert(k))
                || k.len() > u32::MAX as usize
                || s.is_some_and(|v| v.is_nan() || v.to_bits() == (-0.0f64).to_bits())
            {
                return Err(io::ErrorKind::InvalidData.into());
            }
            match (self.rows.score(k), s) {
                (None, None) => return Err(io::ErrorKind::InvalidData.into()),
                (None, Some(_)) => {
                    size += 16 + k.len();
                    n += 1
                }
                (Some(_), None) => {
                    size -= 16 + k.len();
                    n -= 1
                }
                _ => {}
            }
        }
        if n > u32::MAX as usize {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(if n == 0 { 0 } else { size })
    }
}
impl Drop for NativeZSet {
    fn drop(&mut self) {
        self.invalidate();
    }
}
impl ScoreView for NativeZSet {
    fn resident(&self) -> Option<&Self> {
        Some(self)
    }
    fn owned_value(&self) -> Option<Vec<u8>> {
        let mut bytes = Vec::with_capacity(self.canonical_len());
        self.write_zset(&mut bytes).expect("write to Vec");
        Some(bytes)
    }
    fn count(&self) -> usize {
        self.rows.len()
    }
    fn score(&self, k: &[u8]) -> Option<f64> {
        self.rows.score(k)
    }
    fn rank_of(&self, k: &[u8], s: f64) -> usize {
        self.rows.rank(k, s)
    }
    fn nth(&self, i: usize) -> (&[u8], f64) {
        self.rows.nth(i)
    }
}
impl Table {
    pub(in crate::byte_memory) fn resident_zset(&self, b: Bucket) -> Option<&NativeZSet> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => match c.as_ref() {
                    Container::ZSet(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => match c.as_ref() {
                    Container::ZSet(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
        }
    }
}

impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn mutate_zset(&mut self, change: impl FnOnce(&mut NativeZSet)) -> Option<RetiredPayload> {
        let Self::Native(c) = self else {
            unreachable!()
        };
        let Container::ZSet(h) = c.as_mut() else {
            unreachable!()
        };
        change(h);
        if h.count() < 64 {
            let raw = h.encode();
            return Some(std::mem::replace(self, Self::Raw(raw.into())).into_owner());
        }
        h.invalidate().map(|b| Payload::Raw(b.into_vec()))
    }
}
impl Table {
    pub(super) fn publish_zset(
        &mut self,
        b: Bucket,
        edits: &ScoreEdits,
        len: usize,
    ) -> Option<RetiredPayload> {
        let retired = self.mutate_zset(b, |h| {
            for (k, s) in edits {
                if let Some(s) = s {
                    h.rows.set(k, *s);
                } else {
                    h.rows.delete(k);
                }
            }
        });
        debug_assert_eq!(
            self.resident_zset(b).map_or_else(
                || self.physical_entry(b).value.len(),
                NativeZSet::canonical_len
            ),
            len
        );
        retired
    }
    fn mutate_zset(
        &mut self,
        b: Bucket,
        change: impl FnOnce(&mut NativeZSet),
    ) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(_) => unreachable!(),
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let retired = row.data.mutate_zset(change);

                self.heap.allocated = self.heap.allocated - old + row.footprint();
                retired
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let key_len = row.bytes.len() - (row.value_len & !PACKED_NO_EVICT);
                let retired = row.bytes.mutate_zset(change);
                row.value_len = (row.value_len & PACKED_NO_EVICT) | (row.bytes.len() - key_len);
                self.long.allocated = self.long.allocated - old + row.footprint();
                retired
            }
        }
    }

    pub(in crate::byte_memory) fn prepare_zset(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
    ) -> Option<Box<NativeZSet>> {
        if matches!(b, Bucket::Short(_)) || self.is_container(b) {
            return None;
        }
        let rows = Ranks::from_index(self.physical_entry(b).value)?;
        Some(Box::new(NativeZSet {
            rows,
            suffix: if matches!(b, Bucket::Long(_)) {
                key.into()
            } else {
                Box::default()
            },
            totals: totals.clone(),
            image: OnceLock::new(),
        }))
    }
}
impl ByteStore {
    pub(crate) fn edit_zset_index(
        &self,
        key: &[u8],
        fixed: bool,
        edit: &mut ScoreEdit<'_>,
        submit: impl FnOnce(&ScoreEdits, usize, usize, Option<Instant>, bool) -> io::Result<()>,
    ) -> Option<io::Result<()>> {
        if Self::search_metadata_key(key) {
            return None;
        }
        let (hash, id) = self.write_route(key);
        let mut prior = None;
        let mut retired = None;
        let mut prepared = None;
        let guard = self.shards[id].table.prepare();
        if self.set_needs_index(key) {
            return None;
        }
        let b = guard.find(hash, key)?;
        let at = guard.set_deadline_at(b);
        if at.is_some_and(|d| !fixed || d <= Instant::now()) {
            return None;
        }
        let base = if let Some(h) = guard.resident_zset(b) {
            h
        } else {
            prepared.insert(guard.prepare_zset(b, key, &self.totals)?)
        };
        let ops = match edit(base, at) {
            Ok(ops) => ops,
            Err(e) => return Some(Err(e)),
        };
        let len = match base.projected(&ops) {
            Ok(n) => n,
            Err(e) => return Some(Err(e)),
        };
        if !ops.is_empty()
            && let Err(e) = submit(
                &ops,
                base.canonical_len(),
                len,
                at,
                guard.bucket_protected(b),
            )
        {
            return Some(Err(e));
        }
        let mut t = guard.track();
        if len == 0 {
            t.touch(key);
            retired = t.remove(b);
        } else {
            if let Some(h) = prepared {
                prior = Some(t.install_directory(b, Container::ZSet(*h)))
            }
            if !ops.is_empty() {
                retired = t.publish_zset(b, &ops, len);
                t.modified(b);
                t.touch(key);
            } else {
                t.observe_set(b)
            }
        }
        drop(t);
        drop((prior, retired));
        Some(Ok(()))
    }
}

#[cfg(feature = "persistence")]
impl ByteStore {
    pub(crate) fn restore_scores(
        &mut self,
        key: &[u8],
        before: usize,
        at: Option<Instant>,
        effects: &ScoreEdits,
        len: usize,
        protect: bool,
    ) -> io::Result<bool> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "zset predecessor mismatch");
        let b = t.find(hash, key).ok_or_else(invalid)?;
        if t.set_deadline_at(b) != at {
            return Err(invalid());
        }
        if t.resident_zset(b).is_none() {
            let Some(h) = t.prepare_zset(b, key, &self.totals) else {
                return Ok(false);
            };
            t.install_directory(b, Container::ZSet(*h));
        }
        let h = t.resident_zset(b).unwrap();
        if len == 0 || h.canonical_len() != before || h.projected(effects)? != len {
            return Err(invalid());
        }
        t.publish_zset(b, effects, len);
        t.set_no_evict(b, protect);
        Ok(true)
    }
}

// Staging owns only the touched members. Rank corrections use the old
// positions for removals and the final positions for insertions.
type Changes = std::collections::BTreeMap<Vec<u8>, Option<f64>>;
pub(super) struct Pending<'a> {
    pub(super) row: usize,
    key: &'a [u8],
    base: &'a NativeZSet,
    deadline: Option<Instant>,
    protected: bool,
    access: Option<crate::AccessState>,
    notify: fn(&[u8]),
    edits: std::cell::RefCell<Changes>,
    changed: std::cell::Cell<bool>,
    count: std::cell::Cell<usize>,
}
struct View<'a> {
    base: &'a NativeZSet,
    changes: &'a Changes,
    n: usize,
}
impl ScoreView for View<'_> {
    fn count(&self) -> usize {
        self.n
    }
    fn score(&self, k: &[u8]) -> Option<f64> {
        self.changes
            .get(k)
            .copied()
            .unwrap_or_else(|| self.base.score(k))
    }
    fn rank_of(&self, k: &[u8], s: f64) -> usize {
        let mut i = self.base.rank_of(k, s);
        for (m, v) in self.changes {
            let before = |x: f64| (x, m.as_slice()) < (s, k);
            i -= usize::from(self.base.score(m).is_some_and(before));
            i += usize::from(v.is_some_and(before));
        }
        i
    }
    fn nth(&self, i: usize) -> (&[u8], f64) {
        let mut r = i;
        let mut removed = smallvec::SmallVec::<[usize; 8]>::new();
        for (m, v) in self.changes {
            if let Some(s) = v {
                let pos = self.rank_of(m, *s);
                if pos == i {
                    return (m, *s);
                }
                r -= usize::from(pos < i)
            }
            if let Some(old) = self.base.score(m) {
                removed.push(self.base.rank_of(m, old))
            }
        }
        removed.sort_unstable();
        for x in removed {
            if x <= r {
                r += 1
            }
        }
        self.base.nth(r)
    }
}
impl<'a> Batch<'a> {
    pub(super) fn score_row(&self, k: &[u8]) -> Option<&Pending<'a>> {
        let (a, b) = self.score_range.get();
        let rows = &self.scores[a..b];
        rows.binary_search_by_key(&k, |p| p.key)
            .ok()
            .map(|i| &rows[i])
    }
}
impl<'a> Pending<'a> {
    pub(super) fn new(
        row: usize,
        key: &'a [u8],
        base: &'a NativeZSet,
        deadline: Option<Instant>,
        protected: bool,
        access: Option<crate::AccessState>,
        notify: fn(&[u8]),
    ) -> Self {
        Self {
            row,
            key,
            base,
            deadline,
            protected,
            access,
            notify,
            edits: Default::default(),
            changed: false.into(),
            count: base.count().into(),
        }
    }
    pub(super) fn metadata(&self) -> (usize, Option<Instant>) {
        if let Some(a) = &self.access {
            a.reference().observe();
        }
        (self.count.get(), self.deadline)
    }
    pub(super) fn with<R>(&self, f: impl FnOnce(&dyn ScoreView) -> R) -> R {
        f(&View {
            base: self.base,
            changes: &self.edits.borrow(),
            n: self.count.get(),
        })
    }
    pub(super) fn edit(&self, edit: &mut ScoreEdit<'_>) -> io::Result<()> {
        let ops = self.with(|v| edit(v, self.deadline))?;
        if ops.is_empty() {
            self.metadata();
            return Ok(());
        }
        for (k, v) in ops {
            let base = self.base.score(&k);
            let mut edits = self.edits.borrow_mut();
            let prev = edits.get(&k).copied().unwrap_or(base);
            self.count
                .set(self.count.get() - usize::from(prev.is_some()) + usize::from(v.is_some()));
            if base == v {
                edits.remove(&k);
            } else {
                edits.insert(k, v);
            }
        }
        if let Some(a) = &self.access {
            a.reference().modified()
        }
        self.changed.set(true);
        (self.notify)(self.key);
        Ok(())
    }
    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        let changed = self.changed.get();
        let access = self.access.as_ref().map(|a| a.word());
        if !changed && access.is_none() {
            return Ok(None);
        }
        if self.count.get() == 0 {
            return Ok(Some(crate::Change::Delete.into()));
        }
        let ops: ScoreEdits = self.edits.take().into_iter().collect();
        let previous = ops.iter().map(|(k, _)| self.base.score(k)).collect();
        let after = self.base.projected(&ops)?;
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            ContainerDelta {
                effects: Effects::Scores {
                    ops,
                    after,
                    previous,
                },
                previous: self.deadline,
                deadline: self.deadline,
                protected: self.protected,
                timed: false,
                len: self.base.canonical_len(),
                count: self.base.count(),
                terms: 0,
                changed,
                access,
            },
        ))))
    }
}

impl ByteStore {
    // A single memory edit needs neither an owned effect nor a second route
    // through the key table. Resolve both member presence and the slot once.
    pub(crate) fn store_score_member(
        &self,
        key: &[u8],
        member: &[u8],
        score: Option<f64>,
    ) -> Option<io::Result<usize>> {
        if Self::search_metadata_key(key) || member.len() > u32::MAX as usize {
            return None;
        }
        let route = self.write_route(key);
        let mut prior = None;
        let guard = self.shards[route.1].table.prepare();
        if self.set_delta_blocked(key) || self.set_needs_index(key) {
            return None;
        }
        let b = guard.find(route.0, key)?;
        let at = guard.set_deadline_at(b);
        if at.is_some_and(|v| v <= Instant::now()) {
            return None;
        }
        let prepared = if guard.resident_zset(b).is_none() {
            if let Some(z) = guard.prepare_zset(b, key, &self.totals) {
                Some(z)
            } else {
                if guard.is_container(b) {
                    return None;
                }
                let raw = guard.physical_entry(b).value;
                let (mut change, result) =
                    match crate::native::sorted_set::compact_edit(raw, member, score)? {
                        Ok(v) => v,
                        Err(e) => return Some(Err(e)),
                    };
                if matches!(change, crate::Change::Keep) {
                    return Some(Ok(result));
                }
                if let crate::Change::Put { expires_at, .. } = &mut change {
                    *expires_at = at
                }
                let keep = guard.bucket_protected(b);
                let retired = self.apply_change(
                    &mut guard.track(),
                    route,
                    key,
                    Some(b),
                    crate::byte_memory::transaction::RowChange::Value(change).inherit(keep),
                );
                drop(retired);
                return Some(Ok(result));
            }
        } else {
            None
        };
        let base = prepared.as_deref().or_else(|| guard.resident_zset(b))?;
        let loc = base.rows.find(member);
        let old = loc.1.map(|id| base.rows.entry(id).1);
        if old.is_none() && score.is_some() && base.count() == u32::MAX as usize {
            return Some(Err(io::ErrorKind::InvalidInput.into()));
        }
        let mut t = guard.track();
        if let Some(z) = prepared {
            prior = Some(t.install_directory(b, Container::ZSet(*z)))
        }
        let mut retired = None;
        if old != score {
            retired = t.mutate_zset(b, |z| {
                if let Some(s) = score {
                    z.rows.put_at(member, s, loc);
                } else {
                    z.rows.remove_at(member, loc.0, loc.1.unwrap())
                }
            });
            t.modified(b);
            t.touch(key);
        }
        drop(t);
        drop((prior, retired));
        Some(Ok(usize::from(old.is_some() != score.is_some())))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        ByteStore, Change,
        native::{Native, encode_sorted_set},
    };
    use std::collections::BTreeMap;

    #[test]
    fn score_order_and_lazy_images_follow_dense_id_relocations() {
        let db = ByteStore::new(4);
        let api = Native::new(&db);
        let k = b"long-key-for-zset\0and-suffix";
        let members: Vec<_> = (0..1300u32)
            .map(|j| {
                if j == 0 {
                    return vec![];
                }
                let mut v = vec![0; (j % 57) as usize];
                v.extend_from_slice(&j.to_be_bytes());
                v
            })
            .collect();
        let mut data = BTreeMap::new();
        let mut seed = 17u64;
        for i in 0..14000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let m = members[if i < 1300 {
                i
            } else if i >= 12700 {
                i - 12700
            } else {
                (seed >> 32) as usize % members.len()
            }]
            .as_slice();
            if i >= 12700 || (i >= 1300 && seed % 3 == 1) {
                assert_eq!(
                    api.zrem(k, &[m]).unwrap(),
                    usize::from(data.remove(m).is_some())
                );
            } else {
                let s = match seed % 77 {
                    0 => f64::INFINITY,
                    1 => f64::NEG_INFINITY,
                    v => (v % 11) as f64,
                };
                assert_eq!(
                    api.zadd(k, m, s).unwrap(),
                    usize::from(data.insert(m, s).is_none())
                );
            }
            if i % 211 == 0 || [95, 96, 127, 128, 129, 1299].contains(&i) {
                let Change::Put { value, .. } = encode_sorted_set(data.clone()).unwrap() else {
                    panic!()
                };
                assert_eq!(db.get_owned(k).unwrap(), value);
                db.get(k, |v| assert_eq!(v.unwrap(), value)).unwrap();
                let mut rows: Vec<_> = data.iter().map(|(&m, &s)| (m.to_vec(), s)).collect();
                rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                assert_eq!(api.zrange_withscores(k, 0, -1).unwrap(), rows);
                assert_eq!(api.zcard(k).unwrap(), rows.len());
                assert!(api.zadd(k, m, f64::NAN).is_err());
                db.set(k, &value);
            }
        }
        assert!(db.get_owned(k).is_none());
    }
}
