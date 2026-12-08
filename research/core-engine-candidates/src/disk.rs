//! A transaction occupies one checksum-protected frame. A checkpoint rotates
//! the active WAL at an exact in-memory root cut, then streams those roots.
use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(crate) enum Change<'a> {
    Put(&'a [u8], &'a [u8], u64),
    Delete(&'a [u8]),
    Deadline(&'a [u8], u64),
    Patch(&'a [u8], usize, &'a [u8]),
}

#[cfg(feature = "offset-cut")]
#[path = "offset_disk.rs"]
mod offset;

const META: &[u8; 8] = b"NZCMETA1";
const LOG: &[u8; 8] = b"NZC_LOG1";
#[cfg(not(feature = "offset-cut"))]
const IMAGE: &[u8; 8] = b"NZC_IMG1";
const HEAD: u64 = 36;
const FRAME: u64 = 24;
const BLOCK: usize = 64 << 10;
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn crc(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}
fn u64le(b: &[u8]) -> u64 {
    u64::from_le_bytes(b.try_into().unwrap())
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().unwrap())
}
fn header(kind: &[u8; 8], id: &[u8; 16], generation: u64) -> [u8; HEAD as usize] {
    let mut h = [0; HEAD as usize];
    h[..8].copy_from_slice(kind);
    h[8..24].copy_from_slice(id);
    h[24..32].copy_from_slice(&generation.to_le_bytes());
    let sum = crc(&h[..32]);
    h[32..].copy_from_slice(&sum.to_le_bytes());
    h
}
fn read_header(reader: &mut impl Read, kind: &[u8; 8]) -> io::Result<([u8; 16], u64)> {
    let mut h = [0; HEAD as usize];
    reader.read_exact(&mut h)?;
    if &h[..8] != kind || crc(&h[..32]) != u32le(&h[32..]) {
        return Err(invalid("invalid storage header"));
    }
    let generation = u64le(&h[24..32]);
    if generation == 0 {
        return Err(invalid("zero generation"));
    }
    Ok((h[8..24].try_into().unwrap(), generation))
}
fn var(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn read_var(input: &mut &[u8]) -> io::Result<u64> {
    let mut n = 0;
    for shift in (0..=63).step_by(7) {
        let (&b, rest) = input
            .split_first()
            .ok_or_else(|| invalid("short integer"))?;
        *input = rest;
        if shift == 63 && b > 1 {
            return Err(invalid("integer overflow"));
        }
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(n);
        }
    }
    Err(invalid("invalid integer"))
}
fn field(out: &mut Vec<u8>, bytes: &[u8]) {
    var(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}
fn read_field<'a>(bytes: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let len = usize::try_from(read_var(bytes)?).map_err(|_| invalid("field size overflow"))?;
    let (data, rest) = bytes
        .split_at_checked(len)
        .ok_or_else(|| invalid("short field"))?;
    *bytes = rest;
    Ok(data)
}
fn encode(out: &mut Vec<u8>, change: &Change<'_>) {
    match *change {
        Change::Put(k, v, d) => {
            out.push(if d == 0 { 1 } else { 2 });
            field(out, k);
            field(out, v);
            if d != 0 {
                var(out, d);
            }
        }
        Change::Delete(k) => {
            out.push(3);
            field(out, k);
        }
        Change::Deadline(k, d) => {
            out.push(4);
            field(out, k);
            var(out, d);
        }
        Change::Patch(k, start, v) => {
            out.push(5);
            field(out, k);
            var(out, start as u64);
            field(out, v);
        }
    }
}
fn decode(
    mut bytes: &[u8],
    image: bool,
    apply: &mut impl FnMut(Change<'_>) -> io::Result<()>,
) -> io::Result<()> {
    while let Some((&tag, rest)) = bytes.split_first() {
        bytes = rest;
        let key = read_field(&mut bytes)?;
        let c = match tag {
            1 | 2 => {
                let v = read_field(&mut bytes)?;
                Change::Put(key, v, if tag == 2 { read_var(&mut bytes)? } else { 0 })
            }
            3 if !image => Change::Delete(key),
            4 if !image => Change::Deadline(key, read_var(&mut bytes)?),
            5 if !image => {
                let start = usize::try_from(read_var(&mut bytes)?)
                    .map_err(|_| invalid("patch offset overflow"))?;
                Change::Patch(key, start, read_field(&mut bytes)?)
            }
            _ => return Err(invalid("invalid mutation tag")),
        };
        apply(c)?;
    }
    Ok(())
}
fn frame_header(seq: u64, body: &[u8]) -> [u8; FRAME as usize] {
    let mut h = [0; FRAME as usize];
    h[..8].copy_from_slice(&seq.to_le_bytes());
    h[8..16].copy_from_slice(&(body.len() as u64).to_le_bytes());
    h[16..20].copy_from_slice(&crc(body).to_le_bytes());
    let sum = crc(&h[..20]);
    h[20..].copy_from_slice(&sum.to_le_bytes());
    h
}
fn wal_name(generation: u64) -> String {
    format!("wal-{generation:016x}")
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    offset: u64,
    seq: u64,
    previous: u64,
    previous_header_crc: u32,
}
impl Cursor {
    const START: Self = Self {
        offset: HEAD,
        seq: 0,
        previous: HEAD,
        previous_header_crc: 0,
    };
}

#[cfg(not(feature = "offset-cut"))]
fn replay(
    file: &mut File,
    image: bool,
    active: bool,
    apply: &mut impl FnMut(Change<'_>) -> io::Result<()>,
) -> io::Result<(u64, u64)> {
    let cursor = replay_from(file, image, active, Cursor::START, apply)?;
    Ok((cursor.offset, cursor.seq))
}
fn replay_from(
    file: &mut File,
    image: bool,
    active: bool,
    mut cursor: Cursor,
    apply: &mut impl FnMut(Change<'_>) -> io::Result<()>,
) -> io::Result<Cursor> {
    let end = file.metadata()?.len();
    if cursor.offset > end {
        return Err(invalid("checkpoint cut is outside the WAL"));
    }
    if cursor.offset != HEAD {
        file.seek(SeekFrom::Start(cursor.offset))?;
    }
    let mut reader = BufReader::new(file);
    let mut body = Vec::new();
    while end - cursor.offset >= FRAME {
        let mut h = [0; FRAME as usize];
        reader.read_exact(&mut h)?;
        let checksum = u32le(&h[20..]);
        if crc(&h[..20]) != checksum || u64le(&h[..8]) != cursor.seq {
            return Err(invalid("invalid frame header or sequence"));
        }
        let len = u64le(&h[8..16]);
        if len > end - cursor.offset - FRAME {
            break;
        }
        if len == 0 {
            if cursor.offset + FRAME == end && u32le(&h[16..20]) == crc(&[]) {
                if !active {
                    cursor.offset = end;
                }
                return Ok(cursor);
            }
            return Err(invalid("misplaced end marker"));
        }
        let size = usize::try_from(len).map_err(|_| invalid("frame too large"))?;
        body.try_reserve(size.saturating_sub(body.len()))
            .map_err(io::Error::other)?;
        body.resize(size, 0);
        reader.read_exact(&mut body)?;
        if crc(&body) != u32le(&h[16..20]) {
            return Err(invalid("invalid frame checksum"));
        }
        decode(&body, image, apply)?;
        cursor.previous = cursor.offset;
        cursor.previous_header_crc = checksum;
        cursor.offset += len + FRAME;
        cursor.seq += 1;
    }
    if !active {
        return Err(invalid("incomplete checkpoint or sealed log"));
    }
    Ok(cursor)
}
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}
// The caller provisions the parent. Admission can create the database leaf;
// it fences that one directory entry before acknowledging a write.
fn create_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent_fd = File::open(parent)?;
    match fs::create_dir(dir) {
        Ok(()) => parent_fd.sync_all(),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => parent_fd.sync_all(),
        Err(e) => Err(e),
    }
}
fn install_small(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp = dir.join("transition.tmp");
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(temp, dir.join(name))?;
    sync_dir(dir)
}
fn wal_generation(p: &Path) -> Option<u64> {
    let hex = p.file_name()?.to_str()?.strip_prefix("wal-")?;
    if hex.len() != 16 {
        return None;
    }
    u64::from_str_radix(hex, 16).ok()
}
fn bootstrap(dir: &Path) -> io::Result<([u8; 16], u64)> {
    // An earlier first open may have been interrupted between mkdir and its
    // directory fence. Only the immediate parent could have been created in.
    // A traverse-only parent implies a caller-provisioned leaf: this engine
    // requires a readable parent before it will create the leaf itself.
    if let Some(parent) = dir.parent() {
        match File::open(parent) {
            Ok(parent) => parent.sync_all()?,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
            Err(e) => return Err(e),
        }
    }
    let mut existing = None;
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if let Some(g) = wal_generation(&p) {
            if g != 1 || fs::metadata(&p)?.len() != HEAD {
                return Err(invalid("missing manifest"));
            }
            let (id, n) = read_header(&mut File::open(p)?, LOG)?;
            if n != 1 {
                return Err(invalid("invalid bootstrap log"));
            }
            existing = Some(id);
        }
    }
    if dir.join("image").try_exists()? {
        return Err(invalid("missing manifest for checkpoint"));
    }
    let id = if let Some(id) = existing {
        id
    } else {
        let entropy = RandomState::new();
        let mut id = [0; 16];
        id[..8].copy_from_slice(&entropy.hash_one(0u8).to_le_bytes());
        id[8..].copy_from_slice(&entropy.hash_one(1u8).to_le_bytes());
        install_small(dir, &wal_name(1), &header(LOG, &id, 1))?;
        id
    };
    install_small(dir, "manifest", &header(META, &id, 1))?;
    Ok((id, 1))
}

struct Lease {
    file: File,
    running: AtomicBool,
}
impl Drop for Lease {
    fn drop(&mut self) {
        // A concurrent spawn can momentarily inherit the close-on-exec fd.
        let _ = self.file.unlock();
    }
}
pub(crate) struct Disk {
    dir: PathBuf,
    id: [u8; 16],
    generation: u64,
    seq: u64,
    wal: Arc<File>,
    sync: bool,
    usable: bool,
    scratch: Vec<u8>,
    lease: Arc<Lease>,
    #[cfg(feature = "offset-cut")]
    cursor: Cursor,
}
impl Disk {
    pub(crate) fn open(
        dir: &Path,
        sync: bool,
        mut apply: impl FnMut(Change<'_>) -> io::Result<()>,
    ) -> io::Result<Self> {
        create_dir(dir)?;
        let dir = dir.canonicalize()?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        file.try_lock()?;
        let lease = Arc::new(Lease {
            file,
            running: AtomicBool::new(false),
        });
        let (id, generation) = match File::open(dir.join("manifest")) {
            Ok(mut file) => {
                if file.metadata()?.len() != HEAD {
                    return Err(invalid("invalid manifest size"));
                }
                read_header(&mut file, META)?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => bootstrap(&dir)?,
            Err(e) => return Err(e),
        };
        // A previous rename could have succeeded before its directory fence failed.
        sync_dir(&dir)?;
        #[cfg(not(feature = "offset-cut"))]
        let first = match File::open(dir.join("image")) {
            Ok(mut file) => {
                let (owner, cut) = read_header(&mut file, IMAGE)?;
                if owner != id || cut >= generation {
                    return Err(invalid("checkpoint origin or cut mismatch"));
                }
                replay(&mut file, true, false, &mut apply)?;
                cut + 1
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => 1,
            Err(e) => return Err(e),
        };
        #[cfg(not(feature = "offset-cut"))]
        let cut_cursor = Cursor::START;
        #[cfg(feature = "offset-cut")]
        let (first, cut_cursor) = offset::load_image(&dir, &id, generation, &mut apply)?;
        for n in first..generation {
            let mut file = File::open(dir.join(wal_name(n)))?;
            if read_header(&mut file, LOG)? != (id, n) {
                return Err(invalid("sealed log origin or generation mismatch"));
            }
            let origin = if n == first {
                cut_cursor
            } else {
                Cursor::START
            };
            #[cfg(feature = "offset-cut")]
            offset::verify_anchor(&mut file, origin)?;
            replay_from(&mut file, false, false, origin, &mut apply)?;
        }
        let mut wal = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join(wal_name(generation)))?;
        if read_header(&mut wal, LOG)? != (id, generation) {
            return Err(invalid("active log origin or generation mismatch"));
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if let Some(n) = wal_generation(&entry.path())
                && n > generation
                && (n - generation > 1 || entry.metadata()?.len() > HEAD)
            {
                return Err(invalid("unreferenced WAL beyond prepared generation"));
            }
        }
        let origin = if first == generation {
            cut_cursor
        } else {
            Cursor::START
        };
        #[cfg(feature = "offset-cut")]
        offset::verify_anchor(&mut wal, origin)?;
        let cursor = replay_from(&mut wal, false, true, origin, &mut apply)?;
        let (offset, seq) = (cursor.offset, cursor.seq);
        if offset != wal.metadata()?.len() {
            wal.set_len(offset)?;
            wal.sync_all()?;
        }
        wal.seek(SeekFrom::Start(offset))?;
        if first > 1 {
            reclaim_prefix(&dir, first - 1)?;
        }
        match fs::remove_file(dir.join("image.tmp")) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(Self {
            dir,
            id,
            generation,
            seq,
            wal: Arc::new(wal),
            sync,
            usable: true,
            scratch: Vec::new(),
            lease,
            #[cfg(feature = "offset-cut")]
            cursor,
        })
    }
    pub(crate) fn healthy(&self) -> bool {
        self.usable
    }
    fn check(&self) -> io::Result<()> {
        if self.usable {
            Ok(())
        } else {
            Err(io::Error::other("uncertain disk state; reopen required"))
        }
    }
    pub(crate) fn append(&mut self, changes: &[Change<'_>]) -> io::Result<()> {
        self.append_inner(changes, self.sync)
    }
    #[cfg(feature = "group-sync")]
    pub(crate) fn write_for_group(&mut self, changes: &[Change<'_>]) -> io::Result<Arc<File>> {
        self.append_inner(changes, false)?;
        Ok(Arc::clone(&self.wal))
    }
    #[cfg(all(feature = "group-sync", feature = "offset-cut"))]
    pub(crate) fn current_file(&self) -> Arc<File> {
        Arc::clone(&self.wal)
    }
    fn append_inner(&mut self, changes: &[Change<'_>], sync: bool) -> io::Result<()> {
        self.check()?;
        if changes.is_empty() {
            return Ok(());
        }
        self.scratch.resize(FRAME as usize, 0);
        for c in changes {
            encode(&mut self.scratch, c);
        }
        #[cfg(feature = "offset-cut")]
        self.ensure_segment_room(self.scratch.len() as u64)?;
        let h = frame_header(self.seq, &self.scratch[FRAME as usize..]);
        self.scratch[..FRAME as usize].copy_from_slice(&h);
        self.usable = false;
        self.wal.as_ref().write_all(&self.scratch)?;
        if sync {
            self.wal.sync_data()?;
        }
        self.seq += 1;
        #[cfg(feature = "offset-cut")]
        {
            self.cursor = Cursor {
                previous: self.cursor.offset,
                previous_header_crc: u32le(&h[20..]),
                offset: self.cursor.offset + self.scratch.len() as u64,
                seq: self.seq,
            };
        }
        self.usable = true;
        if self.scratch.capacity() > BLOCK * 4 {
            self.scratch = Vec::new();
        }
        Ok(())
    }
    pub(crate) fn sync(&mut self) -> io::Result<()> {
        self.check()?;
        self.usable = false;
        self.wal.sync_data()?;
        self.usable = true;
        Ok(())
    }
    pub(crate) fn reserve_cut(&self) -> io::Result<Reservation> {
        self.check()?;
        if self.lease.running.swap(true, Ordering::AcqRel) {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "checkpoint already active",
            ));
        }
        Ok(Reservation(
            Cut {
                dir: self.dir.clone(),
                id: self.id,
                generation: self.generation,
                lease: self.lease.clone(),
            },
            #[cfg(all(feature = "preflush-cut", not(feature = "offset-cut")))]
            Arc::clone(&self.wal),
        ))
    }
    #[cfg(not(feature = "offset-cut"))]
    pub(crate) fn rotate_prepared(&mut self, prepared: Prepared) -> io::Result<Cut> {
        self.check()?;
        let Prepared { cut, wal, next } = prepared;
        if !Arc::ptr_eq(&self.lease, &cut.lease) || cut.generation != self.generation {
            return Err(invalid("checkpoint belongs to a different journal"));
        }
        self.activate_next(wal, next)?;
        Ok(cut)
    }
    fn activate_next(&mut self, wal: File, next: u64) -> io::Result<()> {
        self.usable = false;
        self.wal.as_ref().write_all(&frame_header(self.seq, &[]))?;
        self.wal.sync_all()?;
        fs::rename(self.dir.join("manifest.next"), self.dir.join("manifest"))?;
        sync_dir(&self.dir)?;
        self.wal = Arc::new(wal);
        self.generation = next;
        self.seq = 0;
        self.usable = true;
        #[cfg(feature = "offset-cut")]
        {
            self.cursor = Cursor::START;
        }
        Ok(())
    }
    #[cfg(all(test, not(feature = "offset-cut")))]
    fn rotate(&mut self) -> io::Result<Cut> {
        let ready = self.reserve_cut()?.prepare()?;
        self.rotate_prepared(ready)
    }
}
pub(crate) struct Reservation(
    Cut,
    #[cfg(all(feature = "preflush-cut", not(feature = "offset-cut")))] Arc<File>,
);
#[cfg(not(feature = "offset-cut"))]
pub(crate) struct Prepared {
    cut: Cut,
    wal: File,
    next: u64,
}
#[cfg(not(feature = "offset-cut"))]
impl Reservation {
    // Also used by the standalone rotation harness, which exits on any error.
    #[allow(dead_code)]
    pub(crate) fn prepare(self) -> io::Result<Prepared> {
        self.prepare_checked(|| {})
    }

    pub(crate) fn prepare_checked(self, on_wal_error: impl FnOnce()) -> io::Result<Prepared> {
        let cut = self.0;
        let next = cut
            .generation
            .checked_add(1)
            .ok_or_else(|| invalid("log generation exhausted"))?;
        let wal = prepare_files(&cut.dir, &cut.id, next)?;
        // This is outside the journal and shard locks. The later seal still
        // fences any transactions appended after this syscall started.
        #[cfg(feature = "preflush-cut")]
        self.1.sync_data().inspect_err(|_| on_wal_error())?;
        #[cfg(not(feature = "preflush-cut"))]
        let _ = on_wal_error;
        Ok(Prepared { cut, wal, next })
    }
}
fn prepare_files(dir: &Path, id: &[u8; 16], next: u64) -> io::Result<File> {
    let mut wal = File::create(dir.join(wal_name(next)))?;
    wal.write_all(&header(LOG, id, next))?;
    wal.sync_all()?;
    let mut meta = File::create(dir.join("manifest.next"))?;
    meta.write_all(&header(META, id, next))?;
    meta.sync_all()?;
    sync_dir(dir)?;
    Ok(wal)
}
pub(crate) struct ImageSink {
    writer: BufWriter<File>,
    block: Vec<u8>,
    seq: u64,
}
impl ImageSink {
    fn flush_block(&mut self) -> io::Result<()> {
        if self.block.is_empty() {
            return Ok(());
        }
        self.writer
            .write_all(&frame_header(self.seq, &self.block))?;
        self.writer.write_all(&self.block)?;
        self.seq += 1;
        self.block.clear();
        if self.block.capacity() > BLOCK * 4 {
            self.block = Vec::new();
        }
        Ok(())
    }
    pub(crate) fn put(&mut self, key: &[u8], value: &[u8], deadline: u64) -> io::Result<()> {
        encode(&mut self.block, &Change::Put(key, value, deadline));
        if self.block.len() >= BLOCK {
            self.flush_block()?;
        }
        Ok(())
    }
}
pub(crate) struct Cut {
    dir: PathBuf,
    id: [u8; 16],
    generation: u64,
    lease: Arc<Lease>,
}
impl Drop for Cut {
    fn drop(&mut self) {
        self.lease.running.store(false, Ordering::Release);
    }
}
#[cfg(not(feature = "offset-cut"))]
impl Cut {
    pub(crate) fn install(
        self,
        emit: impl FnOnce(&mut ImageSink) -> io::Result<()>,
    ) -> io::Result<()> {
        let hdr = header(IMAGE, &self.id, self.generation);
        install_image(&self.dir, &hdr, emit)?;
        reclaim_prefix(&self.dir, self.generation)
    }
}
fn install_image(
    dir: &Path,
    hdr: &[u8],
    emit: impl FnOnce(&mut ImageSink) -> io::Result<()>,
) -> io::Result<()> {
    let temp = dir.join("image.tmp");
    let mut writer = BufWriter::new(File::create(&temp)?);
    writer.write_all(hdr)?;
    let mut sink = ImageSink {
        writer,
        block: Vec::new(),
        seq: 0,
    };
    emit(&mut sink)?;
    sink.flush_block()?;
    sink.writer.write_all(&frame_header(sink.seq, &[]))?;
    sink.writer.flush()?;
    sink.writer.get_ref().sync_all()?;
    drop(sink);
    fs::rename(temp, dir.join("image"))?;
    sync_dir(dir)
}
fn reclaim_prefix(dir: &Path, cut: u64) -> io::Result<()> {
    let mut removed = false;
    for e in fs::read_dir(dir)? {
        let path = e?.path();
        if wal_generation(&path).is_some_and(|n| n <= cut) {
            fs::remove_file(path)?;
            removed = true;
        }
    }
    if removed {
        sync_dir(dir)?;
    }
    Ok(())
}

#[cfg(all(test, not(feature = "offset-cut")))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Barrier, atomic::AtomicU64};
    type State = BTreeMap<Vec<u8>, (Vec<u8>, u64)>;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "nz-cut-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn open(&self, sync: bool) -> (Disk, State) {
            let mut map = State::new();
            let disk = Disk::open(&self.0, sync, |c| {
                match c {
                    Change::Put(k, v, d) => {
                        map.insert(k.into(), (v.into(), d));
                    }
                    Change::Delete(k) => {
                        map.remove(k);
                    }
                    Change::Deadline(k, d) => {
                        map.get_mut(k).ok_or_else(|| invalid("missing entry"))?.1 = d;
                    }
                    Change::Patch(k, start, data) => {
                        let v = &mut map.get_mut(k).ok_or_else(|| invalid("missing entry"))?.0;
                        let target = v
                            .get_mut(start..)
                            .and_then(|s| s.get_mut(..data.len()))
                            .ok_or_else(|| invalid("patch out of bounds"))?;
                        target.copy_from_slice(data);
                    }
                }
                Ok(())
            })
            .unwrap();
            (disk, map)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn checksum_vectors() {
        assert_eq!(crc(b"123456789"), 0xcbf43926);
    }
    #[test]
    fn rotate_cut_allows_writes_and_recovers_suffix() {
        let dir = Dir::new();
        let (mut db, _) = dir.open(true);
        db.append(&[Change::Put(b"one", b"prefix", 0)]).unwrap();
        let cut = db.rotate().unwrap();
        assert!(matches!(db.rotate(),Err(e) if e.kind()==io::ErrorKind::WouldBlock));
        let b = Barrier::new(2);
        std::thread::scope(|s| {
            let shared = &b;
            let image = s.spawn(move || {
                cut.install(|sink| {
                    shared.wait();
                    shared.wait();
                    sink.put(b"one", b"prefix", 0)
                })
            });
            b.wait();
            db.append(&[
                Change::Deadline(b"one", 1001),
                Change::Patch(b"one", 2, b"__"),
                Change::Put(b"two", b"new", 87654),
            ])
            .unwrap();
            b.wait();
            image.join().unwrap().unwrap();
        });
        db.sync().unwrap();
        drop(db);
        let (mut db, state) = dir.open(false);
        assert_eq!(state[&b"one"[..]], (b"pr__ix".to_vec(), 1001));
        assert_eq!(state[&b"two"[..]], (b"new".to_vec(), 87654));
        db.append(&[Change::Delete(b"one"), Change::Deadline(b"two", 0)])
            .unwrap();
        drop(db);
        let (_, state) = dir.open(false);
        assert_eq!(state.len(), 1);
        assert_eq!(state[&b"two"[..]].1, 0);
    }
    #[test]
    fn abandoned_and_failed_cuts_keep_the_entire_prefix() {
        let dir = Dir::new();
        let (mut db, _) = dir.open(false);
        db.append(&[Change::Put(b"k", b"a", 0)]).unwrap();
        drop(db.rotate().unwrap());
        db.append(&[Change::Put(b"q", b"b", 0)]).unwrap();
        let cut = db.rotate().unwrap();
        db.append(&[Change::Delete(b"k")]).unwrap();
        assert!(
            cut.install(|s| {
                s.put(b"k", b"a", 0)?;
                Err(io::Error::other("interrupted"))
            })
            .is_err()
        );
        db.sync().unwrap();
        drop(db);
        let (mut db, state) = dir.open(true);
        assert_eq!(state.len(), 1);
        assert_eq!(state[&b"q"[..]].0, b"b");
        db.rotate()
            .unwrap()
            .install(|s| s.put(b"q", b"b", 0))
            .unwrap();
        assert_eq!(
            fs::read_dir(&dir.0)
                .unwrap()
                .filter(|p| wal_generation(&p.as_ref().unwrap().path()).is_some())
                .count(),
            1
        );
    }
    #[test]
    fn every_truncated_final_transaction_recovers_only_the_prefix() {
        let dir = Dir::new();
        let (mut db, _) = dir.open(true);
        db.append(&[Change::Put(b"a", b"first", 0)]).unwrap();
        let path = dir.0.join(wal_name(1));
        let prefix = fs::metadata(&path).unwrap().len() as usize;
        db.append(&[Change::Delete(b"a"), Change::Put(b"b", b"second", 0)])
            .unwrap();
        drop(db);
        let all = fs::read(&path).unwrap();
        for n in prefix..all.len() {
            fs::write(&path, &all[..n]).unwrap();
            let (mut db, state) = dir.open(false);
            assert_eq!(state.len(), 1);
            assert!(state.contains_key(&b"a"[..]));
            assert_eq!(fs::metadata(&path).unwrap().len(), prefix as u64);
            db.append(&[Change::Put(b"x", b"", 0)]).unwrap();
            drop(db);
            assert_eq!(dir.open(false).1.len(), 2);
        }
        fs::write(&path, &all).unwrap();
        assert!(dir.open(true).1.contains_key(&b"b"[..]));
        for i in prefix..all.len() {
            let mut altered = all.clone();
            altered[i] ^= 64;
            fs::write(&path, altered).unwrap();
            assert!(Disk::open(&dir.0, false, |_| Ok(())).is_err(), "byte {i}");
        }
    }
    #[test]
    fn rejects_truncated_image_even_at_block_boundary_and_missing_segment() {
        let dir = Dir::new();
        let (mut db, _) = dir.open(true);
        db.rotate()
            .unwrap()
            .install(|s| s.put(b"k", &[42; BLOCK], 1))
            .unwrap();
        drop(db);
        let image = dir.0.join("image");
        let bytes = fs::read(&image).unwrap();
        for n in [
            0,
            1,
            HEAD as usize,
            HEAD as usize + 16,
            bytes.len() - FRAME as usize,
            bytes.len() - 1,
        ] {
            fs::write(&image, &bytes[..n]).unwrap();
            assert!(Disk::open(&dir.0, false, |_| Ok(())).is_err());
        }
        fs::write(&image, &bytes).unwrap();
        fs::remove_file(dir.0.join(wal_name(2))).unwrap();
        assert!(Disk::open(&dir.0, false, |_| Ok(())).is_err());
    }
    #[test]
    fn foreign_wal_rejected_and_leased_cut_holds_exclusive_lock() {
        let a = Dir::new();
        let b = Dir::new();
        let (mut d, _) = a.open(false);
        let cut = d.rotate().unwrap();
        drop(d);
        assert!(Disk::open(&a.0, true, |_| Ok(())).is_err());
        drop(cut);
        let (mut d, _) = b.open(false);
        drop(d.rotate().unwrap());
        drop(d);
        fs::copy(b.0.join(wal_name(2)), a.0.join(wal_name(2))).unwrap();
        assert!(Disk::open(&a.0, true, |_| Ok(())).is_err());
    }
    #[test]
    fn file_write_failure_poisons_and_reopen_recovers() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(false);
        d.append(&[Change::Put(b"a", b"ok", 0)]).unwrap();
        d.wal = Arc::new(File::open(dir.0.join(wal_name(1))).unwrap());
        assert!(d.append(&[Change::Delete(b"a")]).is_err());
        assert!(d.append(&[]).is_err());
        assert!(d.sync().is_err());
        assert!(d.rotate().is_err());
        drop(d);
        assert!(dir.open(false).1.contains_key(&b"a"[..]));
    }
    #[test]
    fn a_published_manifest_requires_the_complete_seal_of_every_prior_log() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(false);
        d.append(&[Change::Put(b"k", b"one", 0)]).unwrap();
        let wal = dir.0.join(wal_name(1));
        let early_boundary = fs::metadata(&wal).unwrap().len();
        d.append(&[Change::Put(b"k", b"two", 0)]).unwrap();
        let final_boundary = fs::metadata(&wal).unwrap().len();
        drop(d.rotate().unwrap());
        drop(d);
        let bytes = fs::read(&wal).unwrap();
        for n in [HEAD, early_boundary, final_boundary, final_boundary + 1] {
            fs::write(&wal, &bytes[..n as usize]).unwrap();
            assert!(Disk::open(&dir.0, false, |_| Ok(())).is_err());
        }
    }
    #[test]
    fn rejects_replaced_manifest_when_newer_wal_contains_acknowledged_data() {
        let dir = Dir::new();
        let (mut d, _) = dir.open(true);
        let p = dir.0.join("manifest");
        let old = fs::read(&p).unwrap();
        drop(d.rotate().unwrap());
        d.append(&[Change::Put(b"later", b"saved", 0)]).unwrap();
        drop(d);
        fs::write(p, old).unwrap();
        assert!(Disk::open(&dir.0, true, |_| Ok(())).is_err());
    }
    #[test]
    fn process_exit_after_ack_between_checkpoint_phases() {
        const ENV: &str = "NAZO_CANDIDATE_CRASH_DIR";
        if let Some(path) = std::env::var_os(ENV) {
            let mut d = Disk::open(Path::new(&path), true, |_| Ok(())).unwrap();
            d.append(&[Change::Put(b"a", b"prefix", 0)]).unwrap();
            let prep = d.reserve_cut().unwrap().prepare().unwrap();
            d.append(&[Change::Put(b"p", b"during prep", 0)]).unwrap();
            let phase = std::env::var("NAZO_CANDIDATE_CRASH_PHASE").unwrap();
            if phase == "prepared" {
                std::process::exit(77);
            }
            if phase == "sealed" {
                d.wal.as_ref().write_all(&frame_header(d.seq, &[])).unwrap();
                d.wal.sync_all().unwrap();
                std::process::exit(77);
            }
            let cut = d.rotate_prepared(prep).unwrap();
            d.append(&[Change::Delete(b"a"), Change::Put(b"b", b"suffix", 300)])
                .unwrap();
            if phase == "rotated" {
                std::process::exit(77);
            }
            cut.install(|s| {
                s.put(b"a", b"prefix", 0)?;
                s.put(b"p", b"during prep", 0)?;
                if phase == "emitting" {
                    s.flush_block()?;
                    s.writer.flush()?;
                    std::process::exit(77);
                }
                Ok(())
            })
            .unwrap();
            std::process::exit(77);
        }
        for phase in ["prepared", "sealed", "rotated", "emitting", "installed"] {
            let dir = Dir::new();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("process_exit_after_ack_between_checkpoint_phases")
                .arg("--nocapture")
                .env(ENV, &dir.0)
                .env("NAZO_CANDIDATE_CRASH_PHASE", phase)
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(77),
                "phase {phase}: {:?}",
                output
            );
            let (mut db, state) = dir.open(true);
            assert_eq!(state.len(), 2, "{phase}");
            assert_eq!(state[&b"p"[..]].0, b"during prep");
            if phase == "prepared" || phase == "sealed" {
                assert_eq!(state[&b"a"[..]].0, b"prefix");
            } else {
                assert_eq!(state[&b"b"[..]], (b"suffix".to_vec(), 300));
            }
            db.append(&[Change::Put(b"x", b"after reopen", 0)]).unwrap();
            drop(db);
            assert_eq!(dir.open(true).1.len(), 3);
        }
    }
    #[cfg(all(feature = "preflush-cut", target_os = "linux"))]
    #[test]
    fn preflush_uncertainty_is_distinct_from_preparing_new_files() {
        let dir = Dir::new();
        let (mut disk, _) = dir.open(false);
        disk.append(&[Change::Put(b"key", b"prefix", 0)]).unwrap();
        let flagged = AtomicBool::new(false);
        let flag = || flagged.store(true, Ordering::Release);

        // Preparation cannot install the next manifest. The live WAL remains
        // valid and the failed attempt releases its generation reservation.
        fs::create_dir(dir.0.join("manifest.next")).unwrap();
        assert!(disk.reserve_cut().unwrap().prepare_checked(flag).is_err());
        assert!(!flagged.load(Ordering::Acquire));
        fs::remove_dir(dir.0.join("manifest.next")).unwrap();

        // A live-file fence failure is reported before any seal or manifest
        // activation, allowing all normal engine entry points to fail closed.
        disk.wal = Arc::new(File::open("/dev/null").unwrap());
        assert!(disk.reserve_cut().unwrap().prepare_checked(flag).is_err());
        assert!(flagged.load(Ordering::Acquire));
        assert_eq!(disk.generation, 1);
        drop(disk);
        assert_eq!(dir.open(true).1[&b"key"[..]].0, b"prefix");
    }
}
