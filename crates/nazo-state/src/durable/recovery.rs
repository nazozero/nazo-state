//! Ordinary WAL replay. A renewal can make an expired predecessor visible again.
//! Remember only currently unresolved live keys. A second pass on the locked
//! inode reconstructs their bodies and field edits when they survive the prefix.
use super::{Operation, byte_recovery, invalid, recovered_deadline};
use crate::ByteStore;
use crate::time::{Instant, SystemTime};
use std::{
    collections::HashMap,
    io::{self, Seek, SeekFrom},
    num::NonZeroUsize,
};

#[cfg(not(target_family = "wasm"))]
use std::fs::File;

type Stamp = Option<super::WireStamp>;
type Op<'a> = Operation<&'a [u8], &'a [u8]>;

struct Pending {
    final_stamp: Stamp,
    // Zero may describe an empty byte string or a logical vector. Validate
    // edits with unknown bounds against the actual body during reconstruction.
    value_len: Option<NonZeroUsize>,
    history: History,
    materialized: bool,
    verify_vector: bool,
    replay_from: u64,
}

// The last required frame and the physical predecessor are needed in disjoint
// passes. Keep one descriptor per unresolved key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum History {
    Through(u64),
    Absent,
    Present(usize, Stamp),
    Vector(Stamp),
}

impl Op<'_> {
    pub(super) fn key(&self) -> &[u8] {
        match self {
            Self::Put { key, .. }
            | Self::Delete { key }
            | Self::Deadline { key, .. }
            | Self::Field { key, .. }
            | Self::TimedField { key, .. }
            | Self::Renew { key, .. }
            | Self::SetDelta { key, .. }
            | Self::HashDelta { key, .. }
            | Self::SequenceDelta { key, .. }
            | Self::ScoreDelta { key, .. }
            | Self::VectorDelta { key, .. }
            | Self::VectorBegin { key, .. }
            | Self::VectorChunk { key, .. }
            | Self::SetMember { key, .. }
            | Self::Suffix { key, .. } => key,
        }
    }
}

// Vector snapshot frames are contiguous. Their assembly belongs to this
// replay, never to ByteStore or the online write path.
pub(super) struct SnapshotReader<'a> {
    pub(super) _dir: Option<&'a std::path::Path>,
    #[cfg(feature = "vector")]
    pub(super) pending: Option<(
        Vec<u8>,
        Option<crate::native::vector::diskann_store::PendingVectorRestore>,
    )>,
}

pub(crate) struct Recovery<'a> {
    table: &'a mut ByteStore,
    snapshot: SnapshotReader<'a>,
    wall: SystemTime,
    mono: Instant,
    window: Vec<u8>,
}

impl<'a> Recovery<'a> {
    pub(crate) fn new(
        table: &'a mut ByteStore,
        dir: Option<&'a std::path::Path>,
        wall: SystemTime,
        mono: Instant,
    ) -> Self {
        Self {
            table,
            snapshot: SnapshotReader {
                _dir: dir,
                #[cfg(feature = "vector")]
                pending: None,
            },
            wall,
            mono,
            window: Vec::new(),
        }
    }

    pub(crate) fn ordinary(
        &mut self,
        #[cfg(not(target_family = "wasm"))] file: &mut File,
        #[cfg(target_family = "wasm")] file: &mut (impl io::Read + Seek),
    ) -> io::Result<Option<u64>> {
        let tail = self.replay_log(file)?;
        #[cfg(feature = "vector")]
        if self.snapshot.pending.is_some() {
            return Err(invalid("incomplete vector snapshot"));
        }
        Ok(tail)
    }

    fn replay_log(
        &mut self,
        #[cfg(not(target_family = "wasm"))] file: &mut File,
        #[cfg(target_family = "wasm")] file: &mut (impl io::Read + Seek),
    ) -> io::Result<Option<u64>> {
        #[cfg(not(target_family = "wasm"))]
        fn log_len(file: &File) -> io::Result<u64> {
            Ok(file.metadata()?.len())
        }
        #[cfg(target_family = "wasm")]
        fn log_len(file: &mut impl Seek) -> io::Result<u64> {
            file.seek(SeekFrom::End(0))
        }
        fn rescan(
            #[cfg(not(target_family = "wasm"))] file: &mut File,
            #[cfg(target_family = "wasm")] file: &mut (impl io::Read + Seek),
            length: u64,
            end: u64,
            window: &mut Vec<u8>,
            mut visit: impl FnMut(Op<'_>, u64) -> io::Result<()>,
        ) -> io::Result<()> {
            file.rewind()?;
            let mut seq = 0;
            let again = crate::journal::scan(file, end, &mut |reader, n, crc, _| {
                byte_recovery::visit_input(reader, n, crc, window, |op| {
                    seq += 1;
                    visit(op, seq)
                })
            })?;
            if again.is_some() || log_len(file)? != length {
                return Err(invalid("ordinary WAL prefix changed during recovery"));
            }
            Ok(())
        }
        let length = log_len(file)?;
        #[cfg(target_family = "wasm")]
        file.rewind()?;
        #[cfg(not(target_family = "wasm"))]
        {
            const MIN_PARALLEL_BYTES: u64 = 16 * 1024 * 1024;
            if length >= MIN_PARALLEL_BYTES && self.table.shard_count() > 1 {
                let workers = std::thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(1)
                    .min(self.table.shard_count())
                    .min(8);
                if workers >= 2 {
                    if let Some(suffix) = self.try_ordinary_parallel(file, length, workers)? {
                        return Ok(suffix);
                    }
                    file.seek(SeekFrom::Start(0))?;
                }
            }
        }
        let mut waiting = HashMap::new();
        let dir = &mut self.snapshot;
        let suffix = crate::journal::scan(file, length, &mut |reader, n, crc, end| {
            byte_recovery::visit_input(reader, n, crc, &mut self.window, |op| {
                first(op, self.table, self.wall, self.mono, dir, &mut waiting, end)
            })
        })?;
        if let Some(rebuild_end) = waiting
            .values()
            .map(|row| match row.history {
                History::Through(end) => end,
                _ => unreachable!("replay has not started"),
            })
            .max()
        {
            // The first pass validated the entire locked file. Every update of
            // an unresolved row marked its complete frame; later frames cannot
            // contribute to the bodies or final deadlines we are reconstructing.
            rescan(file, length, rebuild_end, &mut self.window, |op, seq| {
                if let Some(row) = waiting.get_mut(op.key()) {
                    rebuild(op, row, self.table, (self.wall, self.mono), dir, seq, false)?;
                }
                Ok(())
            })?;
            // A skipped image may be resized or promoted to a vector after
            // a field edit. Both cases need the actual body for replay.
            let mut missing: HashMap<_, _> = waiting
                .iter_mut()
                .filter(|(_, row)| !row.materialized || row.verify_vector)
                .map(|(key, row)| (key.as_slice(), row))
                .collect();
            if !missing.is_empty() {
                rescan(file, length, rebuild_end, &mut self.window, |op, seq| {
                    if let Some(row) = missing.get_mut(op.key())
                        && seq >= row.replay_from
                    {
                        rebuild(op, row, self.table, (self.wall, self.mono), dir, seq, true)?;
                    }
                    Ok(())
                })?;
            }
            for (key, row) in waiting {
                match row.history {
                    History::Present(len, stamp)
                        if row.value_len.is_none_or(|n| len == n.get())
                            && stamp == row.final_stamp => {}
                    History::Vector(stamp) if stamp == row.final_stamp => {}
                    _ => return Err(invalid("renewed value lacks a matching predecessor")),
                }
                if let Some(stamp) = row.final_stamp {
                    let at = recovered_deadline(stamp, self.wall, self.mono)?
                        .ok_or_else(|| invalid("unresolved expired renewal"))?;
                    self.table.restore_deadline(&key, at, self.mono)?;
                }
            }
        }
        Ok(suffix)
    }

    /// On-demand parallel single-WAL replay over bounded 4 MiB slabs.
    /// Reuses `journal::read_magic`, `journal::parse_frame_header`,
    /// `byte_recovery::visit_encoded`, and `ByteStore::restore_parallel_shards`.
    #[cfg(not(target_family = "wasm"))]
    fn try_ordinary_parallel(
        &mut self,
        file: &mut File,
        length: u64,
        workers: usize,
    ) -> io::Result<Option<Option<u64>>> {
        use std::io::Read;
        const SLAB_BYTES: usize = 4 * 1024 * 1024;
        const HDR: usize = crate::journal::FRAME_HEADER_LEN;
        let mut valid_end = crate::journal::read_magic(file, length)?;

        // Lightweight 30-byte header probe BEFORE allocating the 4 MiB slab:
        // avoids wasted 4 MiB reads on Online Checkpoint snapshot frames (> SLAB_BYTES)
        // and large-value streaming WALs (avg op > 512 B, e.g. 4 KiB values).
        if length - valid_end >= HDR as u64 {
            let mut hdr = [0u8; HDR];
            file.read_exact(&mut hdr)?;
            let (first_len, _) = crate::journal::parse_frame_header(&hdr)?;
            if first_len > SLAB_BYTES as u64 || first_len > length - valid_end - HDR as u64 {
                return Ok(None);
            }
            let probe_n = (first_len as usize).min(10);
            let mut probe = [0u8; 10];
            file.read_exact(&mut probe[..probe_n])?;
            if let Ok((count, _)) = postcard::take_from_bytes::<usize>(&probe[..probe_n])
                && first_len > (count.max(1) as u64).saturating_mul(512)
            {
                return Ok(None);
            }
            file.seek(SeekFrom::Start(valid_end))?;
        }

        let nshards = self.table.shard_count();
        let mut slab = Vec::with_capacity(length.min(SLAB_BYTES as u64) as usize);
        let mut carry = 0usize;
        let mut frames: Vec<(usize, usize, u32)> = Vec::new();
        let mut mutated = false;
        let (wall, mono) = (self.wall, self.mono);

        while valid_end < length {
            let file_pos = valid_end + carry as u64;
            let to_read = (length - file_pos).min(SLAB_BYTES.saturating_sub(carry) as u64) as usize;
            if to_read > 0 {
                slab.resize(carry + to_read, 0);
                file.read_exact(&mut slab[carry..carry + to_read])?;
            } else {
                slab.truncate(carry);
            }
            frames.clear();
            let mut off = 0usize;
            let mut truncated = false;
            let mut streamed_oversized = false;
            while off < slab.len() {
                let rem = slab.len() - off;
                if rem < HDR {
                    truncated = valid_end + slab.len() as u64 == length;
                    break;
                }
                let (frame_len, crc) = crate::journal::parse_frame_header(&slab[off..off + HDR])?;
                if frame_len > (rem - HDR) as u64 {
                    let frame_end = valid_end
                        .checked_add((off + HDR) as u64)
                        .and_then(|v| v.checked_add(frame_len));
                    if frame_end.is_none_or(|e| e > length) {
                        truncated = true;
                        break;
                    }
                    if off == 0 {
                        if !mutated {
                            return Ok(None);
                        }
                        // Oversized frame (> SLAB_BYTES): stream via existing bounded
                        // `byte_recovery::visit` instead of growing `slab` to `payload_len`.
                        let frame_end = frame_end.unwrap();
                        let payload_len = usize::try_from(frame_len).map_err(|_| {
                            invalid("journal frame does not fit this address space")
                        })?;
                        file.seek(SeekFrom::Start(valid_end + HDR as u64))?;
                        let mut waiting = HashMap::new();
                        let dir = &mut self.snapshot;
                        byte_recovery::visit(file, payload_len, crc, &mut self.window, |op| {
                            first(op, self.table, wall, mono, dir, &mut waiting, frame_end)
                        })?;
                        if self.window.capacity() > byte_recovery::WINDOW {
                            self.window = Vec::new();
                        }
                        if !waiting.is_empty() {
                            *self.table = ByteStore::new(nshards);
                            return Ok(None);
                        }
                        valid_end = frame_end;
                        carry = 0;
                        slab.clear();
                        streamed_oversized = true;
                        break;
                    }
                    break;
                }
                // The entire payload fits in the current slab.
                let payload_len = frame_len as usize;
                frames.push((off + HDR, payload_len, crc));
                off += HDR + payload_len;
            }
            if streamed_oversized {
                continue;
            }
            if frames.is_empty() {
                return if truncated {
                    Ok(Some((valid_end != length).then_some(valid_end)))
                } else {
                    Ok(None)
                };
            }

            let slab_ref = &slab[..off];
            let table_ref: &ByteStore = self.table;
            let per_worker = frames.len().div_ceil(workers);
            type ShardOp<'s> = crate::byte_memory::ShardRestoreOp<'s>;
            type WorkerBuckets<'s> = Vec<Vec<ShardOp<'s>>>;
            let parsed: Vec<io::Result<Option<WorkerBuckets<'_>>>> = std::thread::scope(|scope| {
                frames
                    .chunks(per_worker)
                    .map(|fchunk| {
                        scope.spawn(move || -> io::Result<Option<WorkerBuckets<'_>>> {
                            let mut buckets: Vec<Vec<ShardOp<'_>>> =
                                (0..nshards).map(|_| Vec::new()).collect();
                            let mut complex = false;
                            for &(pstart, plen, crc) in fchunk {
                                let payload = &slab_ref[pstart..pstart + plen];
                                byte_recovery::visit_encoded(payload, crc, |op, _| {
                                    if complex {
                                        return Ok(());
                                    }
                                    match op {
                                        Operation::Put {
                                            key,
                                            value,
                                            expires_at,
                                            no_evict,
                                        } => {
                                            let (h, sid) = table_ref.write_route(key);
                                            let at = match expires_at {
                                                None => Some(None),
                                                Some(s) => {
                                                    recovered_deadline(s, wall, mono)?.map(Some)
                                                }
                                            };
                                            match at {
                                                Some(dl) => buckets[sid].push((
                                                    h,
                                                    key,
                                                    Some(value),
                                                    dl,
                                                    no_evict,
                                                )),
                                                None => {
                                                    buckets[sid].push((h, key, None, None, false))
                                                }
                                            }
                                        }
                                        Operation::Delete { key } => {
                                            let (h, sid) = table_ref.write_route(key);
                                            buckets[sid].push((h, key, None, None, false));
                                        }
                                        _ => complex = true,
                                    }
                                    Ok(())
                                })?;
                                if complex {
                                    return Ok(None);
                                }
                            }
                            Ok(Some(buckets))
                        })
                    })
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|h| h.join().unwrap())
                    .collect()
            });

            let mut worker_buckets = Vec::with_capacity(parsed.len());
            let mut needs_serial = false;
            for res in parsed {
                match res? {
                    Some(b) => worker_buckets.push(b),
                    None => needs_serial = true,
                }
            }
            if needs_serial {
                if !mutated {
                    return Ok(None);
                }
                file.seek(SeekFrom::Start(valid_end))?;
                let mut waiting = HashMap::new();
                let mut reader = std::io::BufReader::with_capacity(64 * 1024, &mut *file);
                let dir = &mut self.snapshot;
                let tail = crate::journal::scan_frames(
                    &mut reader,
                    valid_end,
                    length,
                    &mut |r, n, c, e| {
                        byte_recovery::visit_input(r, n, c, &mut self.window, |op| {
                            first(op, self.table, wall, mono, dir, &mut waiting, e)
                        })
                    },
                )?;
                if !waiting.is_empty() {
                    *self.table = ByteStore::new(nshards);
                    return Ok(None);
                }
                return Ok(Some(tail));
            }

            self.table.restore_parallel_shards(&worker_buckets, workers);
            mutated = true;
            valid_end += off as u64;
            let leftover = slab.len() - off;
            if leftover > 0 {
                slab.copy_within(off.., 0);
            }
            carry = leftover;
            if truncated {
                break;
            }
        }
        Ok(Some((valid_end != length).then_some(valid_end)))
    }
}

fn first(
    op: Op<'_>,
    table: &mut ByteStore,
    wall: SystemTime,
    mono: Instant,
    dir: &mut SnapshotReader<'_>,
    waiting: &mut HashMap<Vec<u8>, Pending>,
    end: u64,
) -> io::Result<()> {
    if let Operation::Renew {
        key,
        value_len,
        expires_at,
        no_evict,
    } = op
    {
        // The outer option distinguishes a dead row from a permanent one.
        let deadline = match expires_at {
            Some(stamp) => recovered_deadline(stamp, wall, mono)?.map(Some),
            None => Some(None),
        };
        if table.restore_renewal(key, value_len, deadline, mono, no_evict)? {
            return Ok(());
        }
        let value_len = NonZeroUsize::new(value_len);
        if let Some(row) = waiting.get_mut(key) {
            if value_len.is_some() && row.value_len.is_some() && row.value_len != value_len {
                return Err(invalid("renewal length mismatch"));
            }
            if deadline.is_some() {
                row.value_len = value_len;
                row.history = History::Through(end);
                row.final_stamp = expires_at;
            } else {
                waiting.remove(key);
            }
        } else if deadline.is_some() {
            waiting.insert(
                key.to_vec(),
                Pending {
                    final_stamp: expires_at,
                    value_len,
                    history: History::Through(end),
                    materialized: false,
                    verify_vector: false,
                    replay_from: 0,
                },
            );
        }
        return Ok(());
    }
    if waiting.is_empty() {
        return op.replay(table, wall, mono, Some(dir));
    }
    let Some(row) = waiting.get_mut(op.key()) else {
        return op.replay(table, wall, mono, Some(dir));
    };
    row.history = History::Through(end);
    match op {
        #[cfg(feature = "vector")]
        Operation::VectorDelta {
            key, expires_at, ..
        } => {
            // A member edit still depends on the expired base. Replaying just
            // this VADD would lose every other member of the renewed vector.
            if expires_at
                .map(|at| recovered_deadline(at, wall, mono))
                .transpose()?
                == Some(None)
            {
                waiting.remove(key);
            } else {
                row.value_len = None;
                row.final_stamp = expires_at;
            }
            Ok(())
        }
        #[cfg(not(feature = "vector"))]
        Operation::VectorDelta { .. } => op.replay(table, wall, mono, Some(dir)),
        Operation::Put { key, .. }
        | Operation::SetDelta {
            key, prior: None, ..
        }
        | Operation::HashDelta {
            key, prior: None, ..
        }
        | Operation::ScoreDelta {
            key, prior: None, ..
        }
        | Operation::VectorBegin { key, .. }
        | Operation::VectorChunk { key, .. }
        | Operation::Delete { key } => {
            waiting.remove(key);
            op.replay(table, wall, mono, Some(dir))
        }
        Operation::Deadline { key, expires_at } => {
            if recovered_deadline(expires_at, wall, mono)?.is_none() {
                waiting.remove(key);
            } else if row.final_stamp.is_none_or(|old| expires_at <= old) {
                row.final_stamp = Some(expires_at);
            } else {
                return Err(invalid("deadline lacks a matching predecessor"));
            }
            Ok(())
        }
        Operation::Suffix {
            old_len,
            prefix,
            bytes,
            expires_at,
            ..
        } if row.final_stamp == expires_at
            && row.value_len.is_none_or(|n| n.get() == old_len)
            && prefix <= old_len =>
        {
            row.value_len = NonZeroUsize::new(
                prefix
                    .checked_add(bytes.len())
                    .ok_or_else(|| invalid("suffix redo length overflow"))?,
            );
            Ok(())
        }
        Operation::SetDelta {
            prior: Some(before),
            len: after,
            expires_at,
            ..
        }
        | Operation::HashDelta {
            prior: Some(before),
            len: after,
            expires_at,
            ..
        }
        | Operation::SequenceDelta {
            before,
            after,
            expires_at,
            ..
        }
        | Operation::ScoreDelta {
            prior: Some(before),
            len: after,
            expires_at,
            ..
        }
        | Operation::SetMember {
            before,
            after,
            expires_at,
            ..
        } if row.final_stamp == expires_at && row.value_len.is_none_or(|n| n.get() == before) => {
            row.value_len = NonZeroUsize::new(after);
            Ok(())
        }
        Operation::Field { offset, bytes, .. } if row.final_stamp.is_none() => row
            .value_len
            .map_or(Ok(()), |n| check_field(n.get(), offset, bytes.len())),
        Operation::TimedField {
            offset,
            bytes,
            expires_at,
            ..
        } if row.final_stamp == Some(expires_at) => row
            .value_len
            .map_or(Ok(()), |n| check_field(n.get(), offset, bytes.len())),
        _ => Err(invalid("field redo lacks a matching predecessor")),
    }
}

fn check_field(len: usize, offset: usize, width: usize) -> io::Result<()> {
    if offset > len || width > len - offset {
        return Err(invalid("field redo exceeds value"));
    }
    Ok(())
}
impl Pending {
    fn record_base(&mut self, seq: u64, materialized: bool) {
        // A later replacement must not bypass an earlier deferred check.
        if !self.verify_vector {
            self.replay_from = seq;
        }
        self.materialized = materialized;
    }

    // A full container delta starts a new history. Incremental deltas
    // must match the physical predecessor even when it is not materialized.
    fn rebuild_delta(
        &mut self,
        prior: Option<usize>,
        len: usize,
        stamp: Stamp,
        seq: u64,
        mismatch: &'static str,
        apply: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(before) = prior
            && self.history != History::Present(before, stamp)
        {
            return Err(invalid(mismatch));
        }
        let full = prior.is_none();
        if full || self.materialized {
            apply()?;
        }
        if full {
            self.record_base(seq, true);
        }
        self.history = History::Present(len, stamp);
        Ok(())
    }
}

fn rebuild(
    op: Op<'_>,
    row: &mut Pending,
    table: &mut ByteStore,
    (wall, mono): (SystemTime, Instant),
    dir: &mut SnapshotReader<'_>,
    seq: u64,
    force: bool,
) -> io::Result<()> {
    // A fixed-width edit cannot change size. An older generation of a different
    // size can be validated without ever copying its body into the private table.
    match op {
        Operation::Put {
            key,
            value,
            expires_at,
            no_evict,
        } => {
            let len = value.len();
            let keep = force || row.value_len.is_none_or(|n| n.get() == len);
            // A subsequent vector delta may depend on a copied image.
            #[cfg(feature = "vector")]
            let keep = keep || crate::native::vector::diskann_store::is_vector_image(value);
            if keep {
                table.restore(key, Some(value), None, no_evict);
            } else if row.materialized {
                table.restore(key, None, None, false);
            }
            row.record_base(seq, keep);
            row.history = History::Present(len, expires_at);
        }
        Operation::Delete { key } => {
            if row.materialized {
                table.restore(key, None, None, false);
            }
            row.materialized = false;
            row.history = History::Absent;
        }
        Operation::Deadline { expires_at, .. } => {
            let old = match &mut row.history {
                History::Present(_, old) | History::Vector(old) => old,
                _ => return Err(invalid("deadline lacks a predecessor")),
            };
            if old.is_some_and(|t| expires_at > t) {
                return Err(invalid("deadline lacks a matching predecessor"));
            }
            *old = Some(expires_at);
        }
        Operation::Renew {
            key,
            value_len,
            expires_at,
            no_evict,
        } => {
            match &mut row.history {
                History::Present(len, old) => {
                    if *len != value_len {
                        if value_len != 0 || !cfg!(feature = "vector") {
                            return Err(invalid("renewal length mismatch"));
                        }
                        row.verify_vector |= !row.materialized;
                    }
                    *old = expires_at;
                }
                History::Vector(old) => *old = expires_at,
                _ => return Err(invalid("renewal lacks a predecessor")),
            }
            // Check the same predecessor as ordinary replay, but keep the
            // restored row permanent until its final deadline is known.
            if row.materialized
                && !table.restore_renewal(key, value_len, Some(None), mono, no_evict)?
            {
                return Err(invalid("renewal lacks a predecessor"));
            }
        }
        Operation::Suffix {
            key,
            old_len,
            prefix,
            bytes,
            expires_at,
        } => {
            if row.history != History::Present(old_len, expires_at) || prefix > old_len {
                return Err(invalid("suffix redo predecessor mismatch"));
            }
            if row.materialized {
                table.restore_suffix(key, old_len, prefix, bytes, None, mono)?;
            }
            let len = prefix
                .checked_add(bytes.len())
                .ok_or_else(|| invalid("suffix redo length overflow"))?;
            row.history = History::Present(len, expires_at);
        }
        Operation::SetDelta {
            key,
            prior,
            len,
            edits,
            expires_at,
            no_evict,
        } => row.rebuild_delta(
            prior,
            len,
            expires_at,
            seq,
            "set delta predecessor mismatch",
            || super::set_redo::apply_delta(table, key, prior, len, &edits, None, no_evict),
        )?,
        Operation::HashDelta {
            key,
            prior,
            len,
            edits,
            expires_at,
            no_evict,
        } => row.rebuild_delta(
            prior,
            len,
            expires_at,
            seq,
            "hash delta predecessor mismatch",
            || super::hash_redo::apply_delta(table, key, prior, len, &edits, None, no_evict),
        )?,
        Operation::SequenceDelta {
            key,
            before,
            after,
            expires_at,
            log,
            no_evict,
        } => {
            if row.history != History::Present(before, expires_at) {
                return Err(invalid("sequence delta predecessor mismatch"));
            }
            if row.materialized {
                table.restore_sequences(key, before, None, log, after, no_evict)?;
            }
            row.history = History::Present(after, expires_at);
        }
        Operation::ScoreDelta {
            key,
            prior,
            len,
            edits,
            expires_at,
            no_evict,
        } => row.rebuild_delta(
            prior,
            len,
            expires_at,
            seq,
            "score delta predecessor mismatch",
            || super::zset_redo::apply_delta(table, key, prior, len, &edits, None, no_evict),
        )?,
        Operation::VectorDelta { .. }
        | Operation::VectorBegin { .. }
        | Operation::VectorChunk { .. } => {
            // Reuse ordinary replay, postponing expiry until the final
            // renewal, just as for byte rows. A new VADD after natural
            // expiry starts a permanent key without an intervening DEL.
            let mut op = op;
            let stamp = match &mut op {
                Operation::VectorDelta {
                    key,
                    op,
                    expires_at,
                    ..
                } => {
                    if *op == 1
                        && expires_at.is_none()
                        && matches!(
                            row.history,
                            History::Vector(Some(_)) | History::Present(_, Some(_))
                        )
                    {
                        table.restore(key, None, None, false);
                    }
                    expires_at.take()
                }
                Operation::VectorBegin { expires_at, .. } => expires_at.take(),
                Operation::VectorChunk { .. } => match row.history {
                    History::Vector(stamp) => stamp,
                    _ => return Err(invalid("missing vector header")),
                },
                _ => unreachable!(),
            };
            op.replay(table, wall, mono, Some(dir))?;
            row.history = History::Vector(stamp);
            row.materialized = true;
        }
        Operation::SetMember {
            key,
            member,
            add,
            before,
            after,
            expires_at,
        } => {
            if row.history != History::Present(before, expires_at) {
                return Err(invalid("set predecessor mismatch"));
            }
            if row.materialized {
                super::replay_set(table, key, member, add, before, after)?;
            }
            row.history = History::Present(after, expires_at);
        }
        Operation::Field { key, offset, bytes } => {
            rebuild_field(row, key, offset, bytes, None, table, mono)?
        }
        Operation::TimedField {
            key,
            offset,
            bytes,
            expires_at,
        } => rebuild_field(row, key, offset, bytes, Some(expires_at), table, mono)?,
    }
    Ok(())
}
fn rebuild_field(
    row: &mut Pending,
    key: &[u8],
    offset: usize,
    bytes: &[u8],
    stamp: Stamp,
    table: &mut ByteStore,
    mono: Instant,
) -> io::Result<()> {
    match row.history {
        History::Present(len, old) if old == stamp => {
            if !row.materialized {
                return check_field(len, offset, bytes.len());
            }
        }
        History::Vector(old) if old == stamp && row.materialized => {}
        _ => return Err(invalid("field redo lacks a matching predecessor")),
    }
    // Raw edits detach a native container. Its encoded size now belongs
    // to the byte predecessor, including for subsequent renewals.
    let len = table.restore_field(key, offset, bytes, None, mono)?;
    row.history = History::Present(len, stamp);
    Ok(())
}

pub(super) const RENEW_BASE_BYTES: usize = size_of::<(Vec<u8>, Pending)>();

#[cfg(test)]
#[path = "../../tests/unit/durable/recovery.rs"]
mod tests;
