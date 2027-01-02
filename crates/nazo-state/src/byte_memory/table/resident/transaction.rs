use super::{
    Bucket, ByteStore, Container, DEMOTE, Instant, MemberEdit, MemberState, NativeHash,
    NativeSequence, NativeSet, NativeZSet, Payload, ResidentEdit, ScoreView, SetBackend, SetView,
    StagedMembers, Table, hash, io, next_edit, sequence, zset,
};

mod delta;

// A fixed batch holds its write guards through application. Dynamic scopes
// return deltas to a separate validator and must retain each predecessor.
pub(super) enum DeltaSource {
    Locked,
    Scoped,
}
impl DeltaSource {
    pub(super) fn previous<T>(self, values: impl Iterator<Item = T>) -> Vec<T> {
        match self {
            Self::Locked => Vec::new(),
            Self::Scoped => values.collect(),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Effect {
    pub(super) member: Vec<u8>,
    pub(super) prior: MemberState,
    pub(super) state: MemberState,
    #[cfg(feature = "persistence")]
    pub(super) before: usize,
    #[cfg(feature = "persistence")]
    pub(super) after: usize,
}
#[derive(Debug)]
pub struct ContainerDelta {
    pub(crate) effects: Effects,
    pub(super) previous: Option<Instant>,
    pub(crate) deadline: Option<Instant>,
    pub(crate) protected: bool,
    pub(crate) timed: bool,
    pub(crate) len: usize,
    pub(super) count: usize,
    pub(super) terms: usize,
    pub(super) access: Option<u32>,
}
#[derive(Debug)]
pub(crate) enum Effects {
    Sequence(Box<crate::native::sequence::Patch>),
    Scores {
        ops: crate::native::ScoreEdits,
        after: usize,
        previous: Vec<Option<f64>>,
    },
    Members(Vec<Effect>),
    Fields {
        ops: crate::native::FieldEdits,
        after: usize,
        previous: Vec<Option<(Vec<u8>, u64)>>,
        projected: bool,
    },
    #[cfg(feature = "vector")]
    Vector {
        reset: bool,
        ops: Vec<crate::native::vector::diskann_store::VectorTxOp>,
        dim: usize,
        input_dim: usize,
        m: usize,
        ef: usize,
        enc: u8,
        start_vec: Vec<f32>,
    },
}

#[cfg(feature = "persistence")]
impl Effect {
    pub(crate) fn borrowed(&self) -> MemberEdit<'_> {
        MemberEdit {
            member: &self.member,
            state: self.state,
            before: self.before,
            after: self.after,
        }
    }
}

/// A byte value or a borrowed native predecessor. Access observations stay
/// local to this scope until publication.
pub enum ScopeEntry<'a> {
    Bytes(Option<crate::EntryRef<'a, [u8]>>),
    Sequences {
        base: &'a NativeSequence,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Scores {
        base: &'a NativeZSet,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Hash {
        base: &'a NativeHash,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    Set {
        base: &'a NativeSet,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
    #[cfg(feature = "vector")]
    Vector {
        base: Option<&'a super::ResidentVector>,
        expires_at: Option<Instant>,
        no_evict: bool,
        access: Option<crate::AccessState>,
    },
}
impl ScopeEntry<'_> {
    pub fn can_stage(&self, bound: usize, allow_deadlines: bool, may_purge: bool) -> bool {
        if !allow_deadlines && self.deadline().is_some() {
            return false;
        }
        match self {
            Self::Bytes(_) => false,
            #[cfg(feature = "vector")]
            Self::Vector { .. } => true,
            Self::Sequences { base, .. } => base.pages.can_stage(bound),
            Self::Scores { base, .. } => {
                base.count() > bound && super::count_fits(base.count(), bound)
            }
            Self::Hash { base, .. } => base.can_stage(bound, may_purge),
            Self::Set {
                base,
                expires_at,
                no_evict,
                ..
            } => {
                super::count_fits(base.count(), bound)
                    && (base.count() > bound || (!no_evict && expires_at.is_none()))
            }
        }
    }
    pub(in crate::byte_memory) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Bytes(r) => r.and_then(|e| e.expires_at),
            Self::Sequences { expires_at, .. }
            | Self::Scores { expires_at, .. }
            | Self::Set { expires_at, .. }
            | Self::Hash { expires_at, .. } => *expires_at,
            #[cfg(feature = "vector")]
            Self::Vector { expires_at, .. } => *expires_at,
        }
    }
}
impl Table {
    pub(in crate::byte_memory) fn scope_set<'a>(
        &'a self,
        b: Bucket,
        store: &ByteStore,
        compact: Option<&'a Container>,
    ) -> Option<ScopeEntry<'a>> {
        let container = compact.or_else(|| self.container(b))?;
        let expires_at = self.bucket_deadline(b);
        let no_evict = self.bucket_protected(b);
        let access = store.local_access(self.access_word(b));
        Some(match container {
            Container::Sequence(base) => ScopeEntry::Sequences {
                base,
                expires_at,
                no_evict,
                access,
            },
            Container::ZSet(base) => ScopeEntry::Scores {
                base,
                expires_at,
                no_evict,
                access,
            },
            Container::Hash(base) => ScopeEntry::Hash {
                base,
                expires_at,
                no_evict,
                access,
            },
            Container::Set(base) => ScopeEntry::Set {
                base,
                expires_at,
                no_evict,
                access,
            },
            #[cfg(feature = "vector")]
            Container::Vector(base) => ScopeEntry::Vector {
                base: Some(base),
                expires_at,
                no_evict,
                access,
            },
        })
    }
    fn apply_members(
        &mut self,
        b: Bucket,
        ops: &[Effect],
    ) -> Option<crate::byte_memory::table::RetiredPayload> {
        self.edit_resident(b, |container| {
            let Container::Set(s) = container else {
                unreachable!()
            };
            for op in ops {
                s.apply_state(&op.member, op.state);
            }
            s.finish_members()
        })
    }
}
impl NativeSet {
    fn finish_members(&mut self) -> ResidentEdit {
        if self.count() < DEMOTE {
            // encode includes the suffix for long keys, empty for heap rows.
            ResidentEdit::Demote(self.encode())
        } else {
            ResidentEdit::Keep(self.invalidate())
        }
    }
}
struct Overlay<'a> {
    row: usize,
    now: u64,
    notify: fn(&[u8]),
    access: Option<crate::AccessState>,
    previous: Option<Instant>,
    deadline: std::cell::Cell<Option<Instant>>,
    key: &'a [u8],
    base: &'a NativeSet,
    // Deleting a key cuts off every predecessor, including its member
    // deadlines. Subsequent operations see the same empty base as creation.
    reset: std::cell::OnceCell<Box<NativeSet>>,
    replaced: std::cell::Cell<bool>,
    protected: bool,
    edits: std::cell::RefCell<std::collections::BTreeMap<Vec<u8>, MemberState>>,
    count: std::cell::Cell<usize>,
    changed: std::cell::Cell<bool>,
}
impl Overlay<'_> {
    fn current(&self) -> &NativeSet {
        self.reset.get().map_or(self.base, Box::as_ref)
    }
    fn observe(&self) {
        if self.count.get() != 0
            && let Some(access) = &self.access
        {
            access.reference().observe();
        }
    }
}
impl StagedMembers for Overlay<'_> {
    fn purge(&self, now: u64) -> Option<u64> {
        let terms = self.current().terms.as_ref()?;
        let mut changed = false;
        let next = terms.visit_due(0, now, &mut |member| {
            // An earlier command may have recreated or renewed this member.
            if self.state(member).expired(now) {
                changed |= self.assign(member, MemberState::Absent);
            }
        });
        if changed {
            self.finish();
        }
        next
    }
    fn replace_with_bytes(&self) -> (Option<u32>, bool) {
        self.replaced.set(true);
        if self.count.get() == 0 {
            return (None, false);
        }
        let word = self.access.as_ref().map(|state| {
            let access = state.reference();
            access.modified();
            access.word()
        });
        (word, self.protected && self.reset.get().is_none())
    }
    fn remove_key(&self) -> bool {
        if self.count.replace(0) == 0 {
            return false;
        }
        self.finish();
        true
    }
    fn finish(&self) {
        self.changed.set(true);
        if self.count.get() == 0 {
            self.deadline.set(None);
            self.edits.borrow_mut().clear();
            if self.base.count() != 0 {
                self.reset
                    .get_or_init(|| NativeSet::empty(&[], &self.base.totals));
            }
        }
        if let Some(a) = &self.access {
            if self.count.get() == 0 {
                a.reset();
            } else {
                a.reference().modified();
            }
        }
        (self.notify)(self.key);
    }
    fn state(&self, member: &[u8]) -> MemberState {
        self.edits
            .borrow()
            .get(member)
            .copied()
            .unwrap_or_else(|| self.current().state(member))
    }
    fn assign(&self, member: &[u8], state: MemberState) -> bool {
        let initial = self.current().state(member);
        let mut edits = self.edits.borrow_mut();
        let old = edits.get(member).copied().unwrap_or(initial);
        if old == state {
            return false;
        }
        if initial == state {
            edits.remove(member);
        } else {
            edits.insert(member.to_vec(), state);
        }
        self.count
            .set(self.count.get() - usize::from(old.live()) + usize::from(state.live()));
        true
    }
}
fn member_effects<'a>(
    base: &NativeSet,
    edits: &'a std::collections::BTreeMap<Vec<u8>, MemberState>,
) -> (Vec<MemberEdit<'a>>, bool) {
    let (mut n, mut size) = (base.count(), base.canonical_len());
    let timed = base.terms.as_ref();
    let mut left = timed.map_or(0, |t| t.items.len());
    let mut raw_size = size - if timed.is_some() { 12 * n } else { 0 };
    let ops = edits
        .iter()
        .filter(|(_, a)| a.live())
        .chain(edits.iter().filter(|(_, a)| !a.live()))
        .map(|(m, &state)| {
            let before = size;
            let prior = base.state(m);
            left -= usize::from(matches!(prior, MemberState::Until(_)));
            left += usize::from(matches!(state, MemberState::Until(_)));
            if prior.live() != state.live() {
                next_edit(m, state.live(), &mut n, &mut raw_size);
            }
            size = raw_size + if left != 0 { 12 * n } else { 0 };
            MemberEdit {
                member: m,
                state,
                before,
                after: size,
            }
        })
        .collect::<Vec<_>>();

    (ops, timed.is_some() || left != 0)
}

/// Dynamic scopes borrow the same overlay as a fixed-key batch. No shard
/// may be re-entered while the command scope owns its snapshot.
pub struct ScopedSets<'a> {
    batch: Batch<'a>,
}
impl<'a> ScopedSets<'a> {
    pub fn new(changed: fn(&[u8])) -> Self {
        Self {
            batch: Batch::new(changed, 0),
        }
    }
    pub fn bind(&mut self, key: &'a [u8], entry: ScopeEntry<'a>, now: u64, bound: usize) -> bool {
        if !entry.can_stage(bound, true, false) {
            return false;
        }
        let row = self.batch.len();
        if !self.batch.bind(row, key, entry, now) {
            return false;
        }
        self.batch.select_all();
        true
    }
    #[cfg(feature = "search")]
    pub fn bind_document(
        &mut self,
        key: &'a [u8],
        entry: ScopeEntry<'a>,
        now: u64,
        bound: usize,
        cache: &crate::native::search::order::Cache,
    ) -> bool {
        let ScopeEntry::Hash { base, .. } = &entry else {
            return false;
        };
        // The document projection is evaluated at the fixed transaction
        // time. A future deadline is not a deletion. Only inspect the
        // expired heap prefix if permanent fields alone are insufficient.
        if !base.can_stage(bound, true) {
            let mut expired = 0;
            if let Some(terms) = &base.terms {
                terms.visit_due(0, now, &mut |_| expired += 1);
            }
            if base.count.saturating_sub(expired) <= bound {
                return false;
            }
        }
        let Some(plan) = cache.plan(key) else {
            return false;
        };
        if !self.bind(key, entry, now, bound) {
            return false;
        }
        self.batch.hashes.last_mut().unwrap().projection = Some(Box::new(hash::Projection {
            plan,
            now,
            fields: Default::default(),
        }));
        true
    }
    /// Update document IDs in child execution order, before another child
    /// can observe the staged buckets. The primary remains a field delta.
    #[cfg(feature = "search")]
    pub fn project_documents(&self, staging: &impl crate::native::NativeBackend) -> io::Result<()> {
        for hash in &self.batch.hashes {
            if let Some(p) = &hash.projection
                && !p.fields.borrow().is_empty()
            {
                let mut fields = p.fields.borrow_mut();
                hash.with(|v| p.plan.stage_fields(staging, p.now, v, &fields))?;
                fields.clear();
            }
        }
        Ok(())
    }
    pub fn backend(&self) -> Option<&dyn SetBackend> {
        (self.batch.len() != 0).then_some(&self.batch)
    }
    pub fn finish(&self, mut put: impl FnMut(usize, crate::TransactionEdit)) -> io::Result<()> {
        #[cfg(feature = "vector")]
        for v in &self.batch.vectors {
            if let Some(edit) = v.effect()? {
                put(v.row.index, edit);
            }
        }
        for v in &self.batch.sequences {
            if let Some(edit) = v.effect()? {
                put(v.row.index, edit)
            }
        }
        for v in &self.batch.scores {
            if let Some(edit) = v.effect(DeltaSource::Scoped)? {
                put(v.row.index, edit)
            }
        }
        for view in &self.batch.hashes {
            if let Some(edit) = view.effect(DeltaSource::Scoped)? {
                put(view.row.index, edit)
            }
        }
        for view in &self.batch.views {
            if let Some(edit) = view.effect()? {
                put(view.row, edit);
            }
        }
        Ok(())
    }
}
pub(super) struct PendingRow<'a> {
    pub(super) index: usize,
    pub(super) key: &'a [u8],
    pub(super) deadline: Option<Instant>,
    pub(super) protected: bool,
    pub(super) access: Option<crate::AccessState>,
    pub(super) notify: fn(&[u8]),
}
impl PendingRow<'_> {
    pub(super) fn observe(&self) {
        if let Some(access) = &self.access {
            access.reference().observe();
        }
    }
    pub(super) fn metadata(&self, count: usize) -> (usize, Option<Instant>) {
        self.observe();
        (count, self.deadline)
    }

    pub(super) fn modified(&self) {
        if let Some(access) = &self.access {
            access.reference().modified();
        }
        (self.notify)(self.key);
    }

    pub(super) fn member_effect(
        &self,
        changed: bool,
        remaining: usize,
        build: impl FnOnce(Option<u32>) -> io::Result<ContainerDelta>,
    ) -> io::Result<Option<crate::TransactionEdit>> {
        if !changed {
            return Ok(if remaining == 0 {
                None
            } else {
                self.access
                    .as_ref()
                    .and_then(crate::AccessState::changed_word)
                    .map(crate::TransactionEdit::Access)
            });
        }
        if remaining == 0 {
            return Ok(Some(crate::Change::Delete.into()));
        }
        let access = self.access.as_ref().map(|a| a.word());
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            build(access)?,
        ))))
    }
}

struct Batch<'a> {
    selected: std::cell::Cell<(usize, usize)>,
    views: Vec<Overlay<'a>>,
    sequences: Vec<sequence::Pending<'a>>,
    scores: Vec<zset::Pending<'a>>,
    sequence_range: std::cell::Cell<(usize, usize)>,
    score_range: std::cell::Cell<(usize, usize)>,
    hashes: Vec<hash::Pending<'a>>,
    hash_range: std::cell::Cell<(usize, usize)>,
    #[cfg(feature = "vector")]
    vectors: Vec<super::vector_tx::RowPending<'a>>,
    #[cfg(feature = "vector")]
    vector_range: std::cell::Cell<(usize, usize)>,
    changed: fn(&[u8]),
}
impl<'a> Batch<'a> {
    fn new(changed: fn(&[u8]), capacity: usize) -> Self {
        Batch {
            selected: Default::default(),
            views: Vec::with_capacity(capacity),
            sequences: Vec::new(),
            scores: Vec::new(),
            sequence_range: Default::default(),
            score_range: Default::default(),
            hashes: Vec::new(),
            hash_range: Default::default(),
            #[cfg(feature = "vector")]
            vectors: Vec::new(),
            #[cfg(feature = "vector")]
            vector_range: Default::default(),
            changed,
        }
    }

    fn len(&self) -> usize {
        let len = self.views.len() + self.hashes.len() + self.scores.len() + self.sequences.len();
        #[cfg(feature = "vector")]
        let len = len + self.vectors.len();
        len
    }

    fn select_all(&self) {
        self.selected.set((0, self.views.len()));
        self.sequence_range.set((0, self.sequences.len()));
        self.score_range.set((0, self.scores.len()));
        self.hash_range.set((0, self.hashes.len()));
        #[cfg(feature = "vector")]
        self.vector_range.set((0, self.vectors.len()));
    }

    fn merge_effects(&self, bytes: &mut [crate::TransactionEdit]) -> io::Result<()> {
        fn merge(
            target: &mut crate::TransactionEdit,
            conflict: &'static str,
            effect: impl FnOnce() -> io::Result<Option<crate::TransactionEdit>>,
        ) -> io::Result<()> {
            if !matches!(target, crate::TransactionEdit::Value(crate::Change::Keep)) {
                return Err(io::Error::other(conflict));
            }
            if let Some(edit) = effect()? {
                *target = edit;
            }
            Ok(())
        }

        for view in &self.hashes {
            merge(&mut bytes[view.row.index], "conflicting hash edits", || {
                view.effect(DeltaSource::Locked)
            })?;
        }
        for view in &self.sequences {
            merge(
                &mut bytes[view.row.index],
                "conflicting sequence edits",
                || view.effect(),
            )?;
        }
        for view in &self.scores {
            merge(
                &mut bytes[view.row.index],
                "conflicting score edits",
                || view.effect(DeltaSource::Locked),
            )?;
        }
        #[cfg(feature = "vector")]
        for view in &self.vectors {
            merge(
                &mut bytes[view.row.index],
                "conflicting vector edits",
                || view.effect(),
            )?;
        }
        Ok(())
    }

    fn bind(&mut self, row: usize, key: &'a [u8], entry: ScopeEntry<'a>, now: u64) -> bool {
        let pending = |deadline, protected, access| PendingRow {
            index: row,
            key,
            deadline,
            protected,
            access,
            notify: self.changed,
        };
        #[cfg(feature = "vector")]
        if let ScopeEntry::Vector {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.vectors.push(super::vector_tx::RowPending::new(
                pending(expires_at, no_evict, access),
                base.map(|v| &v.inner),
            ));
            return true;
        }
        if let ScopeEntry::Sequences {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.sequences.push(sequence::Pending::new(
                pending(expires_at, no_evict, access),
                base,
            ));
            return true;
        }
        if let ScopeEntry::Scores {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.scores.push(zset::Pending::new(
                pending(expires_at, no_evict, access),
                base,
            ));
            return true;
        }
        if let ScopeEntry::Hash {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        {
            self.hashes.push(hash::Pending::new(
                pending(expires_at, no_evict, access),
                base,
            ));
            return true;
        }
        let ScopeEntry::Set {
            base,
            expires_at,
            no_evict,
            access,
        } = entry
        else {
            return false;
        };

        self.views.push(Overlay {
            row,
            now,
            notify: self.changed,
            access,
            previous: expires_at,
            deadline: expires_at.into(),
            base,
            reset: Default::default(),
            replaced: Default::default(),
            protected: no_evict,
            key,
            edits: Default::default(),
            count: base.count().into(),
            changed: false.into(),
        });
        true
    }

    #[cfg(feature = "vector")]
    fn vector_row(&self, key: &[u8]) -> Option<&super::vector_tx::RowPending<'a>> {
        let (start, end) = self.vector_range.get();
        self.vectors[start..end].iter().find(|v| v.row.key == key)
    }
    fn find<'r, T>(
        rows: &'r [T],
        (start, end): (usize, usize),
        key: &[u8],
        name: impl Fn(&T) -> &[u8],
    ) -> Option<&'r T> {
        let rows = &rows[start..end];
        let i = rows.binary_search_by(|v| name(v).cmp(key)).ok()?;
        Some(&rows[i])
    }
    fn sequence_row(&self, key: &[u8]) -> Option<&sequence::Pending<'a>> {
        Self::find(&self.sequences, self.sequence_range.get(), key, |v| {
            v.row.key
        })
    }
    fn score_row(&self, key: &[u8]) -> Option<&zset::Pending<'a>> {
        Self::find(&self.scores, self.score_range.get(), key, |v| v.row.key)
    }
    fn hash_row(&self, key: &[u8]) -> Option<&hash::Pending<'a>> {
        Self::find(&self.hashes, self.hash_range.get(), key, |v| v.row.key)
    }
    fn active(&self, key: &[u8]) -> Option<&Overlay<'a>> {
        let view = Self::find(&self.views, self.selected.get(), key, |v| v.key)?;
        (!view.replaced.get()).then_some(view)
    }
}
#[cfg(feature = "vector")]
impl crate::native::vector::DiskAnnBackend for Batch<'_> {
    fn vec_vadd(
        &self,
        key: &[u8],
        member: &[u8],
        vector: &[f32],
        opt: crate::native::VectorAdd<'_>,
    ) -> io::Result<Option<bool>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        let added = row.state.borrow_mut().vadd(member, vector, opt)?;
        row.notify_changed();
        Ok(Some(added))
    }
    fn vec_vrem(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        let removed = row.state.borrow_mut().vrem(member)?;
        if removed {
            row.notify_changed();
        }
        Ok(Some(removed))
    }
    fn vec_vsetattr(&self, key: &[u8], member: &[u8], attr: &[u8]) -> io::Result<Option<bool>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        let ok = row.state.borrow_mut().vsetattr(member, attr)?;
        if ok {
            row.notify_changed();
        }
        Ok(Some(ok))
    }
    fn vec_vgetattr(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<u8>>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vgetattr(member)))
    }
    fn vec_vemb(&self, key: &[u8], member: &[u8]) -> io::Result<Option<Option<Vec<f32>>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vemb(member)?))
    }
    fn vec_vemb_raw(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorRaw>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vemb_raw(member)?))
    }
    fn vec_vlinks(
        &self,
        key: &[u8],
        member: &[u8],
    ) -> io::Result<Option<Option<crate::native::VectorNeighbors>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vlinks(member)?))
    }
    fn vec_vrange(
        &self,
        key: &[u8],
        start: &[u8],
        end: &[u8],
        count: i64,
    ) -> io::Result<Option<Vec<Vec<u8>>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vrange(start, end, count)?))
    }
    fn vec_vrandmember(&self, key: &[u8], count: i64) -> io::Result<Option<Vec<Vec<u8>>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vrandmember(count)?))
    }
    fn vec_vismember(&self, key: &[u8], member: &[u8]) -> io::Result<Option<bool>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vismember(member)))
    }
    fn vec_vinfo(&self, key: &[u8]) -> io::Result<Option<crate::native::VectorInfo>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(row.read().vinfo())
    }
    fn vec_vcard(&self, key: &[u8]) -> io::Result<Option<usize>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vcard()))
    }
    fn vec_vdim(&self, key: &[u8]) -> io::Result<Option<usize>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vdim()))
    }
    fn vec_vsearch(
        &self,
        key: &[u8],
        query: crate::native::VectorQuery<'_>,
        opt: &crate::native::VectorSearch<'_>,
    ) -> io::Result<Option<Option<Vec<crate::native::VectorHit>>>> {
        let Some(row) = self.vector_row(key) else {
            return Ok(None);
        };
        Ok(Some(row.read().vsearch(query, opt)?))
    }
}

impl SetBackend for Batch<'_> {
    #[cfg(feature = "vector")]
    fn vector_backend(&self) -> Option<&dyn crate::native::vector::DiskAnnBackend> {
        (!self.vectors.is_empty()).then_some(self)
    }
    fn edit_sequence(
        &self,
        key: &[u8],
        edit: crate::native::SequenceEdit<'_, '_>,
    ) -> Option<io::Result<()>> {
        Some(self.sequence_row(key)?.edit(edit))
    }
    fn edit_scores(
        &self,
        key: &[u8],
        edit: &mut crate::native::ScoreEdit<'_>,
    ) -> Option<io::Result<()>> {
        Some(self.score_row(key)?.edit(edit))
    }
    fn read_hash(
        &self,
        k: &[u8],
        read: &mut dyn FnMut(crate::native::HashSource<'_>),
    ) -> Option<io::Result<()>> {
        let h = self.hash_row(k)?;
        h.read(&mut |v| read(crate::native::HashSource::Resident(v)));
        Some(Ok(()))
    }
    fn edit_hash(
        &self,
        k: &[u8],
        edit: &mut crate::native::HashEdit<'_>,
    ) -> Option<io::Result<()>> {
        Some(self.hash_row(k)?.edit(edit))
    }
    fn clear_replacement(&self, row: usize) -> bool {
        let Ok(i) = self.views.binary_search_by_key(&row, |v| v.row) else {
            return false;
        };
        let v = &self.views[i];
        if !v.replaced.replace(false) {
            return false;
        }
        v.count.set(0);
        v.finish();
        true
    }
    fn select_rows(&self, range: std::ops::Range<usize>) {
        fn bounds<T>(
            rows: &[T],
            range: &std::ops::Range<usize>,
            row: impl Fn(&T) -> usize,
        ) -> (usize, usize) {
            (
                rows.partition_point(|v| row(v) < range.start),
                rows.partition_point(|v| row(v) < range.end),
            )
        }
        self.sequence_range
            .set(bounds(&self.sequences, &range, |v| v.row.index));
        self.score_range
            .set(bounds(&self.scores, &range, |v| v.row.index));
        self.hash_range
            .set(bounds(&self.hashes, &range, |v| v.row.index));
        #[cfg(feature = "vector")]
        self.vector_range
            .set(bounds(&self.vectors, &range, |v| v.row.index));
        self.selected.set(bounds(&self.views, &range, |v| v.row));
    }
    fn staged_members(&self, key: &[u8]) -> Option<&dyn StagedMembers> {
        let view = self.active(key)?;
        view.observe();
        Some(view)
    }
    fn remove_staged(&self, key: &[u8]) -> Option<bool> {
        #[cfg(feature = "vector")]
        if let Some(row) = self.vector_row(key) {
            let removed = row.state.borrow_mut().remove_key();
            if removed {
                row.notify_changed();
            }
            return Some(removed);
        }
        Some(self.staged_members(key)?.remove_key())
    }
    fn change_staged_deadline(
        &self,
        k: &[u8],
        at: Option<Instant>,
        accept: &mut dyn FnMut(Option<Instant>) -> bool,
    ) -> Option<bool> {
        #[cfg(feature = "vector")]
        if let Some(row) = self.vector_row(k) {
            let mut st = row.state.borrow_mut();
            if st.count == 0 || !accept(st.deadline) {
                return Some(false);
            }
            st.deadline = at;
            drop(st);
            row.notify_changed();
            return Some(true);
        }
        let v = self.active(k)?;
        v.observe();
        if v.count.get() == 0 || !accept(v.deadline.get()) {
            return Some(false);
        }
        v.deadline.set(at);
        v.changed.set(true);
        if let Some(access) = &v.access {
            access.reference().modified();
        }
        (self.changed)(k);
        Some(true)
    }
    fn staged_set(&self, k: &[u8]) -> Option<(usize, Option<Instant>)> {
        #[cfg(feature = "vector")]
        if let Some(row) = self.vector_row(k) {
            return Some(row.metadata());
        }
        if let Some(v) = self.active(k) {
            v.observe();
            Some((v.count.get(), v.deadline.get()))
        } else {
            self.hash_row(k)
                .map(hash::Pending::metadata)
                .or_else(|| self.sequence_row(k).map(sequence::Pending::metadata))
                .or_else(|| self.score_row(k).map(zset::Pending::metadata))
        }
    }
    fn visit_resident(&self, k: &[u8], f: &mut dyn FnMut(SetView)) -> io::Result<()> {
        #[cfg(feature = "vector")]
        if let Some(row) = self.vector_row(k) {
            f(if row.metadata().0 == 0 {
                SetView::Bytes(None)
            } else {
                SetView::Vector(None)
            });
            return Ok(());
        }
        if let Some(z) = self.sequence_row(k) {
            z.metadata();
            z.with(f);
            return Ok(());
        }
        if let Some(z) = self.score_row(k) {
            z.metadata();
            z.with(|v| f(SetView::Scores(v)));
            return Ok(());
        }
        if let Some(h) = self.hash_row(k) {
            h.read(&mut |v| f(SetView::Hash(v)));
            return Ok(());
        }
        let Some(view) = self.active(k) else {
            return Ok(());
        };
        view.observe();
        f(SetView::Overlay(
            view.current(),
            &view.edits.borrow(),
            view.count.get(),
        ));
        Ok(())
    }
    fn change_set_index(&self, k: &[u8], xs: &[&[u8]], add: bool) -> Option<io::Result<usize>> {
        let view = self.active(k)?;
        view.observe();
        if add && view.now != 0 {
            view.purge(view.now);
        }
        let mut n = 0;
        for &x in xs {
            if view.state(x).live() != add {
                view.assign(
                    x,
                    if add {
                        MemberState::Permanent
                    } else {
                        MemberState::Absent
                    },
                );
                n += 1;
            }
        }
        if n != 0 {
            view.finish();
        }
        Some(Ok(n))
    }
    fn pop_resident(
        &self,
        k: &[u8],
        random: &mut dyn FnMut(usize) -> usize,
        out: &mut Vec<u8>,
    ) -> Option<io::Result<usize>> {
        let view = self.active(k)?;
        view.purge(view.now);
        let count = view.count.get();
        if count == 0 {
            return Some(Ok(0));
        }
        // Sample the disjoint union of untouched and newly visible members.
        // Persist the selected member, never the random draw.
        let rank = random(count);
        {
            let edits = view.edits.borrow();
            // Unmodified leaves can be skipped using their counts. Only
            // leaves intersected by the transaction need a member walk.
            let mut pos = rank;
            let mut changed = edits.keys().peekable();
            let selected = view.current().leaves.iter().find_map(|leaf| {
                if changed
                    .peek()
                    .is_none_or(|m| m.as_slice() > leaf.get(leaf.len() - 1))
                {
                    if pos < leaf.len() {
                        return Some(leaf.get(pos));
                    }
                    pos -= leaf.len();
                    return None;
                }
                for i in 0..leaf.len() {
                    let x = leaf.get(i);
                    while changed.next_if(|m| m.as_slice() < x).is_some() {}
                    if changed.next_if(|m| m.as_slice() == x).is_some() {
                        continue;
                    }
                    if pos == 0 {
                        return Some(x);
                    }
                    pos -= 1;
                }
                None
            });
            let mut added = edits
                .iter()
                .filter_map(|(m, live)| live.live().then_some(m.as_slice()));
            out.extend_from_slice(selected.or_else(|| added.nth(pos)).expect("visible member"));
        }
        self.change_set_index(k, &[out.as_slice()], false)
    }
    fn pop_staged(
        &self,
        k: &[u8],
        count: usize,
        random: &mut dyn FnMut(usize) -> usize,
    ) -> Option<io::Result<Vec<Vec<u8>>>> {
        let view = self.active(k)?;
        if count != 0 {
            view.purge(view.now);
        }
        let len = view.count.get();
        let take = count.min(len);
        if take == 0 {
            view.observe();
            return Some(Ok(Vec::new()));
        }
        // A sparse partial shuffle needs O(returned members) ranks. Resolve
        // their bytes once, in order, without cloning the predecessor.
        let mut swaps = std::collections::BTreeMap::new();
        let mut positions = std::collections::BTreeMap::new();
        for i in 0..take {
            let j = i + random(len - i);
            let at = swaps.remove(&i).unwrap_or(i);
            let selected = if i == j {
                at
            } else {
                swaps.insert(j, at).unwrap_or(j)
            };
            positions.insert(selected, i);
        }
        let mut values = vec![Vec::new(); take];
        let mut rank = 0;
        let mut which = positions.into_iter().peekable();
        if let Err(e) = view.current().visit_overlay(&view.edits.borrow(), |m| {
            if let Some((_, slot)) = which.next_if(|&(n, _)| n == rank) {
                values[slot] = m.to_vec();
            }
            rank += 1;
            Ok(())
        }) {
            return Some(Err(e));
        }
        assert_eq!(rank, len);
        let refs: Vec<_> = values.iter().map(Vec::as_slice).collect();
        Some(self.change_set_index(k, &refs, false)?.map(|_| values))
    }
    fn intersection(
        &self,
        keys: &[&[u8]],
        limit: usize,
        mut visit: Option<crate::native::SetMemberVisit<'_>>,
    ) -> io::Result<Option<usize>> {
        if keys.iter().all(|key| self.active(key).is_none()) {
            return Ok(None);
        }
        let mut inputs = keys
            .iter()
            .map(|k| self.active(k).ok_or_else(crate::native::wrong_type))
            .collect::<io::Result<Vec<_>>>()?;
        for v in &inputs {
            v.observe();
        }
        inputs.sort_unstable_by_key(|v| v.count.get());
        let Some(&source) = inputs.first() else {
            return Ok(None);
        };
        if source.count.get() == 0 {
            return Ok(Some(0));
        }
        let mut n = 0;
        let stop = source.current().visit_overlay(&source.edits.borrow(), |m| {
            if limit != 0 && n == limit {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            if inputs.iter().all(|&v| {
                if v.now != 0 {
                    let state = v.state(m);
                    state.live() && !state.expired(v.now)
                } else {
                    std::ptr::eq(v, source) || v.state(m).live()
                }
            }) {
                if let Some(emit) = visit.as_deref_mut() {
                    emit(m)?;
                }
                n += 1;
            }
            Ok(())
        });
        match stop {
            Ok(()) => Ok(Some(n)),
            Err(e) if limit != 0 && n == limit && e.kind() == io::ErrorKind::Interrupted => {
                Ok(Some(n))
            }
            Err(e) => Err(e),
        }
    }
}
impl crate::native::SetPlan<'_> {
    fn has_unique_positions(&self) -> bool {
        let Self {
            physical,
            logical,
            member_keys,
            ..
        } = self;
        if logical.is_empty()
            || logical.len() > physical.len()
            || member_keys.len() != logical.len()
            || physical.iter().any(|k| ByteStore::search_metadata_key(k))
        {
            return false;
        }
        // Reject duplicate transaction positions before acquiring any locks.
        // The logical order is sorted by the queue. Physical database prefixes
        // can change that order, so test uniqueness separately.
        let names = &physical[..logical.len()];
        names.windows(2).all(|w| w[0] < w[1])
            || names
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
                .len()
                == names.len()
    }
}

impl ByteStore {
    #[cfg(feature = "vector")]
    pub(in crate::byte_memory) fn vacant_vector(&self) -> ScopeEntry<'static> {
        ScopeEntry::Vector {
            base: None,
            expires_at: None,
            no_evict: false,
            access: self.local_access(0),
        }
    }

    // Recovery owns the unopened table. Replay must not use live time to
    // expire a row that was live at the fixed recovery instant.
    #[cfg(feature = "persistence")]
    pub(crate) fn restore_set_delta(
        &mut self,
        key: &[u8],
        prior: usize,
        deadline: Option<Instant>,
        edits: &[(&[u8], Option<u64>)],
        len: usize,
        no_evict: bool,
    ) -> io::Result<bool> {
        // The private recovery table is discarded on any validation error.
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid set effect");
        let b = t
            .delta_predecessor(hash, key, deadline)
            .ok_or_else(invalid)?;
        if t.resident(b).is_none() && t.promote_set(b, key, &self.totals).is_none() {
            return Ok(false);
        }
        let apply = |s: &mut NativeSet| -> io::Result<()> {
            if s.canonical_len() != prior {
                return Err(invalid());
            }
            for &(x, stamp) in edits {
                if s.count == 0 || x.len() > u32::MAX as usize {
                    return Err(invalid());
                }
                let state = stamp.map_or(MemberState::Absent, MemberState::present);
                if state == s.state(x) {
                    return Err(invalid());
                }
                s.apply_state(x, state);
            }
            if s.count == 0 || s.count > u32::MAX as usize || s.canonical_len() != len {
                return Err(invalid());
            }
            Ok(())
        };
        let mut result = Ok(());
        t.edit_resident(b, |container| {
            let Container::Set(s) = container else {
                unreachable!()
            };
            result = apply(s);
            if result.is_ok() {
                s.finish_members()
            } else {
                ResidentEdit::Keep(None)
            }
        });
        result?;
        t.set_no_evict(b, no_evict);
        Ok(true)
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn with_set_predecessor<R>(
        &mut self,
        key: &[u8],
        prior: Option<usize>,
        deadline: Option<Instant>,
        f: impl FnOnce(Option<&[u8]>) -> io::Result<R>,
    ) -> io::Result<R> {
        let Some(size) = prior else {
            return f(None);
        };
        let (h, id) = self.write_route(key);
        let t = self.shards[id].table.get_mut();
        let row = t.find(h, key).map(|b| t.physical_entry(b)).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "missing set delta predecessor")
        })?;
        if row.value.len() != size || row.expires_at != deadline {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "set delta predecessor mismatch",
            ));
        }
        f(Some(row.value))
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn suspend_set_deadline(&mut self, key: &[u8], at: Instant) -> io::Result<()> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let b = t
            .find(hash, key)
            .filter(|&b| t.bucket_deadline(b) == Some(at))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "set deadline mismatch"))?;
        t.set_deadline(b, None);
        Ok(())
    }
    #[cfg(feature = "persistence")]
    pub(crate) fn resume_set_deadline(&mut self, key: &[u8], at: Instant) -> io::Result<()> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let b = t
            .find(hash, key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing set after redo"))?;
        t.set_deadline(b, Some(at));
        drop(t);
        self.note(&self.shards[id], key, Some(at));
        Ok(())
    }
    pub(crate) fn stage_members(
        &self,
        plan: crate::native::SetPlan<'_>,
        allow_deadlines: bool,
        on_apply_error: impl FnOnce(),
        run: &mut crate::native::SetRun<'_>,
        commit: impl FnOnce(
            &[Option<crate::EntryRef<'_, [u8]>>],
            &[crate::TransactionEdit],
        ) -> io::Result<()>,
    ) -> Option<io::Result<()>> {
        if !plan.has_unique_positions() {
            return None;
        }
        let crate::native::SetPlan {
            physical,
            member_keys,
            logical,
            bound,
            changed,
            published,
            millis,
            resident_only,
        } = plan;
        let routes: Vec<_> = physical.iter().map(|k| self.write_route(k)).collect();
        let mut ids: Vec<_> = routes.iter().map(|r| r.1).collect();
        ids.sort_unstable();
        ids.dedup();

        let mut scratch = Vec::with_capacity(logical.len());
        let mut old_rows = Vec::with_capacity(logical.len());
        let mut guards: Vec<_> = ids.iter().map(|&i| self.shards[i].table.write()).collect();
        if physical.iter().any(|key| self.set_needs_index(key)) {
            return None;
        }
        let mut batch = Batch::new(changed, logical.len());
        let mut locations = Vec::with_capacity(logical.len());
        let mut original = vec![None; physical.len()];
        let at = Instant::now();
        use crate::native::RowUse;
        for (i, &intent) in member_keys.iter().enumerate() {
            let k = physical[i];
            let (hash, id) = routes[i];
            let pos = ids.binary_search(&id).ok()?;
            let t = &guards[pos];
            let slot = t.find(hash, k);
            // Byte fallbacks may retain a live deadline even when the backend
            // cannot stage container deltas with deadlines.
            let fields = intent.uses_fields();
            let bytes = intent == RowUse::Bytes
                || (fields && slot.and_then(|b| t.resident_hash(b)).is_none())
                || (intent == RowUse::Value && slot.and_then(|b| t.resident(b)).is_none());
            if slot
                .and_then(|b| t.bucket_deadline(b))
                .is_some_and(|d| d <= at || (!bytes && !allow_deadlines))
            {
                return None;
            }
            if bytes || fields {
                continue;
            }
            if intent == RowUse::Sequences {
                if let Some(b) = slot
                    && let Some(z) = t.prepare_sequence(b, k, &self.totals, true)
                {
                    let old = guards[pos].install_directory(b, Container::Sequence(*z));
                    old_rows.push(Some(Payload::Raw(old)));
                }
                continue;
            }
            if intent == RowUse::Scores {
                if let Some(b) = slot
                    && let Some(z) = t.prepare_zset(b, k, &self.totals)
                {
                    let old = guards[pos].install_directory(b, Container::ZSet(*z));
                    old_rows.push(Some(Payload::Raw(old)));
                }
                continue;
            }
            #[cfg(feature = "vector")]
            if intent == RowUse::Vectors {
                if let Some(b) = slot {
                    // COPY and RESTORE can leave a logical image. Use the same
                    // locked slot and deferred release as the other containers.
                    match t.prepare_vector(b, k, &self.totals) {
                        Ok(Some(rv)) => {
                            let old = guards[pos].install_directory(b, Container::Vector(rv));
                            old_rows.push(Some(Payload::Raw(old)));
                        }
                        Ok(None) => {}
                        Err(e) => return Some(Err(e)),
                    }
                }
                continue;
            }
            if resident_only
                && !slot.is_some_and(|b| {
                    t.resident(b).is_some()
                        || matches!(t.physical_entry(b).value, [crate::native::ESC, b'U', ..])
                })
            {
                return None;
            }
            let Some(b) = slot else {
                scratch.push(Some(NativeSet::empty(&[], &self.totals)));
                locations.push((i, pos, None));
                continue;
            };
            let temp = if t.resident(b).is_some() {
                None
            } else if intent == RowUse::MemberOrBytes
                && !matches!(
                    t.physical_entry(b).value,
                    [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..]
                )
            {
                // Let the ordinary byte handler decide type and error priority.
                // Never make a sibling set pay for this row's representation.
                continue;
            } else if matches!(
                t.physical_entry(b).value,
                [crate::native::ESC, b'S' | b'U', ..]
            ) {
                // A large first SADD or restored image has no directory yet.
                // Change representation once without a logical write.
                let t = &mut guards[pos];
                let previous = t.promote_set(b, k, &self.totals)?;
                old_rows.push(Some(Payload::Raw(previous)));
                None
            } else {
                Some(NativeSet::promote(
                    t.physical_entry(b).value,
                    &[],
                    &self.totals,
                    1,
                )?)
            };
            scratch.push(temp);
            locations.push((i, pos, Some(b)));
        }
        // Finish all promotions before borrowing byte rows. No resident
        // image is requested by a metadata-only operation.
        let mut resident = locations.iter().peekable();
        for (i, row) in original.iter_mut().enumerate().take(logical.len()) {
            if resident.next_if(|l| l.0 == i).is_none() {
                let (h, id) = routes[i];
                let t = &guards[ids.binary_search(&id).ok()?];
                let slot = t.find(h, physical[i]);
                let intent = member_keys[i];
                let entry = match slot {
                    Some(b) => t.scope_set(b, self, None),
                    #[cfg(feature = "vector")]
                    None if intent == RowUse::Vectors => Some(self.vacant_vector()),
                    None => None,
                };
                if let Some(entry) = entry {
                    let requested = match &entry {
                        ScopeEntry::Sequences { .. } => intent == RowUse::Sequences,
                        ScopeEntry::Scores { .. } => intent == RowUse::Scores,
                        ScopeEntry::Hash { .. } => intent.uses_fields(),
                        #[cfg(feature = "vector")]
                        ScopeEntry::Vector { .. } => intent == RowUse::Vectors,
                        _ => false,
                    };
                    if requested
                        && entry.can_stage(bound, allow_deadlines, intent == RowUse::PurgeFields)
                        && batch.bind(i, logical[i], entry, 0)
                    {
                        continue;
                    }
                }
                *row = slot.map(|b| t.physical_entry(b));
            }
        }
        for (&(i, pos, b), temp) in locations.iter().zip(&scratch) {
            let base = temp.as_deref().or_else(|| guards[pos].resident(b?))?;
            let now = if base.has_terms() { millis() } else { 0 };
            let entry = ScopeEntry::Set {
                base,
                expires_at: b.and_then(|bucket| guards[pos].bucket_deadline(bucket)),
                no_evict: b.is_some_and(|bucket| guards[pos].bucket_protected(bucket)),
                access: self.local_access(b.map_or(0, |bucket| guards[pos].access_word(bucket))),
            };
            if !entry.can_stage(bound, allow_deadlines, false)
                || !batch.bind(i, logical[i], entry, now)
            {
                return None;
            }
        }
        batch.select_all();
        let mut bytes = match run(&batch, &original) {
            Ok(edits) => edits,
            Err(e) => return Some(Err(e)),
        };
        if let Err(e) = crate::TransactionEdit::validate(&bytes, &original) {
            return Some(Err(e));
        }
        // After a replacement the ordinary byte rows own the lineage,
        // including any later DEL and recreation in this transaction.
        for (&(i, _, _), view) in locations.iter().zip(&batch.views) {
            match &bytes[i] {
                crate::TransactionEdit::Value(crate::Change::Keep) if !view.replaced.get() => {}
                crate::TransactionEdit::Put { .. }
                | crate::TransactionEdit::Value(crate::Change::Delete)
                    if view.replaced.get() => {}
                _ => return Some(Err(io::Error::other("unexpected edit to a staged set"))),
            }
        }
        for view in &batch.views {
            let edits = view.edits.borrow();
            if (!resident_only
                && edits.len().saturating_sub(bound)
                    > view.base.terms.as_ref().map_or(0, |t| t.items.len()))
                || edits.keys().any(|m| m.len() > u32::MAX as usize)
            {
                return Some(Err(io::Error::other("staged set exceeded bounds")));
            }
            drop(edits);
            match view.effect() {
                Ok(Some(edit)) => bytes[view.row] = edit,
                Ok(None) => {}
                Err(err) => return Some(Err(err)),
            }
        }
        if let Err(error) = batch.merge_effects(&mut bytes) {
            return Some(Err(error));
        }
        drop(batch);
        if let Err(e) = commit(&original, &bytes) {
            return Some(Err(e));
        }
        drop(original);
        let mut temps = locations.iter().zip(&mut scratch).peekable();
        let mut apply_err: Option<io::Error> = None;
        for (i, mut edit) in bytes.into_iter().enumerate() {
            let temp = temps
                .next_if(|(loc, _)| loc.0 == i)
                .and_then(|(_, s)| s.as_deref_mut());
            if matches!(edit, crate::TransactionEdit::Value(crate::Change::Keep)) {
                continue;
            }
            let (h, id) = routes[i];
            let t = &mut guards[ids.binary_search(&id).unwrap()];
            let key = physical[i];
            let b = t.find(h, key);
            // A mixed batch bypasses the engine's ordinary byte commit hook.
            // Register final images (including stream producer records) only
            // after durable acceptance and before releasing the row locks.
            crate::native::note_subexpiry_edit(self, key, &edit);
            if !self.prepare_container_edit(t, b, key, temp, &mut edit) {
                continue;
            }
            let change = crate::byte_memory::transaction::RowChange::<Vec<u8>>::from(edit)
                .inherit(b.is_some_and(|b| t.bucket_protected(b)));
            match self.apply_change(t, routes[i], key, b, change) {
                Ok(old) => old_rows.push(old),
                Err(e) => {
                    if apply_err.is_none() {
                        apply_err = Some(e);
                    }
                }
            }
        }
        if let Some(err) = apply_err {
            // Fence a committed batch before any reader can enter its shards.
            on_apply_error();
            drop(guards);
            return Some(Err(err));
        }
        published();
        drop(guards);
        Some(Ok(()))
    }
}
