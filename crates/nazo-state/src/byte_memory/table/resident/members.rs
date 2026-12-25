use super::{
    Arc, Bucket, ByteStore, Container, HashBytes, Heap, INITIAL_ITEMS, Instant, Leaf, MemberState,
    MemberTimes, NativeSet, PACKED_NO_EVICT, Payload, SHORT_KEY, Storage, Table, Totals, io,
};

#[cfg_attr(not(feature = "persistence"), allow(dead_code))]
pub(crate) struct MemberEdit<'a> {
    pub state: MemberState,
    pub member: &'a [u8],
    pub before: usize,
    pub after: usize,
}
type SetCommit<'a> = Option<(
    bool,
    &'a mut dyn FnMut(&[MemberEdit<'_>], Option<Instant>) -> io::Result<()>,
)>;
type Commit<'a> = Option<&'a mut dyn FnMut(&[MemberEdit<'_>]) -> io::Result<()>>;

#[derive(Default)]
struct RetiredSet {
    original: Option<Vec<u8>>,
    image: Option<Box<[u8]>>,
    demoted: Option<Box<Container>>,
}

const PROMOTE: usize = 64;
pub(super) const DEMOTE: usize = 32;
impl NativeSet {
    pub(in crate::byte_memory) fn should_promote(&self) -> bool {
        self.count >= PROMOTE
    }
    pub(crate) fn count(&self) -> usize {
        self.count
    }
    fn promote_timed(
        raw: &[u8],
        suffix: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<Self>> {
        // Validate offsets, ordering and widths before replacing a raw owner.
        let mut s = Self::empty(suffix, totals);
        let mut terms = MemberTimes::new();
        let mut prev = None;
        crate::native::visit_set_members(Some(raw), 0, |x, at| {
            if prev.is_some_and(|p| p >= x) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            prev = Some(x);
            if s.count.is_multiple_of(INITIAL_ITEMS) {
                s.leaves.push(Leaf::default());
            }
            let leaf = s.leaves.last_mut().unwrap();
            leaf.data.extend_from_slice(&(x.len() as u32).to_le_bytes());
            leaf.data.extend_from_slice(x);
            leaf.count += 1;
            s.count += 1;
            s.bytes += x.len();
            if let Some(ms) = at {
                terms.put(x, ms);
            }
            Ok(())
        })
        .ok()?;
        if terms.items.is_empty() || s.count < minimum {
            return None;
        }
        s.terms = Some(terms);
        for leaf in &mut s.leaves {
            leaf.data.shrink_to_fit();
            leaf.reindex();
            leaf.refresh();
            s.storage += leaf.capacity();
        }
        // Validate the raw directory without allocating a second byte image.
        let mut cursor = raw;
        if s.canonical_len() != raw.len() {
            return None;
        }
        cursor = &cursor[6..];
        let mut offset = 0;
        for (i, x) in s.sorted().enumerate() {
            if i > 0 && i.is_multiple_of(crate::native::ordered::STRIDE) {
                let expected = u64::from_le_bytes(cursor.get(..8)?.try_into().ok()?);
                if expected != offset {
                    return None;
                }
                cursor = &cursor[8..];
            }
            offset += 16 + x.len() as u64;
        }
        Some(s)
    }
    pub(super) fn promote(
        raw: &[u8],
        suffix: &[u8],
        totals: &Arc<Totals>,
        min: usize,
    ) -> Option<Box<Self>> {
        if matches!(raw, [crate::native::ESC, b'u' | b'U', ..]) {
            return Self::promote_timed(raw, suffix, totals, min);
        }
        if raw.len() < 6 || !matches!(raw[1], b'S' | b's') {
            return None;
        }
        let mut s = Self::empty(suffix, totals);
        // Bound the directory by the physical record count before allocating.
        let count = u32::from_le_bytes(raw[2..6].try_into().ok()?) as usize;
        if count < min || count > (raw.len() - 6) / 4 {
            return None;
        }
        s.leaves.reserve_exact(count.div_ceil(INITIAL_ITEMS));
        // Group validated records before allocating. Growing then shrinking each
        // leaf leaves size-class holes in the allocator.
        crate::native::ordered::visit_indexed_set(raw, |x| {
            if s.count.is_multiple_of(INITIAL_ITEMS) {
                s.leaves.push(Leaf::default());
            }
            let leaf = s.leaves.last_mut().unwrap();
            leaf.count += 1;
            leaf.stride += 4 + x.len();
            s.bytes += x.len();
            s.count += 1;
        })
        .ok()?;
        let mut records = &raw[raw.len() - s.bytes - 4 * s.count..];
        for leaf in &mut s.leaves {
            let (part, rest) = records.split_at(leaf.stride);
            records = rest;
            leaf.data = part.to_vec();
            leaf.reindex();
            leaf.refresh();
            s.storage += leaf.capacity();
        }

        Some(s)
    }
}
impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn promote(&mut self, suffix: &[u8], totals: &Arc<Totals>, minimum: usize) -> Option<Vec<u8>> {
        let Self::Raw(bytes) = self else { return None };
        let raw = bytes.as_ref();
        let image = &raw[..raw.len() - suffix.len()];
        let native = NativeSet::promote(image, suffix, totals, minimum)?;
        Some(self.install_container(Container::Set(*native)))
    }
    fn install_container(&mut self, native: Container) -> Vec<u8> {
        let Self::Raw(old) = std::mem::replace(self, Self::Native(Box::new(native))) else {
            unreachable!()
        };
        old.into()
    }
    fn edit(
        &mut self,
        suffix: &[u8],
        totals: &Arc<Totals>,
        xs: &[&[u8]],
        add: bool,
        retire: &mut RetiredSet,
        policy: (Commit, bool),
    ) -> Option<io::Result<usize>> {
        let (commit, replay) = policy;
        if matches!(self, Self::Raw(_)) {
            retire.original =
                Some(self.promote(suffix, totals, if replay { DEMOTE } else { PROMOTE })?);
        }
        let s = self.set_mut()?;
        if !add && xs.len() >= s.count() {
            return None;
        }
        if add && s.count().checked_add(xs.len())? > u32::MAX as usize {
            return None;
        }
        if let Some(commit) = commit {
            // Evaluate duplicates and no-ops against the locked predecessor.
            // All records go into one frame. Publication follows its ACK.
            let mut delta = smallvec::SmallVec::<[MemberEdit<'_>; 1]>::new();
            let mut unique = std::collections::BTreeSet::new();
            let mut n = s.count();
            let mut before = s.len() - s.suffix.len();
            for &x in xs {
                if (xs.len() > 1 && !unique.insert(x)) || s.contains(x) == add {
                    continue;
                }
                delta.push(next_edit(x, add, &mut n, &mut before));
            }
            if delta.is_empty() {
                return Some(Ok(0));
            }
            if delta.len() > 1 && n < DEMOTE {
                return None;
            }
            if let Err(err) = commit(&delta) {
                return Some(Err(err));
            }
        }
        let mut changed = 0;
        for &x in xs {
            if s.change(x, add) {
                changed += 1;
            }
        }
        if changed != 0 {
            if let Some(image) = s.invalidate() {
                retire.image = Some(image);
            }
            if s.count() < DEMOTE {
                let compact = Self::Raw(s.encode().into());
                if let Self::Native(old) = std::mem::replace(self, compact) {
                    retire.demoted = Some(old);
                }
            }
        }
        Some(Ok(changed))
    }
}
impl Table {
    pub(in crate::byte_memory) fn release_images(&mut self) -> Vec<Box<[u8]>> {
        let mut old = Vec::new();
        for row in self.heap.rows.iter_mut() {
            if let Some(b) = row.body.data.invalidate_image() {
                old.push(b)
            }
        }
        for row in self.long.rows.iter_mut() {
            if let Some(b) = row.body.bytes.invalidate_image() {
                old.push(b)
            }
        }
        old
    }
    pub(in crate::byte_memory) fn detach_for_patch(
        &mut self,
        b: Bucket,
    ) -> Option<crate::byte_memory::table::RetiredPayload> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i)?.body;
                let before = row.footprint();
                let old = row.data.detach()?;
                self.heap.allocated = self.heap.allocated - before + row.footprint();
                Some(old)
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i)?.body;
                let before = row.footprint();
                let old = row.bytes.detach()?;
                self.long.allocated = self.long.allocated - before + row.footprint();
                Some(old)
            }
        }
    }
    pub(in crate::byte_memory) fn prepare_set(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
        minimum: usize,
    ) -> Option<Box<NativeSet>> {
        if self.is_container(b) {
            return None;
        }
        let raw = self.physical_entry(b).value;
        if !matches!(raw, [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..]) {
            return None;
        }
        let suffix = if matches!(b, Bucket::Long(_)) {
            key
        } else {
            &[]
        };
        NativeSet::promote(raw, suffix, totals, minimum)
    }
    pub(super) fn promote_set(
        &mut self,
        b: Bucket,
        k: &[u8],
        totals: &Arc<Totals>,
    ) -> Option<Vec<u8>> {
        let base = self.prepare_set(b, k, totals, PROMOTE)?;
        Some(self.install_set(b, *base))
    }
    pub(in crate::byte_memory) fn install_set(&mut self, b: Bucket, base: NativeSet) -> Vec<u8> {
        self.install_directory(b, Container::Set(base))
    }
    pub(in crate::byte_memory) fn install_directory(
        &mut self,
        b: Bucket,
        base: Container,
    ) -> Vec<u8> {
        match b {
            Bucket::Heap(row) => {
                let bank = &mut self.heap;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated set predecessor")
                    .body;
                let before = body.footprint();
                let prior = body.data.install_container(base);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Long(row) => {
                let bank = &mut self.long;
                let body = &mut bank
                    .rows
                    .get_bucket_mut(row)
                    .expect("validated set predecessor")
                    .body;
                let before = body.footprint();
                let prior = body.bytes.install_container(base);
                bank.allocated = bank.allocated - before + body.footprint();
                prior
            }
            Bucket::Short(_) => unreachable!("indexed set exceeds inline capacity"),
        }
    }
    pub(super) fn bucket_protected(&self, b: Bucket) -> bool {
        match b {
            Bucket::Heap(j) => self.heap.rows.get_bucket(j).unwrap().body.no_evict(),
            Bucket::Long(j) => self.long.rows.get_bucket(j).unwrap().body.no_evict(),
            Bucket::Short(j) => self.short.physical_entry(j).no_evict,
        }
    }
    pub(super) fn set_deadline_at(&self, b: Bucket) -> Option<Instant> {
        match b {
            Bucket::Heap(i) => self.heap_bucket_expiry(i),
            Bucket::Long(i) => self.long.rows.get_bucket(i)?.expires_at,
            Bucket::Short(i) => self.short.physical_entry(i).expires_at,
        }
    }
    pub(in crate::byte_memory) fn resident(&self, b: Bucket) -> Option<&NativeSet> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => match c.as_ref() {
                    Container::Set(s) => Some(s),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => match c.as_ref() {
                    Container::Set(s) => Some(s),
                    _ => None,
                },
                _ => None,
            },
        }
    }
    pub(in crate::byte_memory) fn observe_set(&self, b: Bucket) {
        match b {
            Bucket::Heap(i) => {
                if let Some(a) = &self.heap.access {
                    a.inline(&self.heap.rows.get_bucket(i).unwrap().body.stamp)
                        .read_touch();
                }
            }
            Bucket::Long(i) => {
                if let Some(a) = &self.long.access {
                    a.observe(i)
                }
            }
            _ => {}
        }
    }
}
type Pop<'a> = Option<(&'a mut dyn FnMut(usize) -> usize, &'a mut Vec<u8>)>;

enum SetCursor<'a> {
    Native(super::directory::NativeSetCursor<'a>),
    Raw(crate::native::ordered::RawSetCursor<'a>),
}

impl<'a> SetCursor<'a> {
    #[inline(always)]
    fn len(&self) -> usize {
        match self {
            Self::Native(c) => c.len(),
            Self::Raw(c) => c.len(),
        }
    }
    #[inline(always)]
    fn current(&self) -> Option<&'a [u8]> {
        match self {
            Self::Native(c) => c.current(),
            Self::Raw(c) => c.current(),
        }
    }
    #[inline(always)]
    fn next_item(&mut self) -> io::Result<Option<&'a [u8]>> {
        match self {
            Self::Native(c) => Ok(c.next_item()),
            Self::Raw(c) => c.next_item(),
        }
    }
    #[inline(always)]
    fn seek(&mut self, target: &[u8]) -> io::Result<Option<&'a [u8]>> {
        match self {
            Self::Native(c) => Ok(c.seek(target)),
            Self::Raw(c) => c.seek(target),
        }
    }
}

impl ByteStore {
    pub(crate) fn resident_intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        check: impl FnOnce() -> io::Result<()>,
        mut visit: Option<crate::native::SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        if keys.is_empty() || keys.len() > crate::byte_memory::MAX_READ_KEYS {
            return Ok(None);
        }
        let mut hashes: smallvec::SmallVec<[u64; 8]> =
            smallvec::SmallVec::with_capacity(keys.len());
        for k in keys {
            hashes.push(self.hash.hash_bytes(k));
        }
        let mut tables: smallvec::SmallVec<[Option<parking_lot::RwLockReadGuard<'_, Table>>; 8]> =
            smallvec::SmallVec::with_capacity(keys.len());
        tables.resize_with(keys.len(), || None);
        let mut slots: smallvec::SmallVec<[u8; 8]> = smallvec::smallvec![0; keys.len()];
        self.lock_snapshot_shards(&hashes, &mut tables, &mut slots);
        check()?;
        let now = Instant::now();
        let mut cursors: smallvec::SmallVec<[SetCursor<'_>; 8]> =
            smallvec::SmallVec::with_capacity(keys.len());
        let mut seen: smallvec::SmallVec<[(u8, u8, usize); 8]> =
            smallvec::SmallVec::with_capacity(keys.len());
        let mut any_empty = false;
        let mut observed: smallvec::SmallVec<[(u8, Bucket); 8]> =
            smallvec::SmallVec::with_capacity(keys.len());
        for ((key, h), slot) in keys.iter().zip(hashes).zip(slots) {
            let t = tables[usize::from(slot)].as_ref().unwrap();
            let Some(b) = t.find(h, key) else {
                any_empty = true;
                continue;
            };
            if t.set_deadline_at(b).is_some_and(|at| at <= now) {
                any_empty = true;
                continue;
            }
            observed.push((slot, b));
            let b_key = match b {
                Bucket::Short(i) => (slot, 0u8, i),
                Bucket::Heap(i) => (slot, 1u8, i),
                Bucket::Long(i) => (slot, 2u8, i),
            };
            if seen.contains(&b_key) {
                continue;
            }
            seen.push(b_key);
            if let Some(s) = t.resident(b) {
                if s.terms.is_some() {
                    return Ok(None);
                }
                if s.count() == 0 {
                    any_empty = true;
                } else {
                    cursors.push(SetCursor::Native(s.cursor()));
                }
            } else if t.is_container(b) {
                return Err(crate::native::wrong_type());
            } else {
                let raw = t.physical_entry(b).value;
                if matches!(raw, [crate::native::ESC, b'u' | b'U', ..]) {
                    return Ok(None);
                }
                let cursor = crate::native::ordered::RawSetCursor::open(raw)?;
                if cursor.len() == 0 {
                    any_empty = true;
                } else {
                    cursors.push(SetCursor::Raw(cursor));
                }
            }
        }
        for (slot, b) in observed {
            tables[usize::from(slot)].as_ref().unwrap().observe_set(b);
        }
        if any_empty || cursors.is_empty() {
            return Ok(Some(0));
        }
        if cursors.len() == 1 {
            let total = cursors[0].len();
            let cap = if limit == 0 { total } else { limit.min(total) };
            let Some(emit) = visit.as_deref_mut() else {
                return Ok(Some(cap));
            };
            let mut n = 0;
            if let Some(mut cur) = cursors[0].current() {
                loop {
                    emit(cur)?;
                    n += 1;
                    if n == cap {
                        break;
                    }
                    let Some(next) = cursors[0].next_item()? else {
                        break;
                    };
                    cur = next;
                }
            }
            return Ok(Some(n));
        }
        cursors.sort_unstable_by_key(SetCursor::len);
        let mut target = match cursors[0].current() {
            Some(x) => x,
            None => return Ok(Some(0)),
        };
        let mut matches = 1usize;
        let mut idx = 1usize;
        let mut count = 0usize;
        let k = cursors.len();
        while let Some(val) = cursors[idx].seek(target)? {
            if val == target {
                matches += 1;
                if matches == k {
                    if let Some(emit) = visit.as_deref_mut() {
                        emit(target)?;
                    }
                    count += 1;
                    if limit != 0 && count == limit {
                        break;
                    }
                    let Some(next) = cursors[0].next_item()? else {
                        break;
                    };
                    target = next;
                    matches = 1;
                    idx = 1;
                    continue;
                }
            } else {
                target = val;
                matches = 1;
            }
            idx += 1;
            if idx == k {
                idx = 0;
            }
        }
        Ok(Some(count))
    }

    #[inline]
    pub(crate) fn visit_set_index<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(crate::native::SetView) -> R,
    ) -> Option<R> {
        use crate::native::SetView;
        let h = self.hash.hash_bytes(key);
        let t = self.shards[self.shard_id(h)].table.read();
        if key.len() <= SHORT_KEY
            && !t.short.is_empty()
            && let Some(v) = t.short.lookup(h, key, Instant::now)
        {
            return Some(f(SetView::Bytes(Some(v))));
        }
        let b = if key.len() > SHORT_KEY {
            Bucket::Long(t.long.find(h, key)?)
        } else {
            Bucket::Heap(t.heap.find(h, key)?)
        };
        if t.set_deadline_at(b).is_some_and(|at| at <= Instant::now()) {
            return None;
        }
        t.observe_set(b);
        if let Some(s) = t.resident(b) {
            return Some(f(SetView::Resident(s)));
        }
        if let Some(z) = t.resident_sequence(b) {
            return Some(f(z.pages.view(None)));
        }
        if let Some(z) = t.resident_zset(b) {
            return Some(f(SetView::Scores(z)));
        }
        if let Some(h) = t.resident_hash(b) {
            return Some(f(SetView::Hash(h)));
        }
        let raw = match b {
            Bucket::Heap(i) => t.heap.rows.get_bucket(i)?.body.value(),
            Bucket::Long(i) => t.long.rows.get_bucket(i)?.body.value(),
            _ => unreachable!(),
        };
        Some(f(SetView::Bytes(Some(raw))))
    }
    // Only a search-enabled build can prove a key is unrelated to a catalog.
    // Call under the target lock, including for keys moved between namespaces.
    pub(in crate::byte_memory) fn set_needs_index(&self, key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            self.search_cache().matches(key)
        }
        #[cfg(not(feature = "search"))]
        {
            let _ = key;
            self.opaque_search_catalog()
        }
    }
    #[cfg(test)]
    pub(crate) fn read_set_index<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(&NativeSet) -> R,
    ) -> Option<R> {
        let h = self.hash.hash_bytes(key);
        let t = self.shards[self.shard_id(h)].table.read();
        let b = t.find(h, key)?;
        let s = t.resident(b)?;
        if t.deadline(h, key)?.is_some_and(|at| at <= Instant::now()) {
            return None;
        }
        t.observe_set(b);
        Some(f(s))
    }
    pub(in crate::byte_memory) fn set_delta_blocked(&self, key: &[u8]) -> bool {
        #[cfg(feature = "search")]
        {
            self.search_cache().requires_plan(key, false)
        }
        #[cfg(not(feature = "search"))]
        {
            self.set_needs_index(key)
        }
    }
    pub(crate) fn edit_set_index(
        &self,
        key: &[u8],
        xs: &[&[u8]],
        add: bool,
        submit: SetCommit<'_>,
        replay: bool,
        pop: Pop<'_>,
    ) -> Option<io::Result<usize>> {
        if Self::search_metadata_key(key) || xs.iter().any(|x| x.len() > u32::MAX as usize) {
            return None;
        }
        let h = self.hash.hash_bytes(key);
        let mut retire = RetiredSet::default();
        let guard = self.shards[self.shard_id(h)].table.prepare();
        // This operation only mutates a verified Set predecessor. A matching
        // HASH/JSON prefix alone cannot make that Set a document. Creation
        // and type changes still go through the ordinary indexed path.
        if !replay && self.set_delta_blocked(key) {
            return None;
        }
        let b = guard.find(h, key)?;
        // The bucket is already locked. A raw, permanent single-member edit
        // needs neither a materialized entry nor container/commit metadata.
        if let (true, [member], None, false, None, Bucket::Heap(i)) =
            (add, xs, submit.as_ref(), replay, pop.as_ref(), b)
            && let Some(row) = guard.heap.rows.get_bucket(i)
            && row.body.is_permanent()
            && let Payload::Raw(raw) = &row.body.data
            && let Some(plan) = crate::native::Insertion::plan(raw, member)
        {
            match plan {
                Err(e) => return Some(Err(e)),
                Ok(None) => {
                    if let Some(access) = guard.heap.access.as_ref() {
                        access.inline(&row.body.stamp).observe();
                    }
                    return Some(Ok(0));
                }
                Ok(Some(insert)) if guard.heap_only() => {
                    let protected = row.body.no_evict();
                    drop(guard.replace_heap(
                        i,
                        key,
                        protected,
                        None,
                        |heap| {
                            let Payload::Raw(v) = &mut heap.data else {
                                unreachable!()
                            };
                            insert.apply(v);
                            None
                        },
                        |_, _| {},
                    ));
                    return Some(Ok(1));
                }
                Ok(Some(_)) => {}
            }
        }
        if guard.resident(b).is_some_and(|s| s.terms.is_some()) {
            return None;
        }
        let deadline = guard.set_deadline_at(b);
        if deadline.is_some_and(|at| {
            submit.as_ref().is_some_and(|(fixed, _)| !*fixed) || at <= Instant::now()
        }) {
            return None;
        }
        let mut callback;
        let commit: Commit<'_> = if let Some((_, send)) = submit {
            callback = |edits: &[MemberEdit<'_>]| send(edits, deadline);
            Some(&mut callback)
        } else {
            None
        };
        if pop.is_none() && guard.resident(b).is_none() {
            let row = guard.physical_entry(b);
            let raw = row.value;
            if !raw.starts_with(&[crate::native::ESC, b'S']) {
                if !raw.starts_with(&[crate::native::ESC, b's']) {
                    return None;
                }
                if let [member] = xs {
                    let (mut change, n) =
                        match crate::native::edit_set_member(Some(raw), member, add) {
                            Ok(result) => result,
                            Err(e) => return Some(Err(e)),
                        };
                    if n == 0 {
                        if let Some(access) = row.access {
                            access.observe();
                        }
                        return Some(Ok(0));
                    }
                    if let crate::Change::Put { value, expires_at } = &mut change {
                        *expires_at = deadline;
                        if let Some(append) = commit {
                            let state = if add {
                                MemberState::Permanent
                            } else {
                                MemberState::Absent
                            };
                            let edit = MemberEdit {
                                state,
                                member,
                                before: raw.len(),
                                after: value.len(),
                            };
                            if let Err(e) = append(&[edit]) {
                                return Some(Err(e));
                            }
                        }
                    } else if commit.is_some() {
                        return None;
                    }
                    return self.update_prepared(
                        (h, guard),
                        Some(b),
                        key,
                        |_, _| (change, Some(Ok(n))),
                        Heap::replace_owned,
                        Table::put_owned,
                    );
                }
                let mut members = std::collections::BTreeSet::new();
                crate::native::ordered::visit_indexed_set(raw, |x| {
                    members.insert(x);
                })
                .ok()?;
                let mut n = members.len();
                let mut size = raw.len();
                let mut delta = smallvec::SmallVec::<[MemberEdit; 1]>::new();
                for &member in xs {
                    if if add {
                        members.insert(member)
                    } else {
                        members.remove(member)
                    } {
                        delta.push(next_edit(member, add, &mut n, &mut size));
                    }
                }
                if n == 0 {
                    return None;
                }
                if delta.is_empty() {
                    return Some(Ok(0));
                }
                let mut change = match crate::native::encode_set(&members) {
                    Ok(c) => c,
                    Err(e) => return Some(Err(e)),
                };
                if let Some(save) = commit
                    && let Err(e) = save(&delta)
                {
                    return Some(Err(e));
                }
                return self.update_prepared(
                    (h, guard),
                    Some(b),
                    key,
                    |entry, _| {
                        if let crate::Change::Put { expires_at, .. } = &mut change {
                            *expires_at = entry.and_then(|row| row.expires_at);
                        }
                        (change, Some(Ok(delta.len())))
                    },
                    Heap::replace_owned,
                    Table::put_owned,
                );
            }
        }
        let mut t = guard.track();
        let selected;
        let xs = if let Some((random, out)) = pop {
            let s = t.resident(b)?;
            let mut pos = random(s.count());
            assert!(pos < s.count());
            for leaf in &s.leaves {
                if pos < leaf.len() {
                    out.extend_from_slice(leaf.get(pos));
                    break;
                }
                pos -= leaf.len();
            }
            selected = [out.as_slice()];
            &selected[..]
        } else {
            xs
        };
        let result = match b {
            Bucket::Short(_) => return None,
            Bucket::Heap(i) => {
                let bank = &mut t.heap;
                let body = &mut bank.rows.get_bucket_mut(i)?.body;
                let before = body.footprint();
                let r = body
                    .data
                    .edit(&[], &self.totals, xs, add, &mut retire, (commit, replay));
                bank.allocated = bank.allocated - before + body.footprint();
                r
            }
            Bucket::Long(i) => {
                let bank = &mut t.long;
                let body = &mut bank.rows.get_bucket_mut(i)?.body;
                let before = body.footprint();
                let r = body
                    .bytes
                    .edit(key, &self.totals, xs, add, &mut retire, (commit, replay));
                body.value_len =
                    (body.value_len & PACKED_NO_EVICT) | (body.bytes.len() - key.len());
                bank.allocated = bank.allocated - before + body.footprint();
                r
            }
        }?;
        let changed = match result {
            Ok(changed) => changed,
            Err(error) => return Some(Err(error)),
        };
        t.observe_set(b);
        if changed > 0 {
            t.modified(b);
            t.touch(key);
        }
        Some(Ok(changed))
    }
}

pub(super) fn next_edit<'a>(
    member: &'a [u8],
    add: bool,
    n: &mut usize,
    size: &mut usize,
) -> MemberEdit<'a> {
    let before = *size;
    let body = before - crate::native::ordered::index_size(*n);
    *n = if add { *n + 1 } else { *n - 1 };
    *size = crate::native::ordered::index_size(*n)
        + if add {
            body + 4 + member.len()
        } else {
            body - 4 - member.len()
        };
    MemberEdit {
        state: if add {
            MemberState::Permanent
        } else {
            MemberState::Absent
        },
        member,
        before,
        after: *size,
    }
}
