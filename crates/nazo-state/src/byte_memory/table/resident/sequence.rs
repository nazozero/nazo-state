use super::transaction::PendingRow;
use super::{
    Arc, Bucket, ByteStore, Container, ContainerDelta, Effects, Heap, Instant, OnceLock, Packed,
    Payload, ResidentEdit, RetiredPayload, SHORT_KEY, SetView, Table, Totals, io,
};
use crate::native::{
    SequenceEdit,
    sequence::{Pages, Patch},
};
pub struct NativeSequence {
    pub(super) pages: Pages,
    suffix: Box<[u8]>,
    image: OnceLock<Box<[u8]>>,
    totals: Arc<Totals>,
}
impl Drop for NativeSequence {
    fn drop(&mut self) {
        self.invalidate();
    }
}
impl NativeSequence {
    pub(super) fn memory(&self) -> (usize, &'static str, &'static str) {
        let bytes = self.owner_bytes() + self.image.get().map_or(0, |b| b.len());
        match self.pages {
            Pages::List(_) => (bytes, "list", "native-list"),
            Pages::Stream(_) => (bytes, "stream", "native-stream"),
        }
    }
    pub(in crate::byte_memory) fn has_subexpiry(&self) -> bool {
        matches!(&self.pages, Pages::Stream(stream) if stream.has_subexpiry())
    }

    pub(crate) fn canonical_len(&self) -> usize {
        self.pages.len()
    }
    pub(super) fn count(&self) -> usize {
        self.pages.count()
    }
    pub(crate) fn write_sequence(&self, out: &mut impl io::Write) -> io::Result<()> {
        self.pages.write(out)
    }
    pub(super) fn owner_bytes(&self) -> usize {
        size_of::<Container>() + self.suffix.len() + self.pages.allocated()
    }
    pub(super) fn len(&self) -> usize {
        self.canonical_len() + self.suffix.len()
    }
    pub(super) fn suffix(&self) -> &[u8] {
        &self.suffix
    }
    pub(super) fn invalidate(&mut self) -> Option<Box<[u8]>> {
        super::directory::invalidate_image(&mut self.image, &self.totals)
    }
    pub(super) fn encode(&self) -> Box<[u8]> {
        let mut raw = Vec::with_capacity(self.len());
        self.write_sequence(&mut raw).unwrap();
        raw.extend_from_slice(&self.suffix);
        raw.into_boxed_slice()
    }
    pub(super) fn image(&self) -> &[u8] {
        super::directory::cached_image(&self.image, &self.totals, || self.encode())
    }

    pub(crate) fn raw(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
}
impl Table {
    pub(in crate::byte_memory) fn resident_sequence(&self, b: Bucket) -> Option<&NativeSequence> {
        match self.container(b)? {
            Container::Sequence(base) => Some(base),
            _ => None,
        }
    }
}

impl Table {
    pub(super) fn publish_sequence(
        &mut self,
        b: Bucket,
        patch: &Patch,
        first_producer: impl FnOnce(),
    ) -> Option<RetiredPayload> {
        self.mutate_sequence(b, |h| {
            let tracked = h.has_subexpiry();
            let old = h.pages.publish(patch);
            if !tracked && h.has_subexpiry() {
                first_producer();
            }
            old
        })
    }
    fn mutate_sequence(
        &mut self,
        b: Bucket,
        change: impl FnOnce(&mut NativeSequence) -> Option<Box<[u8]>>,
    ) -> Option<RetiredPayload> {
        self.edit_resident(b, |container| {
            let Container::Sequence(h) = container else {
                unreachable!()
            };
            let original = change(h);
            ResidentEdit::Keep(h.invalidate().or(original))
        })
    }

    pub(in crate::byte_memory) fn prepare_sequence(
        &self,
        b: Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
        preserve: bool,
    ) -> Option<Box<NativeSequence>> {
        if matches!(b, Bucket::Short(_)) || self.is_container(b) {
            return None;
        }

        let raw = self.physical_entry(b).value;
        if raw.len() < 6 || !matches!(raw[1], b'y' | b'Y' | b'l') {
            return None;
        }
        let pages = Pages::load(raw, preserve).ok()?;
        Some(Box::new(NativeSequence {
            pages,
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
    pub(crate) fn edit_sequence_index(
        &self,
        key: &[u8],
        fixed: bool,
        check: Option<&dyn Fn() -> io::Result<()>>,
        mut edit: SequenceEdit<'_, '_>,
        submit: impl FnOnce(&[u8], usize, usize, Option<Instant>, bool) -> io::Result<()>,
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
        let Some(b) = guard.find(hash, key) else {
            if check.is_some() {
                return None;
            }
            let SequenceEdit::Push(push) = edit else {
                return None;
            };
            if !push.creates() {
                return None;
            }
            let mut pages = Default::default();
            if let Err(e) = push.validate(&pages) {
                return Some(Err(e));
            }
            push.append(&mut pages);
            let long = key.len() > SHORT_KEY;
            let owner = Box::new(Container::Sequence(NativeSequence {
                pages: Pages::List(pages),
                suffix: if long { key.into() } else { Box::default() },
                image: OnceLock::new(),
                totals: self.totals.clone(),
            }));
            let mut t = guard.track();
            let word = t.capture_access(None, false);
            t.touch(key);
            if long {
                let bytes = Payload::Native(owner);
                let body = Packed {
                    value_len: bytes.len() - key.len(),
                    bytes,
                };
                t.long.insert_body(&self.hash, hash, body, None);
            } else {
                let mut body = Heap::owned(key, Vec::new());
                body.data = Payload::Native(owner);
                t.heap.insert_body(&self.hash, hash, body, None);
            }
            t.finish_access(hash, key, word, true);
            return Some(Ok(()));
        };
        let at = guard.editable_deadline(b, fixed)?;
        if let Some(healthy) = check
            && let Err(e) = healthy()
        {
            return Some(Err(e));
        }
        let base = if let Some(h) = guard.resident_sequence(b) {
            if let Pages::Stream(stream) = &h.pages
                && let SequenceEdit::Stream(request) = &mut edit
            {
                use crate::native::stream::pages::DeletePlan;
                match stream.plan(request) {
                    Err(e) => return Some(Err(e)),
                    Ok(DeletePlan::General) => {}
                    Ok(DeletePlan::Missing) => {
                        guard.track().observe_bucket(b);
                        return Some(Ok(()));
                    }
                    Ok(DeletePlan::Mark(mark)) => {
                        if let Err(e) = submit(
                            &mark.log(),
                            stream.len(),
                            stream.marked_len(),
                            at,
                            guard.bucket_protected(b),
                        ) {
                            return Some(Err(e));
                        }
                        let mut t = guard.track();
                        retired = t.mutate_sequence(b, |h| {
                            let Pages::Stream(stream) = &mut h.pages else {
                                unreachable!()
                            };
                            stream.publish_mark(mark);
                            None
                        });
                        t.modified(b);
                        t.touch(key);
                        drop(t);
                        drop(retired);
                        return Some(Ok(()));
                    }
                }
            }
            if check.is_none()
                && let Pages::List(p) = &h.pages
                && let SequenceEdit::Push(push) = edit
            {
                if let Err(e) = push.validate(p) {
                    return Some(Err(e));
                }
                let mut t = guard.track();
                retired = t.mutate_sequence(b, |h| {
                    let Pages::List(p) = &mut h.pages else {
                        unreachable!()
                    };
                    push.append(p)
                });
                t.modified(b);
                t.touch(key);
                drop(t);
                drop(retired);
                return Some(Ok(()));
            }
            h
        } else {
            if guard.is_container(b) {
                return None;
            }
            // Memory already holds the correct row guard. Apply a compact
            // push here instead of restarting a second byte transaction.
            if check.is_none()
                && let SequenceEdit::Push(push) = &mut edit
                && let Some(result) = push.compact(guard.physical_entry(b).value)
            {
                return Some(match result {
                    Err(e) => Err(e),
                    Ok(crate::ByteEdit::Patch(p)) => {
                        if let Err(e) = p.validate(guard.physical_entry(b).value) {
                            return Some(Err(e));
                        }
                        drop(guard.patch(self, key, b, &p));
                        Ok(())
                    }
                    Ok(crate::ByteEdit::Value(mut change)) => {
                        if let crate::Change::Put { expires_at, .. } = &mut change {
                            *expires_at = at
                        }
                        self.update_prepared(
                            (hash, guard),
                            Some(b),
                            key,
                            |_, _| (change, Ok(())),
                            Heap::replace_owned,
                            Table::put_owned,
                        )
                    }
                });
            }
            if !edit.promote(guard.physical_entry(b).value, check.is_none())? {
                guard.track().observe_bucket(b);
                return Some(Ok(()));
            }
            prepared.insert(guard.prepare_sequence(b, key, &self.totals, false)?)
        };

        let mut patch = base.pages.patch();
        let changed = match patch.edit(&base.pages, edit) {
            Ok(c) => c,
            Err(e) => return Some(Err(e)),
        };
        if changed && patch.log().is_empty() {
            let mut t = guard.track();
            t.observe_bucket(b);
            t.invalidate(key);
            return Some(Ok(()));
        }
        if changed
            && let Err(e) = submit(
                patch.log(),
                base.canonical_len(),
                patch.len(),
                at,
                guard.bucket_protected(b),
            )
        {
            return Some(Err(e));
        }
        let mut t = guard.track();
        if changed && let Some(h) = prepared {
            prior = Some(t.install_directory(b, Container::Sequence(*h)))
        }
        if changed && patch.len() == 0 {
            retired = t.remove(b);
            t.touch(key);
        } else if changed {
            retired = t.publish_sequence(b, &patch, || self.note_subexpiry(key));
            t.modified(b);
            t.touch(key);
        } else {
            t.observe_bucket(b)
        }
        drop(t);
        drop((prior, retired));
        Some(Ok(()))
    }
}
#[cfg(feature = "persistence")]
impl ByteStore {
    pub(crate) fn restore_sequences(
        &mut self,
        key: &[u8],
        before: usize,
        at: Option<Instant>,
        effects: &[u8],
        len: usize,
        protect: bool,
    ) -> io::Result<()> {
        let (hash, id) = self.write_route(key);
        let mut t = self.shards[id].table.get_mut();
        let invalid =
            || io::Error::new(io::ErrorKind::InvalidData, "sequence predecessor mismatch");
        let mut b = t.delta_predecessor(hash, key, at).ok_or_else(invalid)?;
        // A checkpoint encodes the logical sequence, not its storage class.
        // A list that shrank in place may now fit a compact row. Only a
        // subsequent delta needs the directory back.
        if matches!(b, Bucket::Short(_)) {
            let raw = t.physical_entry(b).value.to_vec();
            t.install_heap(&self.hash, hash, Heap::owned(key, raw), at, protect);
            t.remove(b);
            b = t.find(hash, key).ok_or_else(invalid)?;
        }
        if t.resident_sequence(b).is_none() {
            let Some(h) = t.prepare_sequence(b, key, &self.totals, false) else {
                return Err(invalid());
            };
            t.install_directory(b, Container::Sequence(*h));
        }
        let h = t.resident_sequence(b).unwrap();

        let mut patch = h.pages.patch();
        if effects.is_empty() || before != h.canonical_len() {
            return Err(invalid());
        }
        patch.apply(&h.pages, effects)?;
        if patch.len() != len {
            return Err(invalid());
        }
        if len == 0 {
            return Err(invalid());
        }
        // Recovery rebuilds the scheduler once from the final live rows.
        t.publish_sequence(b, &patch, || {});
        t.set_no_evict(b, protect);
        Ok(())
    }
}
pub(super) struct Pending<'a> {
    pub(super) row: PendingRow<'a>,
    base: &'a NativeSequence,
    edits: std::cell::RefCell<Patch>,
}
impl<'a> Pending<'a> {
    pub(super) fn new(row: PendingRow<'a>, base: &'a NativeSequence) -> Self {
        Self {
            row,
            base,
            edits: base.pages.patch().into(),
        }
    }
    pub(super) fn metadata(&self) -> (usize, Option<Instant>) {
        self.row
            .metadata(self.base.pages.visible_count(&self.edits.borrow()))
    }
    pub(super) fn with<R>(&self, f: impl FnOnce(SetView<'_>) -> R) -> R {
        f(self.base.pages.view(Some(&self.edits.borrow())))
    }
    pub(super) fn edit(&self, edit: SequenceEdit<'_, '_>) -> io::Result<()> {
        if self.edits.borrow_mut().edit(&self.base.pages, edit)? {
            self.row.modified();
        }
        Ok(())
    }
    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        let patch = self.edits.replace(self.base.pages.patch());
        let changed = !patch.log().is_empty();
        if !changed && matches!(&patch, Patch::List(p) if p.invalidate) {
            return Ok(Some(crate::TransactionEdit::Touch));
        }
        if !changed {
            return Ok(self
                .row
                .access
                .as_ref()
                .and_then(crate::AccessState::changed_word)
                .map(crate::TransactionEdit::Access));
        }
        if patch.len() == 0 {
            return Ok(Some(crate::TransactionEdit::Value(crate::Change::Delete)));
        }
        let access = self.row.access.as_ref().map(|a| a.word());
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            ContainerDelta {
                effects: Effects::Sequence(Box::new(patch)),
                previous: self.row.deadline,
                deadline: self.row.deadline,
                protected: self.row.protected,
                timed: false,
                len: self.base.canonical_len(),
                count: self.base.count(),
                terms: 0,
                access,
            },
        ))))
    }
}
