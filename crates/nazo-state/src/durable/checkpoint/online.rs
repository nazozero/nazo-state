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
const BLOCK: usize = 1 << 20;

fn write_frame(mut dst: impl Write, count: usize, body: &[u8]) -> io::Result<()> {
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
    pub(in crate::durable) fn online_checkpoint(&self) -> io::Result<()> {
        let mut cut = self.checkpoint.lock();
        *cut = None;
        let wal = self.ordinary();
        #[cfg(target_os = "linux")]
        if std::env::var_os("NAZO_FIXED_SEAL").is_some_and(|v| v == "1") {
            let (mut plan, input, mut output) = wal.fixed_plan()?;
            let end = self.project(input, plan.begin, plan.origin, &mut output, || {
                wal.seal(&mut plan)
            })?;
            plan.publish(end, output)?;
            return self.healthy();
        }
        let old = wal.compact(|input, begin, origin, file| {
            self.project(input, begin, origin, file, || wal.snapshot_end())
        })?;
        #[cfg(target_os = "linux")]
        crate::route::RetiredJournal::Original(old).remove()?;
        #[cfg(not(target_os = "linux"))]
        drop(old);
        self.healthy()
    }

    fn project(
        &self,
        mut input: std::fs::File,
        begin: u64,
        origin: u64,
        file: &mut std::fs::File,
        seal: impl FnOnce() -> io::Result<(u64, u64)>,
    ) -> io::Result<u64> {
        let (wall, mono) = self.times()?;
        let wal = self.ordinary();
        let mut frame = 0u64;
        let mut out = SnapshotFile::new(None, 0)?;
        out.buffer = Vec::with_capacity(BLOCK);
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
        for shard in 0..self.inner.shard_count() {
            let mut positions = [0; STRIPES];
            for (stripe, pos) in positions.iter_mut().enumerate() {
                out.buffer.clear();
                let mut count = 0;
                self.inner.snapshot_shard(shard, |table| {
                    *pos = wal.snapshot_position().wrapping_sub(origin);
                    table.visit_payloads(|key, value, at, flag| {
                        if self.inner.write_route(key).0 as usize & (STRIPES - 1) != stripe {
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
                write_frame(&mut dst, count, &out.buffer)?;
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
                if out.buffer.capacity() > BLOCK {
                    out.buffer = Vec::with_capacity(BLOCK);
                }
                std::thread::yield_now();
            }
            cuts.push(positions);
        }
        drop((out, spare, ready));
        let (end, through) = seal()?;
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
                        body.extend_from_slice(bytes);
                        count += 1;
                    }
                    Ok(())
                })?;
                r.consume(n);
            } else {
                byte_recovery::visit_input(r, n, crc, &mut window, |op| {
                    if after_cut(op.key()) {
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
        Ok(end)
    }
}
