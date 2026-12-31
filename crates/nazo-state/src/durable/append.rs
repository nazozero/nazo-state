#[cfg(feature = "fixed-clock")]
use super::Change;
use super::wire;
use super::{
    Bytes, EntryRef, Instant, Operation, PersistentStore, Serialize, WalOp, can_shorten_deadline,
    codec_error, encode_put, invalid, io, put_operation, set_put_frame_metadata,
};
use crate::byte_memory::Effects;
#[cfg(feature = "vector")]
use crate::native::vector::diskann_store::VectorTxOp;

impl<const SYNC: bool> PersistentStore<SYNC> {
    // Only canonical container images can be replaced by logical effects.
    // Unknown encodings remain ordinary byte writes.
    pub(super) fn container_delta<'a>(
        &self,
        old: Option<EntryRef<'a, [u8]>>,
        op: &WalOp<'a>,
        at: Option<Instant>,
    ) -> Option<WalOp<'a>> {
        let Operation::Put {
            key,
            value,
            expires_at,
            no_evict,
        } = *op
        else {
            return None;
        };
        match value.0 {
            [crate::native::ESC, b'h' | b'H' | b'e' | b'E', ..] => {
                self.hash_delta(old, key, value, expires_at, no_evict, at)
            }
            [crate::native::ESC, b'z', ..] => {
                self.score_delta(old, key, value, expires_at, no_evict, at)
            }
            [crate::native::ESC, b's' | b'S' | b'u' | b'U', ..] => {
                self.set_delta(old, key, value, expires_at, no_evict, at)
            }
            _ => None,
        }
    }

    pub(super) fn sequence_operation<'a>(
        key: &'a [u8],
        effects: &'a [u8],
        before: usize,
        after: usize,
        at: Option<Instant>,
        protect: bool,
        times: impl FnOnce() -> io::Result<(super::SystemTime, Instant)>,
    ) -> io::Result<WalOp<'a>> {
        let key = Bytes(key);
        let wire::Deadline::Live(expires_at) = wire::delta_deadline(after, at, times)? else {
            return Ok(Operation::Delete { key });
        };
        Ok(Operation::SequenceDelta {
            key,
            before,
            after,
            log: Bytes(effects),
            expires_at,
            no_evict: protect,
        })
    }

    pub(super) fn append_scope_edits(
        &self,
        read: &dyn crate::TransactionRead,
        edits: &[(Vec<u8>, crate::TransactionEdit)],
    ) -> io::Result<()> {
        // Scope validation already observed these guarded predecessors.
        let _capture = crate::AccessSnapshot::enter();
        self.append_transaction_edits(
            edits
                .iter()
                .map(|(key, edit)| ((key.as_slice(), edit.scope_predecessor(read, key)), edit)),
        )
    }

    pub(super) fn append_transaction_edits<'a>(
        &self,
        input: impl ExactSizeIterator<
            Item = (
                (&'a [u8], Option<EntryRef<'a, [u8]>>),
                &'a crate::TransactionEdit,
            ),
        >,
    ) -> io::Result<()> {
        // Filtering loses the size hint. Reserve before removing empty
        // patches so a wide transaction does not grow under shard locks.
        let mut edits = smallvec::SmallVec::<[_; 2]>::with_capacity(input.len());
        // Prepare owned fallbacks before borrowing them into WAL operations.
        // The input pass sees the original row and edit together, so there is
        // no need to search the staged list for patch or vector payloads.
        let mut images = Vec::new();
        #[cfg(feature = "vector")]
        let mut owned_vbytes = Vec::new();
        for ((key, row), edit) in input {
            if let crate::TransactionEdit::Patch { patch, .. } = edit {
                if patch.is_empty() {
                    continue;
                }
                let row = row.expect("validated live patch predecessor");
                const TRANSACTION_SPAN_BYTES: usize = 32;
                let record = key.len().saturating_add(TRANSACTION_SPAN_BYTES);
                if !wire::use_patch_redo(row, patch, self.fixed_deadline_mapping(), record) {
                    let mut value = row.value.to_vec();
                    patch.apply_validated(&mut value);
                    images.push((edits.len(), value));
                }
            }
            #[cfg(feature = "vector")]
            if let crate::TransactionEdit::ContainerDelta(d) = edit
                && let Effects::Vector {
                    ops,
                    dim,
                    m,
                    ef,
                    enc,
                    ..
                } = &d.effects
            {
                for op in ops {
                    if let VectorTxOp::Add { vector, .. } = op {
                        owned_vbytes.push(wire::vector_payload(vector, *dim, *m, *ef, *enc)?);
                    }
                }
            }
            edits.push(((key, row), edit));
        }
        let mut images = images.iter().peekable();
        let mut times = wire::frame_times(|| self.times());
        let mut operations = smallvec::SmallVec::<[WalOp<'_>; 2]>::new();
        #[cfg(feature = "vector")]
        let mut payloads = owned_vbytes.iter();
        for (index, ((key, row), edit)) in edits.into_iter().enumerate() {
            let op = match edit {
                crate::TransactionEdit::ContainerDelta(d) => {
                    let (before, at, protect) = (d.len, d.deadline, d.protected);
                    let renew = |expires_at| {
                        d.renewal().map(|(value_len, no_evict)| Operation::Renew {
                            key: Bytes(key),
                            value_len,
                            expires_at,
                            no_evict,
                        })
                    };
                    match &d.effects {
                        #[cfg(feature = "vector")]
                        Effects::Vector { ops, reset, .. } => {
                            if *reset {
                                operations.push(Operation::Delete { key: Bytes(key) });
                            }
                            let expires_at = wire::vector_deadline(at, &mut times)?;
                            operations.extend(renew(expires_at));
                            for op in ops {
                                let (member, vector, attr) = match op {
                                    VectorTxOp::Add { member, attr, .. } => (
                                        member,
                                        Some(payloads.next().unwrap().as_slice()),
                                        attr.as_deref(),
                                    ),
                                    VectorTxOp::Rem { member } => (member, None, None),
                                    VectorTxOp::SetAttr { member, attr } => {
                                        (member, None, Some(attr.as_ref()))
                                    }
                                };
                                operations.push(wire::vector_delta(
                                    key, member, vector, attr, expires_at, protect,
                                ));
                            }
                        }
                        Effects::Sequence(p) => {
                            if !p.log().is_empty() {
                                operations.push(Self::sequence_operation(
                                    key,
                                    p.log(),
                                    before,
                                    p.len(),
                                    at,
                                    protect,
                                    &mut times,
                                )?);
                            }
                        }
                        Effects::Scores { ops, after, .. } => {
                            if !ops.is_empty() {
                                operations.push(Self::score_operation(
                                    key, ops, before, *after, at, protect, &mut times,
                                )?);
                            }
                        }
                        Effects::Fields { ops, after, .. } => {
                            if !ops.is_empty() {
                                operations.push(Self::hash_operation(
                                    key, ops, before, *after, at, protect, &mut times,
                                )?);
                            }
                        }
                        Effects::Members(ops) => {
                            if ops.is_empty() && d.renewal().is_none() {
                                continue;
                            }
                            let wire::Deadline::Live(expires_at) =
                                wire::write_deadline(at, &mut times)?
                            else {
                                operations.push(Operation::Delete { key: Bytes(key) });
                                continue;
                            };
                            // Renew before applying any member effects in this frame.
                            operations.extend(renew(expires_at));
                            if d.timed && !ops.is_empty() {
                                operations.push(Operation::SetDelta {
                                    key: Bytes(key),
                                    prior: Some(before),
                                    len: ops.last().unwrap().borrowed().after,
                                    expires_at,
                                    no_evict: protect,
                                    edits: ops
                                        .iter()
                                        .map(|op| {
                                            let e = op.borrowed();
                                            (Bytes(e.member), e.state.stamp())
                                        })
                                        .collect(),
                                });
                            } else {
                                operations.extend(
                                    ops.iter()
                                        .map(|op| wire::member(key, &op.borrowed(), expires_at)),
                                );
                            }
                        }
                    }
                    continue;
                }
                crate::TransactionEdit::Patch { patch, .. } => {
                    let row = row.expect("validated live patch predecessor");
                    if images.peek().is_some_and(|(i, _)| *i == index) {
                        let (_, value) = images.next().unwrap();
                        Some(
                            put_operation(key, value, row.expires_at, &mut times)?
                                .with_no_evict(row.no_evict),
                        )
                    } else {
                        let template = put_operation(key, row.value, row.expires_at, &mut times)?;
                        if let Operation::Put { expires_at, .. } = template {
                            operations.extend(patch.segments().map(|(offset, bytes)| {
                                wire::field(key, expires_at, offset, bytes)
                            }));
                            None
                        } else {
                            Some(template)
                        }
                    }
                }
                crate::TransactionEdit::Touch => None,
                crate::TransactionEdit::Put {
                    value,
                    expires_at,
                    no_evict,
                    ..
                } => Some(
                    put_operation(key, value, *expires_at, &mut times)?.with_no_evict(*no_evict),
                ),
                crate::TransactionEdit::Metadata {
                    expires_at,
                    no_evict,
                } => {
                    let row = row.expect("validated metadata predecessor");
                    let op = put_operation(key, row.value, *expires_at, &mut times)?
                        .with_no_evict(*no_evict);
                    Some(op.deadline_only(true))
                }
                crate::TransactionEdit::Value(change) => {
                    self.update_operation(key, row, change, &mut times)?
                }
                crate::TransactionEdit::Representation { value, expires_at } => Some(
                    put_operation(key, value, *expires_at, &mut times)?
                        .with_no_evict(row.is_some_and(|row| row.no_evict)),
                ),
                crate::TransactionEdit::Expiration(at) => {
                    let row = row.expect("validated live deadline predecessor");
                    if row.expires_at == *at {
                        continue;
                    }
                    let op =
                        put_operation(key, row.value, *at, &mut times)?.with_no_evict(row.no_evict);
                    let shorten =
                        can_shorten_deadline(row.expires_at, *at, self.fixed_deadline_mapping());
                    Some(op.deadline_only(!shorten))
                }
            };
            if let Some(op) = op {
                let delta = match edit {
                    crate::TransactionEdit::Put { expires_at, .. }
                    | crate::TransactionEdit::Representation { expires_at, .. } => {
                        self.container_delta(row, &op, *expires_at)
                    }
                    _ => None,
                };
                operations.push(delta.unwrap_or(op));
            }
        }

        if !operations.is_empty() {
            self.append(operations.as_slice())?;
        }
        Ok(())
    }

    pub(super) fn append(&self, operations: &[WalOp<'_>]) -> io::Result<()> {
        self.healthy()?;
        if let [
            Operation::Put {
                key,
                value,
                expires_at: None,
                no_evict,
            },
        ] = operations
        {
            let mut frame = encode_put(
                key.0,
                value.0,
                crate::commit::lanes::take_frame_buf(),
                crate::journal::FRAME_HEADER_LEN,
            )?;
            set_put_frame_metadata(&mut frame, *no_evict);
            crate::journal::seal_frame(&mut frame);
            return self.journal.append_framed(frame);
        }
        // Wide multi-key writes can arrive through transaction edits as
        // well as replace_many_owned. Keep the same slice-oriented encoding.
        if matches!(operations, [Operation::Put { .. }, _, ..]) {
            return self.append_sized(operations);
        }
        self.append_operations(operations)
    }
    pub(super) fn append_sized(&self, batch: &(impl Serialize + ?Sized)) -> io::Result<()> {
        // Count slice lengths without walking the payload. WriteFlavor
        // then appends whole slices, independent of iterator inlining.
        let prefix = crate::journal::FRAME_HEADER_LEN;
        let size = postcard::experimental::serialized_size(batch).map_err(codec_error)?;
        let capacity = prefix
            .checked_add(size)
            .ok_or_else(|| invalid("byte transaction length overflow"))?;
        let mut frame = Vec::new();
        frame
            .try_reserve_exact(capacity)
            .map_err(io::Error::other)?;
        frame.resize(prefix, 0);
        postcard::to_io(batch, &mut frame).map_err(codec_error)?;
        crate::journal::seal_frame(&mut frame);
        self.journal.append_framed(frame)
    }
    pub(super) fn append_operations(
        &self,
        operations: &(impl Serialize + ?Sized),
    ) -> io::Result<()> {
        let prefix = crate::journal::FRAME_HEADER_LEN;
        let mut frame = crate::commit::lanes::take_frame_buf();
        frame.clear();
        frame.reserve(prefix + 64);
        frame.resize(prefix, 0);
        let mut bytes = postcard::to_extend(operations, frame).map_err(codec_error)?;
        crate::journal::seal_frame(&mut bytes);
        self.journal.append_framed(bytes)
    }
    #[doc(hidden)]
    #[cfg(feature = "fixed-clock")]
    pub fn supports_independent_puts(&self) -> bool {
        SYNC
    }
    #[doc(hidden)]
    #[cfg(feature = "fixed-clock")]
    pub fn sync_independent_puts(&self, key: Vec<u8>, mut values: Vec<Vec<u8>>) -> io::Result<()> {
        self.healthy()?;
        if values.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many independent puts",
            ));
        }
        let Some(last) = values.pop() else {
            return Ok(());
        };
        if !self.supports_independent_puts() {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "not a sync WAL"));
        }
        let prefix = crate::journal::FRAME_HEADER_LEN;
        let mut frames = Vec::with_capacity(values.len() + 1);
        #[cfg(feature = "search")]
        let mut lengths = [0; crate::MAX_WRITE_KEYS];
        let mut buffer = Vec::new();
        for value in values {
            #[cfg(feature = "search")]
            {
                lengths[frames.len()] = value.len();
            }
            let mut frame = encode_put(&key, &value, buffer, prefix)?;
            crate::journal::seal_frame(&mut frame);
            frames.push(frame);
            buffer = value;
            buffer.clear();
        }
        #[cfg(feature = "search")]
        {
            lengths[frames.len()] = last.len();
        }
        let mut last_frame = encode_put(&key, &last, buffer, prefix)?;
        crate::journal::seal_frame(&mut last_frame);
        frames.push(last_frame);
        let mut frames = Some(frames);
        let direct = self.inner.update(&key, |entry| {
            #[cfg(feature = "search")]
            if self.search_cache().matches(&key) {
                return (Change::Keep, Ok(false));
            }
            if entry.is_some_and(|row| row.no_evict) {
                for frame in frames.as_mut().unwrap() {
                    wire::protect_put_frame(frame);
                }
            }
            match self.journal.append_frames_framed(frames.take().unwrap()) {
                Ok(()) => (Change::set(last), Ok(true)),
                Err(e) => (Change::Keep, Err(e)),
            }
        })??;
        #[cfg(feature = "search")]
        if !direct {
            for (frame, len) in frames.unwrap().into_iter().zip(lengths) {
                let (_, value) = wire::put_fields(&frame, key.len(), len);
                crate::native::search::order::borrowed_update(self, &key, |_| {
                    (Change::set(value), ())
                })?;
            }
        }
        #[cfg(not(feature = "search"))]
        let _ = direct;
        self.healthy()
    }
}
