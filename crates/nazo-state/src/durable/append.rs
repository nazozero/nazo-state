#[cfg(feature = "fixed-clock")]
use super::Change;
use super::{
    Bytes, EntryRef, Operation, PersistentStore, Serialize, WalOp, can_shorten_deadline,
    codec_error, encode_put, invalid, io, put_operation, set_put_frame_metadata,
};

impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn append_transaction_edits<'a>(
        &self,
        edits: impl Iterator<
            Item = (
                (&'a [u8], Option<EntryRef<'a, [u8]>>),
                &'a crate::TransactionEdit,
            ),
        >,
    ) -> io::Result<()> {
        let edits: smallvec::SmallVec<[_; 2]> = edits.collect();
        // Relative deadline clocks cannot prove the predecessor survives every
        // restart time. Also bound repeated key/span overhead: a long key with
        // many tiny patches must not cost more WAL bytes than its full image.
        // Own fallback buffers before borrowing any of them into WAL operations.
        let mut images = Vec::new();
        for (index, ((key, row), edit)) in edits.iter().enumerate() {
            if let crate::TransactionEdit::Patch { patch, .. } = edit {
                let row = row.expect("validated live patch predecessor");
                let redo_bytes = patch.changed_bytes().saturating_add(
                    patch
                        .segments()
                        .len()
                        .saturating_mul(key.len().saturating_add(32)),
                );
                if (row.expires_at.is_some() && !self.fixed_deadline_mapping())
                    || redo_bytes > row.value.len().saturating_add(key.len()).saturating_add(32)
                {
                    let mut value = row.value.to_vec();
                    patch.apply_validated(&mut value);
                    images.push((index, value));
                }
            }
        }
        let mut images = images.iter().peekable();
        let mut sample = None;
        let mut times = || match sample {
            Some(pair) => Ok(pair),
            None => Ok(*sample.insert(self.times()?)),
        };
        #[cfg(feature = "vector")]
        let mut owned_vbytes: Vec<Vec<u8>> = Vec::new();
        #[cfg(feature = "vector")]
        for ((_, _), edit) in edits.iter() {
            if let crate::TransactionEdit::ContainerDelta(d) = edit
                && let Some((vops, dim, m, ef, enc, ..)) = d.vector_ops()
            {
                for vop in vops {
                    if let crate::native::vector::diskann_store::VectorTxOp::Add {
                        vector, ..
                    } = vop
                    {
                        let b = super::wire::vector_payload(vector, dim, m, ef, enc)?;
                        owned_vbytes.push(b);
                    }
                }
            }
        }
        let mut operations = smallvec::SmallVec::<[WalOp<'_>; 2]>::new();
        #[cfg(feature = "vector")]
        let mut vb_idx = 0usize;
        for (index, ((key, row), edit)) in edits.into_iter().enumerate() {
            let op = match edit {
                crate::TransactionEdit::ContainerDelta(d) => {
                    #[cfg(feature = "vector")]
                    if let Some((vops, .., reset, at, protect)) = d.vector_ops() {
                        if reset {
                            operations.push(Operation::Delete { key: Bytes(key) });
                        }
                        let expires_at = match at {
                            None => None,
                            Some(deadline) => {
                                let (wall, mono) = times()?;
                                super::absolute_deadline(Some(deadline), wall, mono)?
                            }
                        };
                        // Renew an expired predecessor before replaying member changes.
                        if let Some((value_len, no_evict)) = d.renewal() {
                            operations.push(Operation::Renew {
                                key: Bytes(key),
                                value_len,
                                expires_at,
                                no_evict,
                            });
                        }
                        for vop in vops {
                            match vop {
                                crate::native::vector::diskann_store::VectorTxOp::Add {
                                    member,
                                    attr,
                                    ..
                                } => {
                                    let vb = owned_vbytes[vb_idx].as_slice();
                                    vb_idx += 1;
                                    operations.push(Operation::VectorDelta {
                                        key: Bytes(key),
                                        op: 1,
                                        member: Bytes(member.as_slice()),
                                        vector: Bytes(vb),
                                        attr: attr.as_deref().map(Bytes),
                                        expires_at,
                                        no_evict: protect,
                                    });
                                }
                                crate::native::vector::diskann_store::VectorTxOp::Rem {
                                    member,
                                } => {
                                    operations.push(Operation::VectorDelta {
                                        key: Bytes(key),
                                        op: 2,
                                        member: Bytes(member.as_slice()),
                                        vector: Bytes(&[]),
                                        attr: None,
                                        expires_at,
                                        no_evict: protect,
                                    });
                                }
                                crate::native::vector::diskann_store::VectorTxOp::SetAttr {
                                    member,
                                    attr,
                                } => {
                                    operations.push(Operation::VectorDelta {
                                        key: Bytes(key),
                                        op: 3,
                                        member: Bytes(member.as_slice()),
                                        vector: Bytes(&[]),
                                        attr: Some(Bytes(attr.as_slice())),
                                        expires_at,
                                        no_evict: protect,
                                    });
                                }
                            }
                        }
                        continue;
                    }
                    if let Some((ops, before, after, at, protect)) = d.sequences() {
                        if !ops.is_empty() {
                            operations.push(
                                self.sequence_operation(key, ops, before, after, at, protect)?,
                            )
                        }
                        continue;
                    }
                    if let Some((ops, before, after, at, protect)) = d.scores() {
                        if !ops.is_empty() {
                            operations
                                .push(self.score_operation(key, ops, before, after, at, protect)?)
                        }
                        continue;
                    }
                    if let Some(g) = d.fields() {
                        if !g.ops.is_empty() {
                            operations.push(self.hash_operation(
                                key,
                                g.ops,
                                g.before,
                                g.after,
                                g.deadline,
                                g.protected,
                            )?)
                        }
                        continue;
                    }
                    let mut ops = Vec::new();
                    self.log_members(&mut ops, std::slice::from_ref(&d.group(key)))?;
                    operations.extend(ops);
                    continue;
                }
                crate::TransactionEdit::Patch { patch, .. } => {
                    if patch.is_empty() {
                        continue;
                    }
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
                                match expires_at {
                                    Some(expires_at) => Operation::TimedField {
                                        key: Bytes(key),
                                        offset,
                                        expires_at,
                                        bytes: Bytes(bytes),
                                    },
                                    None => Operation::Field {
                                        key: Bytes(key),
                                        offset,
                                        bytes: Bytes(bytes),
                                    },
                                }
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
                        self.set_delta(row, &op, *expires_at)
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
        let mut buffer = Vec::new();
        for value in values {
            let mut frame = encode_put(&key, &value, buffer, prefix)?;
            crate::journal::seal_frame(&mut frame);
            frames.push(frame);
            buffer = value;
            buffer.clear();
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
                    set_put_frame_metadata(frame, true);
                    crate::journal::seal_frame(frame);
                }
            }
            match self.journal.append_frames_framed(frames.take().unwrap()) {
                Ok(()) => (Change::set(last), Ok(true)),
                Err(e) => (Change::Keep, Err(e)),
            }
        })??;
        #[cfg(feature = "search")]
        if !direct {
            for frame in frames.unwrap() {
                let operations: Vec<Operation<&[u8], &[u8]>> =
                    postcard::from_bytes(&frame[prefix..]).map_err(codec_error)?;
                let [
                    Operation::Put {
                        value,
                        expires_at: None,
                        ..
                    },
                ] = operations.as_slice()
                else {
                    return Err(invalid("unexpected independent put frame"));
                };
                crate::native::search::order::borrowed_update(self, &key, |_| {
                    (Change::set(*value), ())
                })?;
            }
        }
        #[cfg(not(feature = "search"))]
        let _ = direct;
        self.healthy()
    }
}
