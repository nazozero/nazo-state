use super::{
    Bytes, Instant, Operation, PersistentStore, Serialize, WalOp, absolute_deadline, byte_recovery,
    codec_error, io, put_operation,
};

pub(super) struct CheckpointCut {
    prefix: u64,
    first_expiry: Option<Instant>,
}
impl<const SYNC: bool> PersistentStore<SYNC> {
    /// Replace the physical keyspace with one recoverable frame before publication.
    pub fn replace_snapshot(&self, entries: Vec<crate::SnapshotEntry>) -> io::Result<()> {
        self.replace_snapshot_with_publish(entries, || {})
    }

    /// Notify after WAL success and all snapshot rows publish, while every
    /// shard remains locked. The callback must not panic or re-enter storage.
    pub fn replace_snapshot_with_publish(
        &self,
        entries: Vec<crate::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.healthy()?;
        self.inner.replace_snapshot_after(
            entries,
            |obsolete, entries| {
                self.healthy()?;
                let mut clock = None;
                let mut times = || match clock {
                    Some(pair) => Ok(pair),
                    None => Ok(*clock.insert(self.times()?)),
                };
                let mut operations = Vec::with_capacity(obsolete.len() + entries.len());
                for key in obsolete {
                    operations.push(WalOp::Delete { key: Bytes(key) });
                }
                for row in entries {
                    operations.push(
                        put_operation(&row.key, &row.value, row.expires_at, &mut times)?
                            .with_no_evict(row.no_evict),
                    );
                }
                if !operations.is_empty() {
                    self.append(&operations)?;
                }
                Ok(())
            },
            published,
        )?;
        self.healthy()
    }

    pub fn checkpoint(&self) -> io::Result<()> {
        if self.ordinary_wal() && self.ordinary().capturing() {
            self.ordinary().control(true);
            return self.healthy();
        }
        self.checkpoint_after(|| Ok(()))
    }
    pub(super) fn checkpoint_after(&self, cut: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.healthy()?;
        // Queue other checkpoints before they can take any shard from a
        // foreground writer while the previous generation is being removed.
        use std::sync::atomic::Ordering;
        let entered = self.checkpoint_capture.load(Ordering::Acquire);
        let mut completed = self.checkpoint.lock();
        if let Some(previous) = completed.as_ref()
            && self.checkpoint_capture.load(Ordering::Relaxed) != entered
        {
            self.healthy()?;
            let (_, now) = self.times()?;
            if previous.first_expiry.is_none_or(|deadline| now < deadline) {
                return Ok(());
            }
        }
        // Only successful publication and reclamation can qualify this cut.
        let previous = completed.take();
        let mut shareable = None;
        let retired = self.inner.with_locked_tables(|tables| -> io::Result<_> {
            self.healthy()?;
            cut()?;
            let (wall, mono) = self.times()?;
            // All publication guards are held and publish-first has drained its
            // admitted writes. Every persistent change advances this prefix.
            let prefix = self.journal.written_prefix()?;
            if previous.as_ref().is_some_and(|cut| {
                cut.prefix == prefix && cut.first_expiry.is_none_or(|at| mono < at)
            }) {
                shareable = previous;
                return Ok(None);
            }
            let mut count = 0usize;
            let mut first = None;
            let mut last = mono;
            for (id, table) in tables.iter().enumerate() {
                count += table.len();
                table.visit_deadlines(self.inner.shard_deadline_banks(id), |at| {
                    if at <= mono {
                        count -= 1;
                    } else {
                        first = Some(first.map_or(at, |old: Instant| old.min(at)));
                        last = last.max(at);
                    }
                });
            }
            // The wall-clock mapping is monotone, and Postcard's absolute timestamp
            // domain is contiguous. Checking both endpoints rejects overflow or
            // times before UNIX_EPOCH before creation of the replacement journal.
            if let Some(first) = first {
                for at in [first, last] {
                    let stamp = absolute_deadline(Some(at), wall, mono)?;
                    postcard::to_io(&stamp, io::sink()).map_err(codec_error)?;
                }
            }
            let retired = self.journal.checkpoint(&mut |file| {
                use io::Write;
                let mut output = SnapshotFile {
                    file,
                    crc: crc32fast::Hasher::new(),
                    bytes: 0,
                    #[cfg(target_os = "linux")]
                    writeback: Some((0, Instant::now())),
                    error: None,
                    buffer: postcard::to_stdvec(&count).map_err(codec_error)?,
                };
                for table in tables.iter() {
                    table.visit_payloads(|key, value, at, no_evict| {
                        if at.is_none_or(|at| at > mono) {
                            use crate::byte_memory::SnapshotValue;
                            let value = match value {
                                SnapshotValue::Bytes(v) => v,
                                v @ (SnapshotValue::Set(_)
                                | SnapshotValue::Hash(_)
                                | SnapshotValue::Sequence(_)
                                | SnapshotValue::ZSet(_)) => {
                                    // Postcard Put: variant, key, value length and body, deadline and flag.
                                    postcard::to_io(&(0u32, key.len()), &mut output.buffer)
                                        .map_err(codec_error)?;
                                    output.write_all(key)?;
                                    let size = match v {
                                        SnapshotValue::Set(s) => s.canonical_len(),
                                        SnapshotValue::Hash(s) => s.canonical_len(),
                                        SnapshotValue::Sequence(s) => s.canonical_len(),
                                        SnapshotValue::ZSet(s) => s.canonical_len(),
                                        _ => unreachable!(),
                                    };
                                    postcard::to_io(&size, &mut output.buffer)
                                        .map_err(codec_error)?;
                                    match v {
                                        SnapshotValue::Set(s) => s.write_members(&mut output)?,
                                        SnapshotValue::Hash(s) => s.write_fields(&mut output)?,
                                        SnapshotValue::Sequence(s) => {
                                            s.write_sequence(&mut output)?
                                        }
                                        SnapshotValue::ZSet(s) => s.write_zset(&mut output)?,
                                        _ => unreachable!(),
                                    }
                                    postcard::to_io(
                                        &(absolute_deadline(at, wall, mono)?, no_evict),
                                        &mut output.buffer,
                                    )
                                    .map_err(codec_error)?;
                                    if output.buffer.len() >= byte_recovery::WINDOW {
                                        output.flush()?;
                                    }
                                    return Ok(());
                                }
                            };
                            let put = Operation::Put {
                                key: Bytes(key),
                                value: Bytes(value),
                                expires_at: absolute_deadline(at, wall, mono)?,
                                no_evict,
                            };
                            if key.len().max(value.len()) >= byte_recovery::WINDOW {
                                // Leave a window-sized field in its borrowed row.
                                // Only the surrounding Postcard metadata is staged.
                                let mut encoder = postcard::Serializer {
                                    output: postcard::ser_flavors::io::WriteFlavor::new(
                                        &mut output,
                                    ),
                                };
                                put.serialize(&mut encoder).map_err(|error| {
                                    output.error.take().unwrap_or_else(|| codec_error(error))
                                })?;
                            } else {
                                postcard::to_io(&put, &mut output.buffer).map_err(codec_error)?;
                            }
                            if output.buffer.len() >= byte_recovery::WINDOW {
                                output.flush()?;
                            }
                        }
                        Ok(())
                    })?;
                }
                output.flush()?;
                let next = self
                    .checkpoint_capture
                    .load(Ordering::Relaxed)
                    .checked_add(1);
                if (first.is_none() || self.fixed_deadline_mapping())
                    && let Some(next) = next
                {
                    // Carry the earliest expiry to the joining caller. The marker
                    // alone does not order clock samples across threads.
                    self.checkpoint_capture.store(next, Ordering::Release);
                    shareable = Some(CheckpointCut {
                        prefix,
                        first_expiry: first,
                    });
                }
                // The ordinary committer owns the append cursor through
                // rename and directory sync. Release the shards before I/O
                // waits. Extent snapshots retain their original exclusion.
                if self.ordinary_wal() {
                    tables.clear();
                }
                Ok((output.bytes, output.crc.finalize()))
            })?;
            Ok(Some(retired))
        })?;
        if let Some(retired) = retired {
            #[cfg(target_os = "linux")]
            retired.remove()?;
            #[cfg(not(target_os = "linux"))]
            drop(retired);
        }
        *completed = shareable;
        Ok(())
    }
}
struct SnapshotFile<'a> {
    file: &'a mut std::fs::File,
    crc: crc32fast::Hasher,
    bytes: u64,
    #[cfg(target_os = "linux")]
    writeback: Option<(u64, Instant)>,
    error: Option<io::Error>,
    buffer: Vec<u8>,
}

impl SnapshotFile<'_> {
    fn send(&mut self, field: &[u8]) -> io::Result<()> {
        let prefix = self.buffer.len();
        crate::journal::write_pair(self.file, &self.buffer, field)?;
        self.bytes += prefix as u64 + field.len() as u64;
        #[cfg(target_os = "linux")]
        self.request_writeback()?;
        self.crc.update(&self.buffer);
        self.crc.update(field);
        self.buffer.clear();
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn request_writeback(&mut self) -> io::Result<()> {
        use std::os::fd::AsFd;
        let Some((start, previous)) = self.writeback else {
            return Ok(());
        };
        // Payload consumption is a lower bound on the current file offset.
        // Header backpatches and the final partial range use the final fsync.
        const CHUNK: u64 = 4 << 20;
        let end = self.bytes / CHUNK * CHUNK;
        if end > start {
            let before = Instant::now();
            let supported = nazo_linux_io::start_writeback(self.file.as_fd(), start..end)?;
            let after = Instant::now();
            // A full writeback queue can make this advisory request block.
            // Stop if it consumed the time spent generating the preceding range.
            self.writeback =
                (supported && after - before < before - previous).then_some((end, after));
        }
        Ok(())
    }
}

impl io::Write for SnapshotFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() >= byte_recovery::WINDOW {
            if let Err(error) = self.send(bytes) {
                // Postcard flattens I/O errors. Keep the OS error for the caller.
                let kind = error.kind();
                self.error = Some(error);
                return Err(kind.into());
            }
        } else {
            if self.buffer.len() + bytes.len() > byte_recovery::WINDOW {
                self.flush()?;
            }
            self.buffer.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send(&[])
    }
}
