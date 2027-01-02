mod online;
use super::{
    Bytes, Instant, Operation, PersistentStore, WalOp, absolute_deadline, codec_error, io,
    put_operation,
};

pub(super) struct CheckpointCut {
    prefix: u64,
    first_expiry: Option<Instant>,
}
#[cfg(test)]
impl CheckpointCut {
    pub(super) fn new(prefix: u64, first_expiry: Option<Instant>) -> Self {
        Self {
            prefix,
            first_expiry,
        }
    }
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
                let mut times = super::wire::frame_times(|| self.times());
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
        if self.journal.capturing() {
            self.journal.control(true);
            return self.healthy();
        }
        self.online_checkpoint(!SYNC)
    }
}
struct SnapshotFile {
    buffer: Vec<u8>,
}

impl SnapshotFile {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
        }
    }

    fn row(
        &mut self,
        key: &[u8],
        value: crate::byte_memory::SnapshotValue<'_>,
        at: Option<Instant>,
        no_evict: bool,
        (wall, mono): (crate::time::SystemTime, Instant),
        mut before_row: impl FnMut(&mut Vec<u8>, usize),
    ) -> io::Result<()> {
        use crate::byte_memory::SnapshotValue;
        #[cfg(feature = "vector")]
        let value = match value {
            SnapshotValue::Vector(v) if v.inner.needs_logical_checkpoint() => {
                SnapshotValue::Bytes(v.borrow_vector())
            }
            other => other,
        };
        // Postcard Put up to its value body. Resident containers write the
        // body directly without first materializing a contiguous image.
        let mut prefix = |size: usize| {
            before_row(&mut self.buffer, size);
            postcard::to_io(&(0u32, Bytes(key), size), &mut self.buffer).map_err(codec_error)?;
            Ok::<_, io::Error>(())
        };
        match value {
            SnapshotValue::Bytes(value) => {
                before_row(&mut self.buffer, value.len());
                let put = Operation::Put {
                    key: Bytes(key),
                    value: Bytes(value),
                    expires_at: absolute_deadline(at, wall, mono)?,
                    no_evict,
                };
                postcard::to_io(&put, &mut self.buffer).map_err(codec_error)?;
                return Ok(());
            }
            #[cfg(feature = "vector")]
            SnapshotValue::Vector(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "portable WAL export does not support resident vectors",
                ));
            }
            SnapshotValue::Set(s) => {
                prefix(s.canonical_len())?;
                s.write_members(&mut self.buffer)?;
            }
            SnapshotValue::Hash(s) => {
                prefix(s.canonical_len())?;
                s.write_fields(&mut self.buffer)?;
            }
            SnapshotValue::Sequence(s) => {
                prefix(s.canonical_len())?;
                s.write_sequence(&mut self.buffer)?;
            }
            SnapshotValue::ZSet(s) => {
                prefix(s.canonical_len())?;
                s.write_zset(&mut self.buffer)?;
            }
        }
        postcard::to_io(
            &(absolute_deadline(at, wall, mono)?, no_evict),
            &mut self.buffer,
        )
        .map_err(codec_error)?;
        Ok(())
    }
}

impl<const SYNC: bool> PersistentStore<SYNC> {
    /// Stream one ordinary WAL to a fresh destination, including after a multi-file checkpoint.
    /// Exclusive access fixes the cut without an online checkpoint's concurrent tail.
    /// Resident vectors require a native checkpoint. Discard the destination on any error.
    pub fn export_wal(&mut self, mut dst: impl io::Write) -> io::Result<()> {
        self.healthy()?;
        let (wall, mono) = self.times()?;
        dst.write_all(crate::journal::MAGIC)?;
        let mut out = SnapshotFile::with_capacity(online::BLOCK);
        let mut count = 0;
        for shard in 0..self.inner.shard_count() {
            self.inner.snapshot_shard(shard, |table| {
                table.visit_payloads(|key, value, at, flag| {
                    if at.is_some_and(|deadline| deadline <= mono) {
                        return Ok(());
                    }
                    out.row(key, value, at, flag, (wall, mono), |_, _| {})?;
                    count += 1;
                    if out.buffer.len() >= online::BLOCK {
                        online::write_frame(&mut dst, count, &out.buffer)?;
                        out.buffer.clear();
                        count = 0;
                    }
                    Ok(())
                })
            })?;
        }
        online::write_frame(dst, count, &out.buffer)
    }
}
