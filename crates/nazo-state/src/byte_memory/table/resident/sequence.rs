use super::{
    Arc, Batch, Bucket, ByteStore, Container, ContainerDelta, Effects, Heap, Instant, OnceLock,
    PACKED_NO_EVICT, Packed, Payload, RetiredPayload, SHORT_KEY, SetView, Storage, Table, Totals,
    io,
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
impl NativeSequence {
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
    pub(super) fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }

    pub(crate) fn raw(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
}
impl Table {
    pub(in crate::byte_memory) fn resident_sequence(&self, b: Bucket) -> Option<&NativeSequence> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &self.heap.rows.get_bucket(i)?.body.data {
                Payload::Native(c) => match c.as_ref() {
                    Container::Sequence(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &self.long.rows.get_bucket(i)?.body.bytes {
                Payload::Native(c) => match c.as_ref() {
                    Container::Sequence(h) => Some(h),
                    _ => None,
                },
                _ => None,
            },
        }
    }
}

impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    fn mutate_sequence(
        &mut self,
        change: impl FnOnce(&mut NativeSequence) -> Option<Box<[u8]>>,
    ) -> Option<RetiredPayload> {
        let Self::Native(c) = self else {
            unreachable!()
        };
        let Container::Sequence(h) = c.as_mut() else {
            unreachable!()
        };
        let original = change(h);
        h.invalidate()
            .or(original)
            .map(|b| Payload::Raw(b.into_vec()))
    }
}
impl Table {
    pub(super) fn publish_sequence(&mut self, b: Bucket, patch: &Patch) -> Option<RetiredPayload> {
        self.mutate_sequence(b, |h| h.pages.publish(patch))
    }
    fn mutate_sequence(
        &mut self,
        b: Bucket,
        change: impl FnOnce(&mut NativeSequence) -> Option<Box<[u8]>>,
    ) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(_) => unreachable!(),
            Bucket::Heap(i) => {
                let row = &mut self.heap.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let retired = row.data.mutate_sequence(change);

                self.heap.allocated = self.heap.allocated - old + row.footprint();
                retired
            }
            Bucket::Long(i) => {
                let row = &mut self.long.rows.get_bucket_mut(i).unwrap().body;
                let old = row.footprint();
                let key_len = row.bytes.len() - (row.value_len & !PACKED_NO_EVICT);
                let retired = row.bytes.mutate_sequence(change);
                row.value_len = (row.value_len & PACKED_NO_EVICT) | (row.bytes.len() - key_len);
                self.long.allocated = self.long.allocated - old + row.footprint();
                retired
            }
        }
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
            let word = t.capture_access(None);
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
        let at = guard.set_deadline_at(b);
        if at.is_some_and(|d| !fixed || d <= Instant::now()) {
            return None;
        }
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
                        guard.track().observe_set(b);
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
                guard.track().observe_set(b);
                return Some(Ok(()));
            }
            prepared.insert(guard.prepare_sequence(b, key, &self.totals, false)?)
        };

        let mut patch = base.pages.patch();
        let changed = match patch.edit(&base.pages, edit) {
            Ok(c) => c,
            Err(e) => return Some(Err(e)),
        };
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
            retired = t.publish_sequence(b, &patch);
            t.modified(b);
            t.touch(key);
        } else {
            t.observe_set(b)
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
        let mut b = t.find(hash, key).ok_or_else(invalid)?;
        if t.set_deadline_at(b) != at {
            return Err(invalid());
        }
        // A checkpoint encodes the logical sequence, not its storage class.
        // A list that shrank in place may now fit a compact row. Only a
        // subsequent delta needs the directory back.
        if matches!(b, Bucket::Short(_)) {
            let raw = t.physical_entry(b).value.to_vec();
            t.install_heap(&self.hash, hash, key, raw, at);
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
        t.publish_sequence(b, &patch);
        t.set_no_evict(b, protect);
        Ok(())
    }
}
pub(super) struct Pending<'a> {
    pub(super) row: usize,
    key: &'a [u8],
    base: &'a NativeSequence,
    deadline: Option<Instant>,
    protected: bool,
    access: Option<crate::AccessState>,
    notify: fn(&[u8]),
    edits: std::cell::RefCell<Patch>,
}
impl<'a> Batch<'a> {
    pub(super) fn sequence_row(&self, k: &[u8]) -> Option<&Pending<'a>> {
        let (a, b) = self.sequence_range.get();
        let rows = &self.sequences[a..b];
        rows.binary_search_by_key(&k, |p| p.key)
            .ok()
            .map(|i| &rows[i])
    }
}
impl<'a> Pending<'a> {
    pub(super) fn new(
        row: usize,
        key: &'a [u8],
        base: &'a NativeSequence,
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
            edits: base.pages.patch().into(),
        }
    }
    pub(super) fn metadata(&self) -> (usize, Option<Instant>) {
        if let Some(a) = &self.access {
            a.reference().observe();
        }

        (
            self.base.pages.visible_count(&self.edits.borrow()),
            self.deadline,
        )
    }
    pub(super) fn with<R>(&self, f: impl FnOnce(SetView<'_>) -> R) -> R {
        f(self.base.pages.view(Some(&self.edits.borrow())))
    }
    pub(super) fn edit(&self, edit: SequenceEdit<'_, '_>) -> io::Result<()> {
        if self.edits.borrow_mut().edit(&self.base.pages, edit)? {
            if let Some(a) = &self.access {
                a.reference().modified()
            }
            (self.notify)(self.key);
        }
        Ok(())
    }
    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        let access = self.access.as_ref().map(|a| a.word());
        let patch = self.edits.replace(self.base.pages.patch());
        let changed = !patch.log().is_empty();
        if !changed && access.is_none() {
            return Ok(None);
        }
        if changed && patch.len() == 0 {
            return Ok(Some(crate::TransactionEdit::Value(crate::Change::Delete)));
        }
        Ok(Some(crate::TransactionEdit::ContainerDelta(Box::new(
            ContainerDelta {
                effects: Effects::Sequence(Box::new(patch)),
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
