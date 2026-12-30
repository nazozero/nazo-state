//! A read guard excludes publication for one stripe at a time. The position
//! sampled under it includes exactly the mutations represented by its rows.
//! Close the skew between shards by projecting the intervening WAL onto
//! lagging shards. The replacement is invisible until the entire cut is synced.
use super::SnapshotFile;
use crate::{
    durable::{PersistentStore, byte_recovery, codec_error, invalid},
    journal,
};
use std::io::{self, BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};

// Stable across resizes and changes of storage class. Never carry a
// physical bucket or a reference between read guards.
const STRIPES: usize = 2;
// Split only between complete Put records. Keep two ordinary blocks
// between guards; an oversized row never sets the next stripe's budget.
pub(super) const BLOCK: usize = 1 << 20;

pub(super) fn write_frame(mut dst: impl Write, count: usize, body: &[u8]) -> io::Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mut bytes = [0; 10];
    let prefix = postcard::to_slice(&count, &mut bytes).map_err(codec_error)?;
    let mut sum = crc32fast::Hasher::new();
    sum.update(prefix);
    sum.update(body);
    dst.write_all(&journal::frame_header_from_parts(
        (prefix.len() + body.len()) as u64,
        sum.finalize(),
    ))?;
    dst.write_all(prefix)?;
    dst.write_all(body)
}

impl<const SYNC: bool> PersistentStore<SYNC> {
    #[cold]
    #[inline(never)]
    pub(in crate::durable) fn online_checkpoint(&self, serialize_publish: bool) -> io::Result<()> {
        self.online_checkpoint_with_cut(serialize_publish, || Ok(()))
    }

    #[cold]
    #[inline(never)]
    pub(in crate::durable) fn online_checkpoint_with_cut(
        &self,
        serialize_publish: bool,
        cut: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let mut completed = self.checkpoint.lock();
        self.healthy()?;
        cut()?;
        let wal = &self.journal;
        let (_, mono) = self.times()?;
        let prefix = wal.written_prefix()?;
        if completed.as_ref().is_some_and(|prev| {
            prev.prefix == prefix && prev.first_expiry.is_none_or(|at| mono < at)
        }) {
            return Ok(());
        }
        *completed = None;
        let result = (|| -> io::Result<()> {
            let (mut plan, input, mut output) = wal.fixed_plan()?;
            let plan_dir = plan.dir().join(".nazo-fixed");
            let snapshot_id = plan.snapshot_id();
            let (end, sealed_ticket, first_expiry) = self.project(
                input,
                plan.begin,
                plan.origin,
                &plan_dir,
                snapshot_id,
                &mut output,
                || wal.seal(&mut plan),
            )?;
            // Embedded WriteStore checkpoints serialize snapshot publication
            // against in-flight WrittenPrefix::sync() barriers so an EIO
            // during publish fences them before returning. Background TCP
            // checkpoints (everysec/NZSYNC) and SYNC stores skip this gate so
            // snapshot fsync never stalls periodic sync or foreground ACKs.
            let retired = {
                let _publish_gate = serialize_publish.then(|| wal.lock_sync_gate());
                match plan.publish(end, output) {
                    Ok(retired) => retired,
                    Err(error) => {
                        if !matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::InvalidData
                        ) {
                            wal.fence();
                        }
                        return Err(error);
                    }
                }
            };
            retired.retire();
            if first_expiry.is_none() || self.fixed_deadline_mapping() {
                *completed = Some(super::CheckpointCut {
                    prefix: sealed_ticket,
                    first_expiry,
                });
            }
            self.healthy()
        })();
        if let Err(error) = &result
            && !matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::InvalidData
            )
        {
            wal.fence();
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::durable) fn project(
        &self,
        mut input: std::fs::File,
        begin: u64,
        origin: u64,
        dir: &std::path::Path,
        snapshot_id: u64,
        file: &mut std::fs::File,
        seal: impl FnOnce() -> io::Result<(u64, u64, u64)>,
    ) -> io::Result<(u64, u64, Option<crate::time::Instant>)> {
        #[cfg(not(feature = "vector"))]
        let _ = (dir, snapshot_id);
        let (wall, mono) = self.times()?;
        let wal = &self.journal;
        let mut frame = 0u64;
        let mut first_expiry: Option<crate::time::Instant> = None;
        let mut out = SnapshotFile::with_capacity(BLOCK);
        let mut ready = Vec::new();
        let mut spare = None;
        let mut dst = BufWriter::with_capacity(128 * 1024, file);
        #[cfg(target_os = "linux")]
        let mut writeback = std::env::var_os("NAZO_CHECKPOINT_SYNC_RANGE_MIB")
            .is_some_and(|v| v == "4")
            .then_some(0u64);
        input.seek(SeekFrom::Start(begin))?;
        let mut reader = BufReader::with_capacity(128 * 1024, &mut input);
        let mut window = Vec::new();
        let mut body = Vec::new();
        let mut cuts = Vec::with_capacity(self.inner.shard_count());
        out.buffer.clear();
        let mut count = 0usize;
        #[cfg(feature = "vector")]
        type DeferredVector = (
            Vec<u8>,
            std::sync::Arc<crate::native::vector::diskann_store::NativeVector>,
            Option<std::time::Instant>,
            bool,
        );
        #[cfg(feature = "vector")]
        let mut deferred_vectors: Vec<DeferredVector> = Vec::new();
        for shard in 0..self.inner.shard_count() {
            let mut positions = [0; STRIPES];
            for (stripe, pos) in positions.iter_mut().enumerate() {
                self.inner.snapshot_shard(shard, |table| {
                    *pos = wal.snapshot_position().wrapping_sub(origin);
                    table.visit_payloads(|key, value, at, flag| {
                        if self.inner.write_route(key).0 as usize & (STRIPES - 1) != stripe {
                            return Ok(());
                        }
                        if let Some(deadline) = at {
                            if deadline <= mono {
                                return Ok(());
                            }
                            first_expiry =
                                Some(first_expiry.map_or(deadline, |old| old.min(deadline)));
                        }
                        #[cfg(feature = "vector")]
                        if let crate::byte_memory::SnapshotValue::Vector(nv) = value {
                            // Clone only the Arc handle under the shard read lock; stream
                            // logical chunks + .nzgr sidecar outside the lock.
                            // Wait for shared-guard writers that published before the WAL cut.
                            drop(nv.writers());
                            deferred_vectors.push((key.to_vec(), nv.clone(), at, flag));
                            return Ok(());
                        }
                        let value_len = match &value {
                            crate::byte_memory::SnapshotValue::Bytes(v) => v.len(),
                            _ => 0,
                        };
                        // Variant, two lengths, optional deadline and protection flag.
                        let need = key.len() + value_len + 48;
                        if count != 0 && out.buffer.len() + need > BLOCK {
                            let next = spare.take().unwrap_or_else(|| Vec::with_capacity(BLOCK));
                            ready.push((count, std::mem::replace(&mut out.buffer, next)));
                            count = 0;
                        }
                        out.row(key, value, at, flag, wall, mono)?;
                        count += 1;
                        Ok(())
                    })
                })?;
                for (rows, mut bytes) in ready.drain(..) {
                    write_frame(&mut dst, rows, &bytes)?;
                    if bytes.capacity() <= BLOCK && spare.is_none() {
                        bytes.clear();
                        spare = Some(bytes);
                    }
                }
                if count != 0 && out.buffer.len() >= BLOCK {
                    write_frame(&mut dst, count, &out.buffer)?;
                    out.buffer.clear();
                    count = 0;
                    if out.buffer.capacity() > BLOCK {
                        out.buffer = Vec::with_capacity(BLOCK);
                    }
                }
                // Outside the shard guard. Only hint complete ranges already
                // passed to the file, leaving the BufWriter and final fsync alone.
                #[cfg(target_os = "linux")]
                if let Some(mut start) = writeback {
                    use std::os::fd::AsFd;
                    const CHUNK: u64 = 4 << 20;
                    let written = dst.get_mut().stream_position()?;
                    while written - start >= CHUNK {
                        let end = start + CHUNK;
                        if !nazo_linux_io::start_writeback(dst.get_ref().as_fd(), start..end)? {
                            writeback = None;
                            break;
                        }
                        start = end;
                        writeback = Some(end);
                    }
                }
                std::thread::yield_now();
            }
            cuts.push(positions);
        }
        write_frame(&mut dst, count, &out.buffer)?;
        #[cfg(feature = "vector")]
        for (vkey, nv, at, flag) in deferred_vectors {
            let mut sv_bytes = Vec::with_capacity(nv.dim * 4);
            for &x in nv.start_vec() {
                sv_bytes.extend_from_slice(&x.to_le_bytes());
            }
            let begin_op = super::Operation::VectorBegin {
                key: super::Bytes(&vkey),
                dim: nv.dim as u32,
                input_dim: nv.input_dim as u32,
                m: nv.m as u32,
                ef: nv.ef as u32,
                enc: nv.enc as u8,
                start_vec: super::Bytes(&sv_bytes),
                projection: super::Bytes(nv.projection.as_deref().unwrap_or_default()),
                expires_at: super::absolute_deadline(at, wall, mono)?,
                no_evict: flag,
            };
            let mut op_buf = Vec::new();
            postcard::to_io(&begin_op, &mut op_buf).map_err(codec_error)?;
            write_frame(&mut dst, 1, &op_buf)?;
            nv.stream_checkpoint_chunks(&vkey, dir, snapshot_id, |kind, data| {
                let chunk_op: super::Operation<_, _, crate::durable::WireStamp> =
                    super::Operation::VectorChunk {
                        key: super::Bytes(&vkey),
                        kind,
                        data: super::Bytes(data),
                    };
                op_buf.clear();
                postcard::to_io(&chunk_op, &mut op_buf).map_err(codec_error)?;
                write_frame(&mut dst, 1, &op_buf)
            })?;
        }
        drop((out, spare, ready));
        let (end, through, sealed_ticket) = seal()?;
        let through = through.wrapping_sub(origin);
        let torn = journal::scan_frames(&mut reader, begin, end, &mut |r, n, crc, _| {
            frame += 1;
            body.clear();
            let mut count = 0;
            let after_cut = |key: &[u8]| {
                let (hash, shard) = self.inner.write_route(key);
                frame > cuts[shard][hash as usize & (STRIPES - 1)]
            };
            if n <= r.buffer().len() {
                byte_recovery::visit_encoded(&r.buffer()[..n], crc, |op, bytes| {
                    if after_cut(op.key()) {
                        if let Some(stamp) = op.expires_at() {
                            let deadline = crate::durable::recovered_deadline(stamp, wall, mono)?
                                .unwrap_or(mono);
                            first_expiry =
                                Some(first_expiry.map_or(deadline, |old| old.min(deadline)));
                        }
                        body.extend_from_slice(bytes);
                        count += 1;
                    }
                    Ok(())
                })?;
                r.consume(n);
            } else {
                byte_recovery::visit_input(r, n, crc, &mut window, |op| {
                    if after_cut(op.key()) {
                        if let Some(stamp) = op.expires_at() {
                            let deadline = crate::durable::recovered_deadline(stamp, wall, mono)?
                                .unwrap_or(mono);
                            first_expiry =
                                Some(first_expiry.map_or(deadline, |old| old.min(deadline)));
                        }
                        postcard::to_io(&op, &mut body).map_err(codec_error)?;
                        count += 1;
                    }
                    Ok(())
                })?;
            }
            write_frame(&mut dst, count, &body)
        })?;
        if torn.is_some() || frame != through || cuts.iter().flatten().any(|p| *p > through) {
            return Err(invalid("checkpoint WAL frame boundary mismatch"));
        }
        dst.flush()?;
        Ok((end, sealed_ticket, first_expiry))
    }
}
