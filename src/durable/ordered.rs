//! Stage a sequence against borrowed store rows, preserving its individual WAL frames.
use super::{
    Operation, PersistentStore, WalOp, can_shorten_deadline, codec_error, invalid, operation,
};
use crate::byte_memory::RowChange;
use crate::{Change, EntryRef, MAX_WRITE_KEYS, TooManyWriteKeys};
use smallvec::SmallVec;
use std::{
    cell::Cell,
    io,
    time::{Instant, SystemTime},
};

const _: () = assert!(MAX_WRITE_KEYS <= u64::BITS as usize);

/// An ordered sequence under the declared keys' shard guards. Indices refer
/// to positions in the distinct key slice supplied to `ordered_batch`.
pub struct OrderedBatch<'a> {
    keys: &'a [&'a [u8]],
    original: &'a [Option<EntryRef<'a, [u8]>>],
    changes: Vec<RowChange<Vec<u8>>>,
    patches: Vec<Option<crate::BytePatch>>,
    // Bit i marks a key touched since the last command boundary.
    dirty: u64,
    expired: u64,
    lazy_expiry: bool,
    deadline_only: u64,
    renew: u64,
    ordinary_wal: bool,
    fixed_clock: bool,
    observed: Cell<Option<Instant>>,
    frames: Vec<Vec<u8>>,
    commands: usize,
    bytes: usize,
    owned_bytes: usize,
    prefix: usize,
    times: &'a dyn Fn() -> io::Result<(SystemTime, Instant)>,
}

impl OrderedBatch<'_> {
    /// Borrow the latest staged value, including changes made in this command.
    /// Out-of-range indices return None. Each logical command observes one snapshot time.
    pub fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        let entry = match self.changes.get(index)? {
            // OrderedBatch retains materialized private rows and keeps redo
            // separately per command. Final transaction patches never enter it.
            RowChange::ContainerDelta(_) | RowChange::Patch { .. } => {
                unreachable!("unmaterialized ordered row")
            }
            RowChange::Value(Change::Keep) | RowChange::Touch => self.original[index]?,
            RowChange::Expiration(at) => EntryRef {
                allocated_bytes: self.original[index]?.allocated_bytes,
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || crate::AccessConfig::modified_word(0),
                    |row| crate::AccessConfig::modified_word(row.access_word),
                ),
                no_evict: self.original[index]?.no_evict,
                value: self.original[index]?.value,
                expires_at: *at,
            },
            RowChange::Metadata {
                expires_at,
                no_evict,
            } => EntryRef {
                allocated_bytes: self.original[index]?.allocated_bytes,
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || crate::AccessConfig::modified_word(0),
                    |row| crate::AccessConfig::modified_word(row.access_word),
                ),
                value: self.original[index]?.value,
                expires_at: *expires_at,
                no_evict: *no_evict,
            },
            RowChange::Put {
                value,
                expires_at,
                no_evict,
                access,
            } => EntryRef {
                allocated_bytes: value.capacity()
                    + std::mem::size_of::<RowChange<Vec<u8>>>()
                    + access.allocated_bytes(),
                access: match access {
                    crate::AccessMetadata::Preserve => {
                        self.original[index].and_then(|entry| entry.access)
                    }
                    _ => access.reference(),
                },
                access_word: access.word().unwrap_or_else(|| {
                    self.original[index].map_or_else(
                        || crate::AccessConfig::modified_word(0),
                        |row| row.access_word,
                    )
                }),
                value: value.as_slice(),
                expires_at: *expires_at,
                no_evict: *no_evict,
            },
            RowChange::Value(Change::Delete) => return None,
            #[cfg(feature = "key-watch")]
            RowChange::MissingDelete => return None,
            RowChange::Value(Change::Put { value, expires_at })
            | RowChange::Representation { value, expires_at } => EntryRef {
                allocated_bytes: value.capacity() + std::mem::size_of::<RowChange<Vec<u8>>>(),
                access: self.original[index].and_then(|entry| entry.access),
                access_word: self.original[index].map_or_else(
                    || crate::AccessConfig::modified_word(0),
                    |row| crate::AccessConfig::modified_word(row.access_word),
                ),
                no_evict: self.original[index].is_some_and(|entry| entry.no_evict),
                value: value.as_slice(),
                expires_at: *expires_at,
            },
        };
        if let Some(at) = entry.expires_at {
            let now = self.observed.get().unwrap_or_else(|| {
                let now = Instant::now();
                self.observed.set(Some(now));
                now
            });
            if at <= now {
                return None;
            }
        }
        Some(entry)
    }

    /// Observe expiry without staging a change. Used by native index plans,
    /// whose source and dependent postings must be edited together.
    #[doc(hidden)]
    pub fn observed_entry(&self, index: usize) -> (Option<EntryRef<'_, [u8]>>, bool) {
        let entry = self.entry(index);
        let mask = 1u64.checked_shl(index as u32).unwrap_or(0);
        let due = entry.is_none()
            && self
                .original
                .get(index)
                .copied()
                .flatten()
                .is_some_and(|entry| entry.expires_at.is_some())
            && matches!(
                self.changes.get(index),
                Some(RowChange::Value(Change::Keep) | RowChange::Touch)
            );
        (entry, self.expired & mask != 0 || due)
    }

    /// Reclaim only when a business lookup observes an expired row. Admission
    /// and control-plane reads keep using entry() without publishing expiry.
    pub fn reclaim_expired(&mut self, index: usize) -> io::Result<bool> {
        let mask = 1u64.checked_shl(index as u32).unwrap_or(0);
        let due = self
            .original
            .get(index)
            .copied()
            .flatten()
            .is_some_and(|entry| entry.expires_at.is_some())
            && matches!(
                self.changes.get(index),
                Some(RowChange::Value(Change::Keep) | RowChange::Touch)
            )
            && self.entry(index).is_none();
        if self.lazy_expiry && (self.expired & mask != 0 || due) {
            self.set(index, Change::Delete)?;
            // An expired physical row is distinct from a never-present miss.
            // Preserve its publication even though the logical entry is None.
            self.touch(index)?;
            self.expired &= !mask;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn set_access(&mut self, index: usize, state: crate::AccessMetadata) -> io::Result<()> {
        match self.changes.get_mut(index) {
            Some(RowChange::Put { access, .. }) => {
                *access = state;
                Ok(())
            }
            _ => Err(io::Error::other("private access requires a staged value")),
        }
    }

    /// Stage one change. Keep preserves previous writes to this position.
    pub fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        let was_missing = self.entry(index).is_none();
        let no_evict = self.entry(index).is_some_and(|row| row.no_evict);
        #[cfg(feature = "key-watch")]
        let miss = matches!(change, Change::Delete)
            && !matches!(
                self.changes.get(index),
                Some(RowChange::Value(Change::Delete) | RowChange::Touch)
            )
            && self.entry(index).is_none();
        let current = self.changes.get_mut(index).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "ordered batch key index out of bounds",
            )
        })?;
        if self.commands == MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many ordered commands",
            ));
        }
        if !matches!(change, Change::Keep) {
            self.patches[index] = None;
            if let RowChange::Value(Change::Put { value, .. })
            | RowChange::Put { value, .. }
            | RowChange::Representation { value, .. } = current
            {
                self.owned_bytes -= value.capacity();
            }
            if let Change::Put { value, .. } = &change {
                self.owned_bytes = self.owned_bytes.saturating_add(value.capacity());
            }
            let access = if was_missing && matches!(change, Change::Put { .. }) {
                crate::AccessMetadata::Word(crate::AccessConfig::modified_word(0))
            } else if matches!(change, Change::Put { .. }) {
                match current {
                    RowChange::Put { access, .. } => std::mem::take(access),
                    _ => Default::default(),
                }
            } else {
                Default::default()
            };
            *current = match change {
                Change::Put { value, expires_at } => RowChange::Put {
                    value,
                    expires_at,
                    no_evict,
                    access,
                },
                other => RowChange::Value(other),
            };
            #[cfg(feature = "key-watch")]
            if miss {
                *current = RowChange::MissingDelete;
            }
            self.dirty |= 1u64 << index;
            self.expired &= !(1u64 << index);
            self.deadline_only &= !(1u64 << index);
        }
        Ok(())
    }
    pub fn put_object(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        self.set(index, Change::Put { value, expires_at })?;
        let RowChange::Put { no_evict: flag, .. } = &mut self.changes[index] else {
            unreachable!()
        };
        *flag = no_evict;
        Ok(())
    }
    pub fn metadata(
        &mut self,
        index: usize,
        expires_at: Option<Instant>,
        no_evict: bool,
    ) -> io::Result<()> {
        let entry = self
            .entry(index)
            .ok_or_else(|| invalid("metadata requires a live value"))?;
        let relative = self.dirty & (1u64 << index) == 0;
        let prior_expiry = entry.expires_at;
        match &mut self.changes[index] {
            RowChange::Put {
                expires_at: at,
                no_evict: flag,
                ..
            } => {
                *at = expires_at;
                *flag = no_evict;
            }
            RowChange::Value(Change::Put { value, .. })
            | RowChange::Representation { value, .. } => {
                self.changes[index] = RowChange::Put {
                    value: std::mem::take(value),
                    expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
            change => {
                *change = RowChange::Metadata {
                    expires_at,
                    no_evict,
                }
            }
        }
        self.patches[index] = None;
        self.dirty |= 1u64 << index;
        self.deadline_only &= !(1u64 << index);
        if relative && self.ordinary_wal {
            self.deadline_only |= 1u64 << index;
            self.renew |= 1u64 << index;
        } else if relative && prior_expiry == expires_at {
            self.renew &= !(1u64 << index);
        }
        Ok(())
    }

    /// Reuse the first private value for subsequent small edits. Each completed
    /// command retains its own field-redo frame; abort still drops the complete
    /// private view without touching the original rows.
    pub fn edit_bytes(&mut self, index: usize, edit: crate::ByteEdit) -> io::Result<()> {
        let crate::ByteEdit::Patch(patch) = edit else {
            return self.set(index, edit.into_change(self.entry(index))?);
        };
        if self.commands == MAX_WRITE_KEYS || index >= self.keys.len() {
            return Err(invalid("invalid ordered byte edit"));
        }
        let entry = self
            .entry(index)
            .ok_or_else(|| invalid("byte patch requires a live value"))?;
        patch.validate(entry.value)?;
        if patch.is_empty() {
            return Ok(());
        }
        let bit = 1u64 << index;
        let no_evict = entry.no_evict;
        let relative = self.dirty & bit == 0 && (entry.expires_at.is_none() || self.fixed_clock);
        match &mut self.changes[index] {
            RowChange::Value(Change::Put { value, .. }) | RowChange::Put { value, .. } => {
                patch.apply(value)?
            }
            RowChange::Representation { value, expires_at } => {
                patch.apply(value)?;
                self.changes[index] = RowChange::Put {
                    value: std::mem::take(value),
                    expires_at: *expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
            _ => {
                let entry = self.entry(index).unwrap();
                let expires_at = entry.expires_at;
                let mut value = entry.value.to_vec();
                patch.apply(&mut value)?;
                self.owned_bytes = self.owned_bytes.saturating_add(value.capacity());
                self.changes[index] = RowChange::Put {
                    value,
                    expires_at,
                    no_evict,
                    access: Default::default(),
                };
            }
        }
        self.patches[index] = relative.then_some(patch);
        self.dirty |= bit;
        self.deadline_only &= !bit;
        self.renew &= !bit;
        Ok(())
    }

    /// Invalidate the key at publication without emitting a WAL operation.
    pub fn touch(&mut self, index: usize) -> io::Result<()> {
        let current = self
            .changes
            .get_mut(index)
            .ok_or_else(|| invalid("ordered batch key index out of bounds"))?;
        if matches!(current, RowChange::Value(Change::Keep)) {
            *current = RowChange::Touch;
        } else if let RowChange::Representation { value, expires_at } = current {
            let (value, expires_at) = (std::mem::take(value), *expires_at);
            *current = RowChange::Value(Change::Put { value, expires_at });
        }
        #[cfg(feature = "key-watch")]
        if matches!(current, RowChange::MissingDelete) {
            *current = RowChange::Value(Change::Delete);
        }
        Ok(())
    }

    /// Persist a representation update while retaining any prior logical write.
    pub fn representation(
        &mut self,
        index: usize,
        value: Vec<u8>,
        expires_at: Option<Instant>,
    ) -> io::Result<()> {
        if self
            .entry(index)
            .is_none_or(|entry| entry.expires_at != expires_at)
        {
            return Err(invalid("invalid representation update"));
        }
        let untouched = matches!(
            self.changes[index],
            RowChange::Value(Change::Keep) | RowChange::Representation { .. }
        );
        self.set(index, Change::Put { value, expires_at })?;
        if untouched
            && let RowChange::Put {
                value, expires_at, ..
            } = std::mem::replace(&mut self.changes[index], RowChange::Value(Change::Keep))
        {
            self.changes[index] = RowChange::Representation { value, expires_at };
        }
        Ok(())
    }

    /// Change a live key's deadline. Values staged by a preceding command
    /// keep their owned allocation.
    pub fn expire(&mut self, index: usize, at: Option<Instant>) -> io::Result<()> {
        if self.commands == MAX_WRITE_KEYS || index >= self.keys.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid ordered expiration",
            ));
        }
        let Some(entry) = self.entry(index) else {
            return Ok(());
        };
        let bit = 1u64 << index;
        // A same-command set may have replaced the body without producing its
        // own frame yet. Only reference a previous completed command.
        let relative = self.dirty & bit == 0;
        let shorten = relative && can_shorten_deadline(entry.expires_at, at, self.fixed_clock);
        let compact = shorten || (relative && self.ordinary_wal);
        self.patches[index] = None;
        if at.is_some_and(|deadline| deadline <= Instant::now()) {
            // An already-due change deletes the resident row itself. Do not
            // copy a large value just to publish it with an expired deadline.
            return self.set(index, Change::Delete);
        }
        match &mut self.changes[index] {
            RowChange::ContainerDelta(_) => unreachable!("not an ordered edit"),
            row
            @ (RowChange::Value(Change::Keep) | RowChange::Touch | RowChange::Expiration(_))
                if compact =>
            {
                *row = RowChange::Expiration(at);
            }
            RowChange::Value(Change::Keep) | RowChange::Touch | RowChange::Expiration(_) => {
                let value = self.original[index].unwrap().value.to_vec();
                self.owned_bytes = self.owned_bytes.saturating_add(value.capacity());
                self.changes[index] = RowChange::Value(Change::Put {
                    value,
                    expires_at: at,
                });
            }
            RowChange::Value(Change::Put { expires_at, .. })
            | RowChange::Put { expires_at, .. }
            | RowChange::Metadata { expires_at, .. } => *expires_at = at,
            RowChange::Representation { value, .. } => {
                let value = std::mem::take(value);
                self.changes[index] = RowChange::Value(Change::Put {
                    value,
                    expires_at: at,
                });
            }
            RowChange::Value(Change::Delete) | RowChange::Patch { .. } => unreachable!(),
            #[cfg(feature = "key-watch")]
            RowChange::MissingDelete => unreachable!(),
        }
        if compact {
            self.deadline_only |= bit;
            if !shorten {
                self.renew |= bit;
            }
        } else {
            self.deadline_only &= !bit;
        }
        self.dirty |= bit;
        Ok(())
    }

    /// Finish one logical command. A mutating command gets its own recovery
    /// frame; repeated changes to one key in that command resolve to the last.
    pub fn finish_command(&mut self) -> io::Result<()> {
        if self.commands == MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many ordered commands",
            ));
        }
        if self.dirty != 0 {
            let mut dirty = self.dirty;
            let mut operations = SmallVec::<[WalOp<'_>; 2]>::new();
            let mut sample = None;
            while dirty != 0 {
                let i = dirty.trailing_zeros() as usize;
                dirty &= dirty - 1;
                let times = || match sample {
                    Some(pair) => Ok(pair),
                    None => Ok(*sample.insert((self.times)()?)),
                };
                let op = match &self.changes[i] {
                    RowChange::ContainerDelta(_) | RowChange::Patch { .. } => {
                        unreachable!("unmaterialized ordered row")
                    }
                    RowChange::Touch => None,
                    RowChange::Put {
                        value,
                        expires_at,
                        no_evict,
                        ..
                    } => Some(
                        super::put_operation(self.keys[i], value, *expires_at, times)?
                            .with_no_evict(*no_evict),
                    ),
                    RowChange::Metadata {
                        expires_at,
                        no_evict,
                    } => Some(
                        super::put_operation(
                            self.keys[i],
                            self.original[i].unwrap().value,
                            *expires_at,
                            times,
                        )?
                        .with_no_evict(*no_evict),
                    ),
                    RowChange::Value(change) => operation(self.keys[i], change, times)?.map(|op| {
                        op.with_no_evict(self.original[i].is_some_and(|row| row.no_evict))
                    }),
                    RowChange::Representation { value, expires_at } => Some(
                        super::put_operation(self.keys[i], value, *expires_at, times)?
                            .with_no_evict(self.original[i].is_some_and(|row| row.no_evict)),
                    ),
                    #[cfg(feature = "key-watch")]
                    RowChange::MissingDelete => Some(Operation::Delete {
                        key: super::Bytes(self.keys[i]),
                    }),
                    RowChange::Expiration(at) => Some(
                        super::put_operation(
                            self.keys[i],
                            self.original[i].unwrap().value,
                            *at,
                            times,
                        )?
                        .with_no_evict(self.original[i].unwrap().no_evict),
                    ),
                };
                if let Some(op) = op {
                    if let (
                        Some(patch),
                        Operation::Put {
                            key, expires_at, ..
                        },
                    ) = (&self.patches[i], &op)
                    {
                        for (offset, bytes) in patch.segments() {
                            operations.push(match expires_at {
                                Some(expires_at) => Operation::TimedField {
                                    key: super::Bytes(key.0),
                                    offset,
                                    expires_at: *expires_at,
                                    bytes: super::Bytes(bytes),
                                },
                                None => Operation::Field {
                                    key: super::Bytes(key.0),
                                    offset,
                                    bytes: super::Bytes(bytes),
                                },
                            });
                        }
                        continue;
                    }
                    operations.push(if self.deadline_only & (1u64 << i) != 0 {
                        op.deadline_only(self.renew & (1u64 << i) != 0)
                    } else {
                        op
                    });
                }
            }
            let frame = encode_after_images(operations.as_slice(), self.prefix)?;
            self.bytes = self.bytes.saturating_add(frame.len() - self.prefix);
            self.frames.push(frame);
            drop(operations);
            self.dirty = 0;
            self.deadline_only = 0;
            self.renew = 0;
            for patch in &mut self.patches {
                *patch = None;
            }
        }
        self.commands += 1;
        self.observed.set(None);
        Ok(())
    }

    /// Total encoded WAL payload bytes in the completed commands.
    pub fn staged_bytes(&self) -> usize {
        self.bytes
    }

    /// Budget both encoded frames and the owned row values still awaiting publication.
    /// A single command may cross the budget, as with full-image frames.
    pub fn staged_working_bytes(&self) -> usize {
        self.bytes.max(self.owned_bytes)
    }
}

// The deadline follows the value in a Put. Let Postcard count its fields
// (serialize_bytes counts a slice in O(1)) so writing the deadline cannot
// double the capacity of an already complete large value.
fn encode_after_images(operations: &[WalOp<'_>], prefix: usize) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    if matches!(operations, [Operation::Put { .. }]) {
        let size = postcard::experimental::serialized_size(operations).map_err(codec_error)?;
        let capacity = prefix
            .checked_add(size)
            .ok_or_else(|| invalid("byte transaction length overflow"))?;
        buf.try_reserve_exact(capacity).map_err(io::Error::other)?;
    }
    buf.resize(prefix, 0);
    postcard::to_extend(operations, buf).map_err(codec_error)
}

impl<const SYNC: bool> PersistentStore<SYNC> {
    /// Execute at most MAX_WRITE_KEYS ordered commands on at most MAX_WRITE_KEYS
    /// distinct positions. The callback runs once under all affected guards
    /// and must not re-enter the store. Finish each command before returning.
    /// Callback errors/unwinds discard staged changes. On success all affected
    /// rows are published after the instance's write/sync barrier. Ordinary
    /// WALs synchronize the complete group once in Sync. Sync extents use
    /// their existing group proof and Write extents write ordinary frames. A crash or I/O failure can leave a prefix of complete
    /// commands on disk even if the group never returned success.
    pub fn ordered_batch<R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.execute_ordered::<false, R>(keys, run)
    }

    pub(super) fn execute_ordered<const EARLY: bool, R>(
        &self,
        keys: &[&[u8]],
        run: impl FnOnce(&mut OrderedBatch<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.healthy()?;
        if keys.len() > MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                TooManyWriteKeys,
            ));
        }
        let prefix = self.frame_prefix_len();
        let mut admitted = None;
        let mut callback = Some(run);
        let mut rejected = None;
        let result = self.inner.try_transaction_observed_with_publish(
            keys,
            |original, expired| {
                self.healthy()?;
                let mut batch = OrderedBatch {
                    keys,
                    original,
                    changes: (0..keys.len())
                        .map(|_| RowChange::Value(Change::Keep))
                        .collect(),
                    patches: (0..keys.len()).map(|_| None).collect(),
                    dirty: 0,
                    expired,
                    lazy_expiry: self.inner.lazy_expiry_enabled(),
                    deadline_only: 0,
                    renew: 0,
                    ordinary_wal: self.ordinary_wal(),
                    fixed_clock: self.fixed_deadline_mapping(),
                    observed: Cell::new(None),
                    frames: Vec::new(),
                    commands: 0,
                    bytes: 0,
                    owned_bytes: 0,
                    prefix,
                    times: &|| self.times(),
                };
                let result = callback.take().unwrap()(&mut batch)?;
                let commit = if batch.dirty != 0 {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "unfinished ordered command",
                    ))
                } else if EARLY {
                    let journal = self.ordinary();
                    journal
                        .queue_visible(batch.frames)
                        .map(|at| admitted = Some(super::publish_first::Ticket::new(journal, at)))
                } else if batch.frames.is_empty() {
                    self.healthy()
                } else {
                    self.journal.append_ordered(batch.frames)
                };
                if let Err(error) = commit {
                    // A caller-supplied result can own arbitrary destructors.
                    rejected = Some(result);
                    return Err(error);
                }
                Ok((batch.changes, result))
            },
            || {},
        )?;
        if let Some(ticket) = admitted {
            ticket.complete()?;
        }
        self.healthy()?;
        Ok(result)
    }
}
