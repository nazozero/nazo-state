//! Experimental multi-file Sync storage. Existing key locks still guard the
//! computation and publication of each full encoded (possibly multikey) transaction.
use parking_lot::{Condvar, Mutex, RwLock};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
const LANES: usize = 4;
pub(crate) const HEAD: usize = 45;
pub(crate) const MAGIC: &[u8; 8] = b"NZHYB257";
const MARK: &str = "state.wal";
const BASE: u32 = 0;
fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
fn u32at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn chain(prev: u32, seq: u64, len: u64, crc: u32) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&prev.to_le_bytes());
    h.update(&seq.to_le_bytes());
    h.update(&len.to_le_bytes());
    h.update(&crc.to_le_bytes());
    h.finalize()
}
fn record(g: u64, seq: u64, len: u64, crc: u32, prev: u32, id: usize) -> [u8; HEAD] {
    let mut b = [0; HEAD];
    b[..8].copy_from_slice(&g.to_le_bytes());
    b[8..16].copy_from_slice(&seq.to_le_bytes());
    b[16..24].copy_from_slice(&len.to_le_bytes());
    b[24..32].copy_from_slice(&(!len).to_le_bytes());
    b[32..36].copy_from_slice(&crc.to_le_bytes());
    b[36..40].copy_from_slice(&prev.to_le_bytes());
    let mut h = crc32fast::Hasher::new_with_initial(id as u32);
    h.update(&b[..40]);
    b[40..44].copy_from_slice(&h.finalize().to_le_bytes());
    b[44] = 0xa5;
    b
}
fn verify(h: &[u8; HEAD], g: u64, id: usize) -> io::Result<()> {
    let mut checksum = crc32fast::Hasher::new_with_initial(id as u32);
    checksum.update(&h[..40]);
    if h[44] != 0xa5
        || u64at(h, 0) != g
        || u64at(h, 8) == 0
        || u64at(h, 24) != !u64at(h, 16)
        || u32at(h, 40) != checksum.finalize()
    {
        return Err(bad(
            "invalid generation, length, sequence or header checksum",
        ));
    }
    Ok(())
}
fn names(p: &Path, g: u64, i: usize) -> (PathBuf, PathBuf) {
    (
        p.join(format!("p256-{g:016x}-{i}.data")),
        p.join(format!("p256-{g:016x}-{i}.proof")),
    )
}
/// Extents grow on demand. The current transaction pays for the unused suffix.
const DATA_CHUNK: u64 = 1 << 20;
const PROOF_CHUNK: u64 = HEAD as u64 * 128;
fn reserve(f: &mut File, needed: u64, chunk: u64, cap: &mut u64) -> io::Result<()> {
    if needed <= *cap {
        return Ok(());
    }
    let target = needed
        .checked_add(chunk - 1)
        .ok_or_else(|| bad("extent overflow"))?
        / chunk
        * chunk;
    let pos = f.stream_position()?;
    f.seek(SeekFrom::Start(needed))?;
    // Fill the same extents in up to 64 KiB per syscall, using one page of zeros.
    static PAGE: [u8; 4096] = [0; 4096];
    let pages = [io::IoSlice::new(&PAGE); 16];
    let mut left = target - needed;
    while left >= PAGE.len() as u64 {
        let count = (left / PAGE.len() as u64).min(pages.len() as u64) as usize;
        match f.write_vectored(&pages[..count]) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => left -= n as u64,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    f.write_all(&PAGE[..left as usize])?;
    // The caller synchronizes both the new value and the reserved suffix.
    f.seek(SeekFrom::Start(pos))?;
    *cap = target;
    Ok(())
}
struct Lane {
    data: File,
    proof: File,
    data_pos: u64,
    proof_pos: u64,
    data_capacity: u64,
    proof_capacity: u64,
}
struct Generation {
    plain: Mutex<File>,
    generation: u64,
    lanes: [Mutex<Lane>; LANES],
}
fn file(p: &Path, new: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(new)
        .open(p)
}
fn open_lane(p: &Path, g: u64, i: usize, new: bool) -> io::Result<Mutex<Lane>> {
    let (d, c) = names(p, g, i);
    let data = file(&d, new)?;
    let proof = file(&c, new)?;
    let (data_capacity, proof_capacity) = if new {
        (0, 0)
    } else {
        (data.metadata()?.len(), proof.metadata()?.len())
    };
    Ok(Mutex::new(Lane {
        data,
        proof,
        data_pos: 0,
        proof_pos: 0,
        data_capacity,
        proof_capacity,
    }))
}
fn lanes(p: &Path, g: u64, new: bool) -> io::Result<Generation> {
    let mut lanes = (0..LANES)
        .map(|i| open_lane(p, g, i, new))
        .collect::<io::Result<Vec<_>>>()?;
    let plain = file(&p.join(format!("p256-{g:016x}.write")), new)?;
    if new {
        // All names exist before the first sync. A filesystem may commit their
        // creation together; each individual inode still has its own barrier.
        for lane in &mut lanes {
            let lane = lane.get_mut();
            lane.data.sync_all()?;
            lane.proof.sync_all()?;
        }
        plain.sync_all()?;
    }
    Ok(Generation {
        plain: Mutex::new(plain),
        generation: g,
        lanes: lanes.try_into().ok().unwrap(),
    })
}
fn prepare_root(
    p: &Path,
    payload: Option<&mut crate::journal::SnapshotPayload<'_>>,
) -> io::Result<Generation> {
    let has_snapshot = payload.is_some();
    let mut x = [0; 8];
    File::open("/dev/urandom")?.read_exact(&mut x)?;
    let g = u64::from_le_bytes(x);
    let write_root = || -> io::Result<()> {
        let mut tmp = File::create(p.join("prefix.tmp"))?;
        tmp.write_all(MAGIC)?;
        tmp.write_all(&x)?;
        // Bind the presence of a snapshot to the durable root, independently of EOF.
        // A checkpoint truncated to the creation-header length must fail closed.
        let generation_check = if has_snapshot { g } else { !g };
        tmp.write_all(&generation_check.to_le_bytes())?;
        if let Some(body) = payload {
            crate::journal::write_snapshot_frame(&mut tmp, body, |len, crc| {
                record(g, 1, len, crc, 0, LANES + 10)
            })?;
        }
        tmp.sync_all()
    };
    let files = if has_snapshot {
        std::thread::scope(|scope| -> io::Result<Generation> {
            let files = std::thread::Builder::new().spawn_scoped(scope, || lanes(p, g, true))?;
            write_root()?;
            files
                .join()
                .map_err(|_| io::Error::other("checkpoint worker panicked"))?
        })?
    } else {
        // Persist the empty creation intent before any named lane can survive a crash.
        write_root()?;
        File::open(p)?.sync_all()?;
        lanes(p, g, true)?
    };
    File::open(p)?.sync_all()?;
    Ok(files)
}

fn publish_root(p: &Path) -> io::Result<()> {
    fs::rename(p.join("prefix.tmp"), p.join(MARK))?;
    File::open(p)?.sync_all()
}
// Called with the exclusive directory lock, only when the published root is absent.
// A successful generation cannot still have its own unpublished creation root:
// rename removes that name before the first handle is returned.
pub(crate) fn discard_unpublished_empty_lanes(p: &Path) -> io::Result<()> {
    let invalid = || bad("missing extent root");
    let mut intent = match File::open(p.join("prefix.tmp")) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(invalid()),
        Err(e) => return Err(e),
    };
    let mut h = [0; 24];
    if intent.metadata()?.len() != 24 {
        return Err(invalid());
    }
    intent.read_exact(&mut h)?;
    let g = u64at(&h, 8);
    if &h[..8] != MAGIC || u64at(&h, 16) != !g {
        return Err(invalid());
    }
    let mut expected = vec![p.join(format!("p256-{g:016x}.write"))];
    for i in 0..LANES {
        let (data, proof) = names(p, g, i);
        expected.extend([data, proof]);
    }
    let mut unpublished = Vec::new();
    for e in fs::read_dir(p)? {
        let e = e?;
        if !e.file_name().to_string_lossy().starts_with("p256-") {
            continue;
        }
        if !expected.contains(&e.path()) || !e.file_type()?.is_file() || e.metadata()?.len() != 0 {
            return Err(invalid());
        }
        unpublished.push(e.path());
    }
    for path in unpublished {
        fs::remove_file(path)?;
    }
    // A new creation intent must not replace this one before the removals are durable.
    File::open(p)?.sync_all()
}
// Proofs in one lane are strictly increasing. Keep one certificate from
// each lane while the data cursors replay their common ticket sequence.
struct ProofReader<'a> {
    reader: BufReader<&'a File>,
    remaining: u64,
    end: u64,
    last: u64,
    current: Option<(u64, u32)>,
}

impl<'a> ProofReader<'a> {
    fn new(file: &'a File, generation: u64, lane: usize) -> io::Result<Self> {
        let length = file.metadata()?.len();
        let mut proof = Self {
            reader: BufReader::with_capacity(length.min(8192) as usize, file),
            remaining: length / HEAD as u64,
            end: 0,
            last: 0,
            current: None,
        };
        proof.advance(generation, lane)?;
        Ok(proof)
    }

    fn advance(&mut self, generation: u64, lane: usize) -> io::Result<()> {
        self.current = None;
        let mut header = [0; HEAD];
        if self.remaining > 0 {
            self.remaining -= 1;
            self.reader.read_exact(&mut header)?;
            if header[HEAD - 1] == 0 {
                // An incomplete proof can be followed only by unsealed slots.
                for _ in 0..self.remaining {
                    self.reader.read_exact(&mut header)?;
                    if header[HEAD - 1] != 0 {
                        return Err(bad("sealed proof after a missing proof"));
                    }
                }
                self.remaining = 0;
                return Ok(());
            }
            verify(&header, generation, lane + LANES + 1)?;
            let ticket = u64at(&header, 8);
            if u64at(&header, 16) != 0 || ticket <= self.last {
                return Err(bad("invalid proof"));
            }
            self.end += HEAD as u64;
            self.last = ticket;
            self.current = Some((ticket, u32at(&header, 32)));
        }
        Ok(())
    }
}

struct LaneReader {
    r: BufReader<File>,
    len: u64,
    pos: u64,
    accepted: u64,
    last: u64,
    h: Option<[u8; HEAD]>,
}
impl LaneReader {
    fn new(f: &File) -> io::Result<Self> {
        let mut f = f.try_clone()?;
        f.rewind()?;
        let len = f.metadata()?.len();
        Ok(Self {
            r: BufReader::with_capacity(len.min(65536) as usize, f),
            len,
            pos: 0,
            accepted: 0,
            last: 0,
            h: None,
        })
    }
    fn next(&mut self, g: u64, i: usize) -> io::Result<()> {
        self.h = None;
        if self.len - self.pos < HEAD as u64 {
            return Ok(());
        }
        let mut h = [0; HEAD];
        self.r.read_exact(&mut h)?;
        if i != LANES && h[HEAD - 1] == 0 {
            return Ok(());
        }
        verify(&h, g, i)?;
        if u64at(&h, 16) > self.len - self.pos - HEAD as u64 {
            return Ok(());
        }
        let seq = u64at(&h, 8);
        if seq <= self.last {
            return Err(bad("out of order in data lane"));
        }
        self.last = seq;
        self.h = Some(h);
        Ok(())
    }
}
fn zeros(f: &File, start: u64, end: u64) -> io::Result<bool> {
    use std::os::unix::fs::FileExt;
    let mut at = start;
    let mut b = [0u8; 32768];
    while at < end {
        let n = (end - at).min(b.len() as u64) as usize;
        f.read_exact_at(&mut b[..n], at)?;
        if b[..n].iter().any(|&x| x != 0) {
            return Ok(false);
        }
        at += n as u64;
    }
    Ok(true)
}
struct Frontier {
    issued: u64,
    issued_digest: u32,
    ready: u64,
    ready_digest: u32,
    stable: u64,
    proof_in_flight: u64,
    pending: BTreeMap<u64, u32>,
    opening_ticket: u64,
}

pub(crate) struct RetiredGeneration<'a> {
    owner: &'a Prefix,
    id: u64,
}

pub(crate) struct Prefix {
    checkpointed_tickets: std::sync::atomic::AtomicU64,
    dir: PathBuf,
    _lock: super::journal::DirectoryLock,
    files: RwLock<Generation>,
    s: Mutex<Frontier>,
    cv: Condvar,
    failed: AtomicBool,
}
impl Prefix {
    pub(crate) fn open_locked(
        p: PathBuf,
        lock: super::journal::DirectoryLock,
        mut frame: impl FnMut(&mut dyn Read, usize, u32) -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut files = match File::open(p.join(MARK)) {
            Ok(mut f) => {
                let mut h = [0; 24];
                f.read_exact(&mut h)?;
                let g = u64at(&h, 8);
                if &h[..8] != MAGIC {
                    return Err(bad("not a prefix256 research directory"));
                }
                let sz = f.metadata()?.len();
                let snapshot = match u64at(&h, 16) {
                    check if check == g && sz > 24 => true,
                    check if check == !g && sz == 24 => false,
                    _ => {
                        return Err(bad(
                            "root length or generation check does not match its kind",
                        ));
                    }
                };
                if snapshot {
                    let mut b = [0; HEAD];
                    f.read_exact(&mut b)?;
                    verify(&b, g, LANES + 10)?;
                    let n = u64at(&b, 16);
                    if (HEAD as u64).checked_add(n) != Some(sz - 24) {
                        return Err(bad("bad snapshot boundary"));
                    }
                    frame(&mut f, n as usize, u32at(&b, 32))?;
                }
                lanes(&p, g, false)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if fs::read_dir(&p)?
                    .filter_map(Result::ok)
                    .any(|e| e.file_name().to_string_lossy().starts_with("p256-"))
                {
                    return Err(bad("root missing with existing lane files"));
                }
                {
                    let files = prepare_root(&p, None)?;
                    publish_root(&p)?;
                    files
                }
            }
            Err(e) => return Err(e),
        };
        let g = files.generation;
        // Every intact proof certifies both existence and identity of its entire prefix.
        let mut proofs = Vec::with_capacity(LANES);
        let mut cursors = Vec::new();
        for (i, slot) in files.lanes.iter_mut().enumerate() {
            let lane = slot.get_mut();
            proofs.push(ProofReader::new(&lane.proof, g, i)?);
            let mut cur = LaneReader::new(&lane.data)?;
            cur.next(g, i)?;
            cursors.push(cur);
        }
        let mut plain = LaneReader::new(&files.plain.lock())?;
        plain.next(g, LANES)?;
        cursors.push(plain);
        let earliest_proof = |proofs: &[ProofReader<'_>]| {
            proofs
                .iter()
                .filter_map(|proof| proof.current.map(|(t, _)| t))
                .min()
        };
        let mut next_proof = earliest_proof(&proofs);
        let mut seq = 0;
        let mut digest = BASE;
        let mut gap = false;
        let mut previous = 0;
        while let Some((i, h)) = cursors
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.h.map(|h| (i, h)))
            .min_by_key(|(_, h)| u64at(h, 8))
        {
            let cur = &mut cursors[i];
            let t = u64at(&h, 8);
            let n = u64at(&h, 16);
            let crc = u32at(&h, 32);
            if t == previous {
                return Err(bad("duplicate data ticket"));
            }
            previous = t;
            gap |= t != seq + 1;
            if !gap {
                if u32at(&h, 36) != digest {
                    return Err(bad("branched transaction history"));
                }
                digest = chain(digest, t, n, crc);
                if next_proof == Some(t) {
                    for (lane, proof) in proofs.iter_mut().enumerate() {
                        if let Some((ticket, expected)) = proof.current
                            && ticket == t
                        {
                            if expected != digest {
                                return Err(bad("proof digest mismatch"));
                            }
                            proof.advance(g, lane)?;
                        }
                    }
                    next_proof = earliest_proof(&proofs);
                }
                frame(&mut cur.r.by_ref().take(n), n as usize, crc)?;
                seq = t;
                cur.accepted = cur.pos + HEAD as u64 + n;
            } else {
                let mut h = crc32fast::Hasher::new();
                let mut buf = [0; 8192];
                let mut remaining = n;
                while remaining > 0 {
                    let m = remaining.min(buf.len() as u64) as usize;
                    cur.r.read_exact(&mut buf[..m])?;
                    h.update(&buf[..m]);
                    remaining -= m as u64;
                }
                if h.finalize() != crc {
                    return Err(bad("corrupt uncommitted suffix"));
                }
            }
            cur.pos += HEAD as u64 + n;
            cur.next(g, i)?;
        }
        if next_proof.is_some() {
            return Err(bad("confirmed prefix is missing data"));
        }
        let mut proof_ends = [0; LANES];
        let mut latest = [0; LANES];
        for (i, proof) in proofs.into_iter().enumerate() {
            proof_ends[i] = proof.end;
            latest[i] = proof.last;
        }
        let proven = latest.into_iter().max().unwrap_or(0);
        // File offsets are shared with cloned readers; reset all of them before reuse.
        for (i, slot) in files.lanes.iter().enumerate() {
            let mut l = slot.lock();
            let pos = cursors[i].accepted;
            let proof = proof_ends[i];
            let mut dc = l.data.metadata()?.len();
            let mut pc = l.proof.metadata()?.len();
            let dirty = dc > pos && !zeros(&l.data, pos, dc)?;
            let dirty_proof = pc > proof && !zeros(&l.proof, proof, pc)?;
            if dirty {
                l.data.set_len(pos)?;
                dc = pos;
            }
            if dirty_proof {
                l.proof.set_len(proof)?;
                pc = proof;
            }
            if dirty || cursors[i].last > proven {
                l.data.sync_data()?;
            }
            if dirty_proof || latest[i] == proven && proven != 0 {
                l.proof.sync_data()?;
            }
            l.data.seek(SeekFrom::Start(pos))?;
            l.proof.seek(SeekFrom::Start(proof))?;
            l.data_pos = pos;
            l.proof_pos = proof;
            l.data_capacity = dc;
            l.proof_capacity = pc;
        }
        {
            let mut f = files.plain.lock();
            let end = cursors[LANES].accepted;
            let shorter = end != f.metadata()?.len();
            if shorter {
                f.set_len(end)?;
            }
            f.seek(SeekFrom::End(0))?;
            if shorter || cursors[LANES].last > proven {
                f.sync_data()?;
            }
        }
        File::open(&p)?.sync_all()?;
        let current = format!("p256-{g:016x}");
        let mut removed = false;
        for item in fs::read_dir(&p)? {
            let item = item?;
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            let Some(tail) = name.strip_prefix("p256-") else {
                continue;
            };
            if !tail.is_ascii()
                || tail.len() < 17
                || !tail[..16].bytes().all(|b| b.is_ascii_hexdigit())
                || name.starts_with(&current)
            {
                continue;
            }
            let suffix = &tail[16..];
            if suffix == ".write"
                || (0..LANES)
                    .any(|i| suffix == format!("-{i}.data") || suffix == format!("-{i}.proof"))
            {
                fs::remove_file(item.path())?;
                removed = true;
            }
        }
        if removed {
            File::open(&p)?.sync_all()?;
        }
        Ok(Self {
            checkpointed_tickets: 0.into(),
            dir: p,
            _lock: lock,
            files: RwLock::new(files),
            s: Mutex::new(Frontier {
                issued: seq,
                issued_digest: digest,
                ready: seq,
                ready_digest: digest,
                stable: proven,
                proof_in_flight: proven,
                pending: BTreeMap::new(),
                opening_ticket: seq,
            }),
            cv: Condvar::new(),
            failed: false.into(),
        })
    }
    fn check(&self) -> io::Result<()> {
        if self.failed() {
            Err(io::Error::other("prefix journal I/O failed"))
        } else {
            Ok(())
        }
    }
    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    pub(crate) fn fence(&self) {
        let _s = self.s.lock();
        self.failed.store(true, Ordering::Release);
        self.cv.notify_all();
    }
    fn poison<T>(&self, e: io::Error) -> io::Result<T> {
        self.fence();
        Err(e)
    }
    /// Native shard locks remain held until a durable certificate covers this ticket.
    pub(crate) fn append_sync(&self, b: &[u8]) -> io::Result<()> {
        let fs = self.files.read();
        let crc = crc32fast::hash(b);
        let len = b.len() as u64;
        let (i, mut lane) = fs
            .lanes
            .iter()
            .enumerate()
            .find_map(|(i, l)| l.try_lock().map(|g| (i, g)))
            .unwrap_or_else(|| (0, fs.lanes[0].lock()));
        let (t, prev, hash) = {
            let mut s = self.s.lock();
            self.check()?;
            let t = s
                .issued
                .checked_add(1)
                .filter(|&v| v < u64::MAX)
                .ok_or_else(|| bad("ticket exhausted"))?;
            let prev = s.issued_digest;
            let hash = chain(prev, t, len, crc);
            s.issued = t;
            s.issued_digest = hash;
            (t, prev, hash)
        };
        let header = record(fs.generation, t, len, crc, prev, i);
        let result = (|| {
            Self::write_data(&mut lane, &header, b)?;
            lane.data.sync_data()?;
            Ok(())
        })();
        if let Err(e) = result {
            return self.poison(e);
        }
        self.confirm(&fs, i, &mut lane, std::iter::once((t, hash)), t)
    }

    fn write_data(lane: &mut Lane, header: &[u8; HEAD], bytes: &[u8]) -> io::Result<()> {
        let end = lane
            .data_pos
            .checked_add(HEAD as u64 + bytes.len() as u64)
            .ok_or_else(|| bad("data extent overflow"))?;
        reserve(&mut lane.data, end, DATA_CHUNK, &mut lane.data_capacity)?;
        let at = lane.data_pos;
        lane.data_pos = end;
        use std::os::unix::fs::FileExt;
        lane.data.write_all_at(bytes, at + HEAD as u64)?;
        lane.data.write_all_at(header, at)?;
        Ok(())
    }

    pub(crate) fn append_group<'a>(
        &self,
        frames: impl Iterator<Item = &'a [u8]>,
    ) -> io::Result<()> {
        let fs = self.files.read();
        let mut records: Vec<_> = frames
            .map(|bytes| (bytes, crc32fast::hash(bytes), 0u32, 0u32))
            .collect();
        debug_assert!(records.len() >= 2);
        let (i, mut lane) = fs
            .lanes
            .iter()
            .enumerate()
            .find_map(|(i, l)| l.try_lock().map(|g| (i, g)))
            .unwrap_or_else(|| (0, fs.lanes[0].lock()));
        let (first, last) = {
            let mut s = self.s.lock();
            self.check()?;
            let last = s
                .issued
                .checked_add(records.len() as u64)
                .filter(|&v| v < u64::MAX)
                .ok_or_else(|| bad("ticket exhausted"))?;
            let first = s.issued + 1;
            let mut prev = s.issued_digest;
            for (t, (bytes, crc, before, after)) in (first..=last).zip(&mut records) {
                *before = prev;
                prev = chain(prev, t, bytes.len() as u64, *crc);
                *after = prev;
            }
            s.issued = last;
            s.issued_digest = prev;
            (first, last)
        };
        let data = (|| {
            for (t, (bytes, crc, prev, _)) in (first..=last).zip(&records) {
                let h = record(fs.generation, t, bytes.len() as u64, *crc, *prev, i);
                Self::write_data(&mut lane, &h, bytes)?;
            }
            lane.data.sync_data()
        })();
        if let Err(e) = data {
            return self.poison(e);
        }
        self.confirm(
            &fs,
            i,
            &mut lane,
            (first..=last).zip(records.iter().map(|x| x.3)),
            last,
        )
    }

    fn confirm(
        &self,
        fs: &Generation,
        i: usize,
        lane: &mut Lane,
        tickets: impl Iterator<Item = (u64, u32)>,
        t: u64,
    ) -> io::Result<()> {
        let mut s = self.s.lock();
        s.pending.extend(tickets);
        loop {
            let next = s.ready + 1;
            let Some(h) = s.pending.remove(&next) else {
                break;
            };
            s.ready = next;
            s.ready_digest = h;
        }
        self.cv.notify_all();
        loop {
            self.check()?;
            if s.stable >= t {
                return Ok(());
            }
            if s.ready >= t && s.ready > s.proof_in_flight {
                let target = s.ready;
                let digest = s.ready_digest;
                s.proof_in_flight = target;
                drop(s);
                let res = Self::prove(lane, fs.generation, i, target, digest);
                if let Err(e) = res {
                    return self.poison(e);
                }
                s = self.s.lock();
                s.stable = s.stable.max(target);
                self.cv.notify_all();
            } else {
                self.cv.wait(&mut s);
            }
        }
    }
    fn prove(l: &mut Lane, g: u64, i: usize, t: u64, h: u32) -> io::Result<()> {
        let end = l
            .proof_pos
            .checked_add(HEAD as u64)
            .ok_or_else(|| bad("proof offset overflow"))?;
        reserve(&mut l.proof, end, PROOF_CHUNK, &mut l.proof_capacity)?;
        l.proof_pos = end;
        let f = &mut l.proof;
        f.write_all(&record(g, t, 0, h, 0, i + LANES + 1))?;
        f.sync_data()
    }
    pub(crate) fn write_plain(&self, mut frame: Vec<u8>) -> io::Result<()> {
        let crc = crc32fast::hash(&frame[HEAD..]);
        let fs = self.files.read();
        let mut f = fs.plain.lock();
        let n = (frame.len() - HEAD) as u64;
        let mut s = self.s.lock();
        self.check()?;
        let t = s
            .issued
            .checked_add(1)
            .filter(|&v| v < u64::MAX)
            .ok_or_else(|| bad("ticket exhausted"))?;
        let hash = chain(s.issued_digest, t, n, crc);
        frame[..HEAD].copy_from_slice(&record(fs.generation, t, n, crc, s.issued_digest, LANES));
        if let Err(e) = f.write_all(&frame) {
            drop(s);
            return self.poison(e);
        }
        s.issued = t;
        s.ready = t;
        s.issued_digest = hash;
        s.ready_digest = hash;
        Ok(())
    }
    pub(crate) fn written(&self) -> io::Result<u64> {
        let s = self.s.lock();
        self.check()?;
        Ok(self.checkpointed_tickets.load(Ordering::Relaxed) + (s.ready - s.opening_ticket))
    }
    pub(crate) fn barrier(&self) -> io::Result<()> {
        let fs = self.files.write();
        let s = self.s.lock();
        self.check()?;
        if s.ready == 0 || s.stable >= s.ready {
            return Ok(());
        }
        let (t, h) = (s.ready, s.ready_digest);
        drop(s);
        let res = (|| {
            fs.plain.lock().sync_data()?;
            Self::prove(&mut fs.lanes[0].lock(), fs.generation, 0, t, h)
        })();
        if let Err(e) = res {
            return self.poison(e);
        }
        let mut s = self.s.lock();
        // Preparation can fail independently of this generation's proof.
        self.check()?;
        s.stable = t;
        s.proof_in_flight = t;
        Ok(())
    }
    pub(crate) fn snapshot(
        &self,
        b: &mut crate::journal::SnapshotPayload<'_>,
    ) -> io::Result<RetiredGeneration<'_>> {
        self.check()?;
        // The shard guards already exclude writers and other checkpoints.
        // Barriers can still sync/prove the currently published generation.
        let ng = match prepare_root(&self.dir, Some(b)) {
            Ok(x) => x,
            Err(e) => return self.poison(e),
        };
        let mut fs = self.files.write();
        self.check()?;
        if let Err(error) = publish_root(&self.dir) {
            return self.poison(error);
        }
        let old = fs.generation;
        *fs = ng;
        let mut s = self.s.lock();
        // Per-handle public tickets must remain monotone across Checkpoints.
        let logical = s.ready - s.opening_ticket;
        *s = Frontier {
            issued: 0,
            issued_digest: 0,
            ready: 0,
            ready_digest: 0,
            stable: 0,
            proof_in_flight: 0,
            pending: BTreeMap::new(),
            opening_ticket: 0,
        };
        self.checkpointed_tickets
            .fetch_add(logical, Ordering::Relaxed);
        Ok(RetiredGeneration {
            owner: self,
            id: old,
        })
    }
}

impl RetiredGeneration<'_> {
    /// The root and its directory are already durable. Only a single retired
    /// generation may be outstanding. Foreground writes use the new generation.
    pub(crate) fn remove(self) -> io::Result<()> {
        let old = self.id;
        let owner = self.owner;
        let res = (|| {
            fs::remove_file(owner.dir.join(format!("p256-{old:016x}.write")))?;
            for i in 0..LANES {
                let (d, p) = names(&owner.dir, old, i);
                fs::remove_file(d)?;
                fs::remove_file(p)?;
            }
            File::open(&owner.dir)?.sync_all()
        })();
        if let Err(e) = res {
            return owner.poison(e);
        }
        Ok(())
    }
}

// A successful extent frame can precede a non-I/O admission error. Fencing
// the handle protects against proceeding with a private/public state split.
#[cfg(test)]
#[test]
fn partial_ordered_write_fences_on_ticket_exhaustion() {
    let dir = std::env::temp_dir().join(format!(
        "nazo-prefix-ordered-overflow-{}",
        std::process::id()
    ));
    let (path, lock) = crate::journal::lock_directory(&dir).unwrap();
    let prefix = Prefix::open_locked(path, lock, |_, _, _| Ok(())).unwrap();
    prefix.s.lock().issued = u64::MAX - 2;
    let committer = crate::route::Committer::<false>::Parallel(Box::new(prefix));
    assert!(
        committer
            .append_ordered(vec![vec![0; HEAD + 1]; 2])
            .is_err()
    );
    assert!(committer.is_failed());
    drop(committer);
    std::fs::remove_dir_all(dir).unwrap();
}
