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
        wall: crate::time::SystemTime,
        mono: Instant,
    ) -> io::Result<()> {
        use crate::byte_memory::SnapshotValue;
        use io::Write;
        let value = match value {
            SnapshotValue::Bytes(v) => v,
            #[cfg(feature = "vector")]
            SnapshotValue::Vector(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "portable WAL export does not support resident vectors",
                ));
            }
            v @ (SnapshotValue::Set(_)
            | SnapshotValue::Hash(_)
            | SnapshotValue::Sequence(_)
            | SnapshotValue::ZSet(_)) => {
                // Postcard Put: variant, key, value length and body, deadline and flag.
                postcard::to_io(&(0u32, key.len()), &mut self.buffer).map_err(codec_error)?;
                self.buffer.write_all(key)?;
                let size = match v {
                    SnapshotValue::Set(s) => s.canonical_len(),
                    SnapshotValue::Hash(s) => s.canonical_len(),
                    SnapshotValue::Sequence(s) => s.canonical_len(),
                    SnapshotValue::ZSet(s) => s.canonical_len(),
                    _ => unreachable!(),
                };
                postcard::to_io(&size, &mut self.buffer).map_err(codec_error)?;
                match v {
                    SnapshotValue::Set(s) => s.write_members(&mut self.buffer)?,
                    SnapshotValue::Hash(s) => s.write_fields(&mut self.buffer)?,
                    SnapshotValue::Sequence(s) => s.write_sequence(&mut self.buffer)?,
                    SnapshotValue::ZSet(s) => s.write_zset(&mut self.buffer)?,
                    _ => unreachable!(),
                }
                postcard::to_io(
                    &(absolute_deadline(at, wall, mono)?, no_evict),
                    &mut self.buffer,
                )
                .map_err(codec_error)?;
                return Ok(());
            }
        };
        let put = Operation::Put {
            key: Bytes(key),
            value: Bytes(value),
            expires_at: absolute_deadline(at, wall, mono)?,
            no_evict,
        };
        postcard::to_io(&put, &mut self.buffer).map_err(codec_error)?;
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
                    out.row(key, value, at, flag, wall, mono)?;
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
