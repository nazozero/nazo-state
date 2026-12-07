//! A single I/O owner's files. The manifest is the sole generation selector.
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[path = "seal.rs"]
mod seal;
pub(crate) use seal::{Branch, SEAL_LEN, Seal};
use seal::{WriterSeal, file_hash};
use sha2::{Digest, Sha256};

pub const MAX_RECORD_BYTES: usize = 64 * 1024 * 1024;
const HEADER: usize = 36;
const MANIFEST_LEN: usize = 52;
const WAL_FIELDS: usize = 17;
const WAL_MAGIC: &[u8; 8] = b"NZSWAL01";
const SNAP_MAGIC: &[u8; 8] = b"NZSSNP01";
const MAN_MAGIC: &[u8; 8] = b"NZSMAN01";
const BUFFER: usize = 64 * 1024;
const FILES: &[&str] = &[
    ".lock",
    "init.pending",
    "manifest",
    "manifest.next",
    "snapshot.0",
    "snapshot.1",
    "wal.0",
    "wal.1",
];

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

const fn crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut x = i as u32;
        let mut bit = 0;
        while bit < 8 {
            x = (x >> 1) ^ (0x82f6_3b78 & 0u32.wrapping_sub(x & 1));
            bit += 1;
        }
        t[0][i] = x;
        i += 1;
    }
    let mut slice = 1;
    while slice < 8 {
        let mut i = 0;
        while i < 256 {
            let x = t[slice - 1][i];
            t[slice][i] = t[0][(x & 255) as usize] ^ (x >> 8);
            i += 1;
        }
        slice += 1;
    }
    t
}
const CRC: [[u32; 256]; 8] = crc_tables();

fn portable_crc(mut state: u32, bytes: &[u8]) -> u32 {
    let (chunks, tail) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let n = u64::from_le_bytes(*chunk) ^ state as u64;
        state = CRC[7][n as u8 as usize]
            ^ CRC[6][(n >> 8) as u8 as usize]
            ^ CRC[5][(n >> 16) as u8 as usize]
            ^ CRC[4][(n >> 24) as u8 as usize]
            ^ CRC[3][(n >> 32) as u8 as usize]
            ^ CRC[2][(n >> 40) as u8 as usize]
            ^ CRC[1][(n >> 48) as u8 as usize]
            ^ CRC[0][(n >> 56) as u8 as usize];
    }
    for &byte in tail {
        state = CRC[0][(state as u8 ^ byte) as usize] ^ (state >> 8);
    }
    state
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.2")]
fn hardware_crc(mut state: u32, bytes: &[u8]) -> u32 {
    use std::arch::x86_64::{_mm_crc32_u8, _mm_crc32_u64};
    let (chunks, tail) = bytes.as_chunks::<8>();
    for chunk in chunks {
        state = _mm_crc32_u64(state as u64, u64::from_le_bytes(*chunk)) as u32;
    }
    for &byte in tail {
        state = _mm_crc32_u8(state, byte);
    }
    state
}

pub(super) fn crc(state: u32, bytes: &[u8]) -> u32 {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("sse4.2") {
        // SAFETY: this is the only target-feature requirement of hardware_crc.
        return unsafe { hardware_crc(state, bytes) };
    }
    portable_crc(state, bytes)
}

fn u32_at(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(b[offset..offset + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(b[offset..offset + 8].try_into().unwrap())
}

#[derive(Clone, Copy)]
struct Identity {
    id: u32,
    shards: u32,
    generation: u64,
    cut: u64,
}
impl Identity {
    fn prefix(self, magic: &[u8; 8]) -> [u8; 32] {
        let mut buf = [0; 32];
        buf[..8].copy_from_slice(magic);
        buf[8..12].copy_from_slice(&self.id.to_le_bytes());
        buf[12..16].copy_from_slice(&self.shards.to_le_bytes());
        buf[16..24].copy_from_slice(&self.generation.to_le_bytes());
        buf[24..32].copy_from_slice(&self.cut.to_le_bytes());
        buf
    }
    fn header(self, magic: &[u8; 8]) -> [u8; HEADER] {
        let mut buf = [0; HEADER];
        buf[..32].copy_from_slice(&self.prefix(magic));
        let sum = !crc(!0, &buf[..32]);
        buf[32..].copy_from_slice(&sum.to_le_bytes());
        buf
    }
    fn name(self, prefix: &str) -> String {
        format!("{prefix}.{}", self.generation & 1)
    }
}

#[derive(Clone, Copy)]
struct Manifest {
    identity: Identity,
    wal: bool,
    snapshot_len: u64,
    snapshot_crc: u32,
}
impl Manifest {
    fn encode(self) -> [u8; MANIFEST_LEN] {
        let mut buf = [0; MANIFEST_LEN];
        buf[..32].copy_from_slice(&self.identity.prefix(MAN_MAGIC));
        buf[32..40].copy_from_slice(&self.snapshot_len.to_le_bytes());
        buf[40..44].copy_from_slice(&self.snapshot_crc.to_le_bytes());
        buf[44..48].copy_from_slice(&u32::from(self.wal).to_le_bytes());
        let sum = !crc(!0, &buf[..48]);
        buf[48..].copy_from_slice(&sum.to_le_bytes());
        buf
    }

    fn read(path: &Path, id: u32, shards: u32, wal: bool) -> io::Result<Self> {
        let mut file = File::open(path.join("manifest"))?;
        let mut buf = [0; MANIFEST_LEN];
        if file.metadata()?.len() != MANIFEST_LEN as u64 {
            return Err(invalid("invalid manifest length"));
        }
        file.read_exact(&mut buf)?;
        if &buf[..8] != MAN_MAGIC || u32_at(&buf, 48) != !crc(!0, &buf[..48]) {
            return Err(invalid("invalid manifest magic or CRC32C"));
        }
        if u32_at(&buf, 8) != id || u32_at(&buf, 12) != shards || u32_at(&buf, 44) != u32::from(wal)
        {
            return Err(invalid(
                "shard id, partition count or persistence mode mismatch",
            ));
        }
        Ok(Self {
            identity: Identity {
                id,
                shards,
                generation: u64_at(&buf, 16),
                cut: u64_at(&buf, 24),
            },
            snapshot_len: u64_at(&buf, 32),
            snapshot_crc: u32_at(&buf, 40),
            wal,
        })
    }
}

fn remove_if_present(path: PathBuf) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

fn install(dir: &Path, directory: &File, root: Manifest, sync_generation: bool) -> io::Result<()> {
    let temp = dir.join("manifest.next");
    let mut file = File::create(&temp)?;
    file.write_all(&root.encode())?;
    if sync_generation {
        file.sync_all()?;
        directory.sync_all()?; // both new generation names precede their durable selector
    }
    #[cfg(test)]
    pause_publication(root.identity.generation, "before-rename");
    fs::rename(temp, dir.join("manifest"))?;
    #[cfg(test)]
    pause_publication(root.identity.generation, "after-rename");
    if sync_generation {
        directory.sync_all()?;
    }
    Ok(())
}

fn create_wal(dir: &Path, ident: Identity, sync_generation: bool) -> io::Result<BufWriter<File>> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(dir.join(ident.name("wal")))?;
    file.write_all(&ident.header(WAL_MAGIC))?;
    if sync_generation {
        file.sync_all()?;
    }
    Ok(BufWriter::with_capacity(BUFFER, file))
}

fn lengths(key: &[u8], value: &[u8]) -> io::Result<()> {
    if key
        .len()
        .checked_add(value.len())
        .is_none_or(|n| n > MAX_RECORD_BYTES)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "key and value exceed the frame limit",
        ));
    }
    Ok(())
}

type Emit<'a> = dyn FnMut(&[u8], &[u8]) -> io::Result<()> + 'a;

fn snapshot(
    dir: &Path,
    ident: Identity,
    wal: bool,
    sync_generation: bool,
    mut hash: Option<&mut Sha256>,
    stream: impl FnOnce(&mut Emit<'_>) -> io::Result<()>,
) -> io::Result<Manifest> {
    let mut out = BufWriter::with_capacity(BUFFER, File::create(dir.join(ident.name("snapshot")))?);
    let header = ident.header(SNAP_MAGIC);
    out.write_all(&header)?;
    if let Some(h) = hash.as_mut() {
        h.update(header);
    }
    let mut length = HEADER as u64;
    let mut checksum = crc(!0, &header);
    stream(&mut |key, value| {
        lengths(key, value)?;
        let mut sizes = [0; 8];
        sizes[..4].copy_from_slice(&(key.len() as u32).to_le_bytes());
        sizes[4..].copy_from_slice(&(value.len() as u32).to_le_bytes());
        length = length
            .checked_add(8 + key.len() as u64 + value.len() as u64)
            .ok_or_else(|| invalid("snapshot length overflow"))?;
        for bytes in [&sizes[..], key, value] {
            out.write_all(bytes)?;
            if let Some(h) = hash.as_mut() {
                h.update(bytes);
            }
            checksum = crc(checksum, bytes);
        }
        Ok(())
    })?;
    out.flush()?;
    if sync_generation {
        out.get_ref().sync_all()?;
    }
    Ok(Manifest {
        identity: ident,
        wal,
        snapshot_len: length,
        snapshot_crc: !checksum,
    })
}

fn read_record<R: Read>(input: &mut R, buffer: &mut Vec<u8>, size: usize) -> io::Result<()> {
    if size > buffer.len() {
        buffer
            .try_reserve(size - buffer.len())
            .map_err(io::Error::other)?;
    }
    buffer.resize(size, 0);
    input.read_exact(buffer)
}

fn load_snapshot(
    dir: &Path,
    root: Manifest,
    expected: Option<&Seal>,
    apply: &mut impl FnMut(u64, &[u8], Option<&[u8]>),
) -> io::Result<()> {
    let mut input = BufReader::with_capacity(
        BUFFER,
        File::open(dir.join(root.identity.name("snapshot")))?,
    );
    if input.get_ref().metadata()?.len() != root.snapshot_len || root.snapshot_len < HEADER as u64 {
        return Err(invalid("snapshot length mismatch"));
    }
    let mut header = [0; HEADER];
    input.read_exact(&mut header)?;
    if header != root.identity.header(SNAP_MAGIC) {
        return Err(invalid("wrong snapshot generation"));
    }
    let mut hash = expected.map(|_| Sha256::new_with_prefix(header));
    let mut left = root.snapshot_len - HEADER as u64;
    let mut checksum = crc(!0, &header);
    let mut record = Vec::new();
    while left > 0 {
        if left < 8 {
            return Err(invalid("short snapshot record"));
        }
        let mut sizes = [0; 8];
        input.read_exact(&mut sizes)?;
        let key = u32_at(&sizes, 0) as usize;
        let len = key
            .checked_add(u32_at(&sizes, 4) as usize)
            .ok_or_else(|| invalid("snapshot record length overflow"))?;
        if len > MAX_RECORD_BYTES || len as u64 > left - 8 {
            return Err(invalid("snapshot record length"));
        }
        read_record(&mut input, &mut record, len)?;
        checksum = crc(crc(checksum, &sizes), &record);
        if let Some(h) = &mut hash {
            h.update(sizes);
            h.update(&record);
        }
        apply(root.identity.cut, &record[..key], Some(&record[key..]));
        left -= 8 + len as u64;
    }
    if expected
        .zip(hash)
        .is_some_and(|(s, h)| <[u8; 32]>::from(h.finalize()) != s.snapshot)
    {
        return Err(invalid("source snapshot differs from writer seal"));
    }
    let actual_crc = !checksum;
    if actual_crc != root.snapshot_crc {
        return Err(invalid("snapshot CRC32C mismatch"));
    }
    Ok(())
}

struct Replayed {
    writer: BufWriter<File>,
    bytes: u64,
    seq: u64,
    repaired: u64,
}

fn replay(
    dir: &Path,
    identity: Identity,
    mut witness: Option<&mut WriterSeal>,
    apply: &mut impl FnMut(u64, &[u8], Option<&[u8]>),
) -> io::Result<Replayed> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(identity.name("wal")))?;
    let file_len = file.metadata()?.len();
    let end = witness.as_ref().map_or(file_len, |w| w.expected.wal_len);
    if end < HEADER as u64 || end > file_len {
        return Err(invalid("short WAL or sealed prefix"));
    }
    let mut offset = HEADER as u64;
    let mut seq = identity.cut;
    {
        let mut input = BufReader::with_capacity(BUFFER, &mut file);
        let mut header = [0; HEADER];
        input.read_exact(&mut header)?;
        if header != identity.header(WAL_MAGIC) {
            return Err(invalid("wrong WAL header or generation"));
        }
        if let Some(w) = &mut witness {
            w.wal_hash.update(header);
        }
        let mut record = Vec::new();
        while end - offset >= (WAL_FIELDS + 4) as u64 {
            let mut fields = [0; WAL_FIELDS];
            input.read_exact(&mut fields)?;
            let key = u32_at(&fields, 9) as usize;
            let Some(len) = key.checked_add(u32_at(&fields, 13) as usize) else {
                break;
            };
            if len > MAX_RECORD_BYTES || len as u64 > end - offset - (WAL_FIELDS + 4) as u64 {
                break;
            }
            read_record(&mut input, &mut record, len)?;
            let mut trailer = [0; 4];
            input.read_exact(&mut trailer)?;
            if u32::from_le_bytes(trailer) != !crc(crc(!0, &fields), &record) {
                break;
            }
            let next = u64_at(&fields, 1);
            if seq.checked_add(1) != Some(next) {
                return Err(invalid("WAL sequence discontinuity"));
            }
            let value = match fields[0] {
                1 => Some(&record[key..]),
                2 if len == key => None,
                _ => return Err(invalid("invalid WAL opcode or delete payload")),
            };
            if let Some(w) = &mut witness {
                w.appended(&fields, &record[..key], &record[key..], &trailer);
            }
            apply(next, &record[..key], value);
            seq = next;
            offset += (WAL_FIELDS + 4 + len) as u64;
        }
    }
    // Verify the very bytes applied to the unpublished table before repair
    // or further writes. A complete frame beyond the witness is unconfirmed.
    if let Some(w) = witness {
        if offset != end
            || seq != w.expected.seq
            || <[u8; 32]>::from(w.wal_hash.clone().finalize()) != w.expected.wal
        {
            return Err(invalid("source WAL differs from writer seal"));
        }
    }
    let repaired = file_len - offset;
    if repaired != 0 {
        file.set_len(offset)?;
        file.sync_data()?;
    }
    file.seek(SeekFrom::Start(offset))?;
    Ok(Replayed {
        writer: BufWriter::with_capacity(BUFFER, file),
        bytes: offset - HEADER as u64,
        seq,
        repaired,
    })
}

pub(super) struct PinnedShard {
    root: Manifest,
    snapshot: File,
    wal: File,
    wal_len: u64,
    pub(crate) seal: Option<Seal>,
}

impl PinnedShard {
    pub(super) fn open(dir: &Path, id: u32, shards: u32) -> io::Result<Self> {
        let root = Manifest::read(dir, id, shards, true)?;
        let snapshot = File::open(dir.join(root.identity.name("snapshot")))?;
        if snapshot.metadata()?.len() != root.snapshot_len {
            return Err(invalid("checkpoint snapshot length mismatch"));
        }
        let wal = File::open(dir.join(root.identity.name("wal")))?;
        let wal_len = wal.metadata()?.len();
        if wal_len < HEADER as u64 {
            return Err(invalid("short checkpoint WAL"));
        }
        Ok(Self {
            root,
            snapshot,
            wal,
            wal_len,
            seal: None,
        })
    }

    pub(super) fn publishable_copy(self, dir: &Path, cut: u64) -> io::Result<u32> {
        self.copy_with_snapshot(dir, cut, None)
    }

    pub(super) fn copy_with_snapshot(
        self,
        dir: &Path,
        cut: u64,
        prior: Option<(&Path, bool)>,
    ) -> io::Result<u32> {
        if let Some(seal) = &self.seal {
            if seal.seq != cut
                || seal.manifest != self.root.encode()
                || seal.wal_len != self.wal_len
            {
                return Err(invalid(
                    "source does not match writer identity or sealed range",
                ));
            }
        }
        let identity = self.root.identity;
        let checksum = self.copy_to(dir, prior)?;
        // The archive must be recoverable even if the source storage has
        // silently damaged a frame. Ordinary live recovery may trim that tail.
        let copied = replay(dir, identity, None, &mut |_, _, _| {})?;
        if copied.repaired != 0 || copied.seq != cut {
            return Err(invalid("checkpoint WAL does not contain the complete cut"));
        }
        Ok(checksum)
    }

    fn copy_to(self, dir: &Path, prior: Option<(&Path, bool)>) -> io::Result<u32> {
        let root = self.root;
        let manifest = root.encode();
        let mut file = File::create_new(dir.join("manifest"))?;
        file.write_all(&manifest)?;
        file.sync_all()?;
        // The native WAL and manifest contain CRC32C codewords. CRC32C over
        // an entire valid codeword has a constant residue. Use IEEE CRC32
        // to bind the archive to its actual bytes, including valid donor WALs.
        let mut checksum = crc32fast::Hasher::new();
        checksum.update(&manifest);
        let mut buf = vec![0; BUFFER];
        for (kind, input, len) in [
            ("snapshot", self.snapshot, root.snapshot_len),
            ("wal", self.wal, self.wal_len),
        ] {
            let mut source = input.take(len);
            let name = root.identity.name(kind);
            let target = dir.join(&name);
            let mut linked = false;
            if kind == "snapshot" {
                if let Some((previous, reuse)) = prior {
                    let object = previous.join(&name);
                    let check = if reuse {
                        fs::hard_link(&object, &target)?;
                        linked = true;
                        &target
                    } else {
                        &object
                    };
                    let fd = File::open(check)?;
                    if fd.metadata()?.len() != len
                        || <[u8; 32]>::from(file_hash(fd, len)?.finalize())
                            != self.seal.as_ref().unwrap().snapshot
                    {
                        return Err(invalid(
                            "selected archive snapshot differs from writer seal",
                        ));
                    }
                }
            }
            let mut dest = (!linked).then(|| File::create_new(&target)).transpose()?;
            let mut digest = self.seal.as_ref().map(|_| Sha256::new());
            let mut file_crc = !0;
            while source.limit() != 0 {
                let n = source.read(&mut buf)?;
                if n == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                if let Some(out) = &mut dest {
                    out.write_all(&buf[..n])?;
                }
                if let Some(h) = &mut digest {
                    h.update(&buf[..n]);
                }
                checksum.update(&buf[..n]);
                if kind == "snapshot" {
                    file_crc = crc(file_crc, &buf[..n]);
                }
            }
            if kind == "snapshot" && !file_crc != root.snapshot_crc {
                return Err(invalid("checkpoint snapshot CRC32C mismatch"));
            }
            checksum.update(&len.to_le_bytes());
            if let Some((seal, h)) = self.seal.as_ref().zip(digest) {
                let expected = if kind == "wal" {
                    seal.wal
                } else {
                    seal.snapshot
                };
                if <[u8; 32]>::from(h.finalize()) != expected {
                    return Err(invalid("source bytes differ from writer seal"));
                }
            }
            if let Some(out) = dest {
                out.sync_all()?;
            }
        }
        File::open(dir)?.sync_all()?;
        Ok(checksum.finalize())
    }
}

// Explicit unlock also handles a temporary inherited open-file description while
// an unrelated thread is spawning a process. Only construct this after try_lock.
struct DirectoryLock(File);

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) struct Disk {
    path: PathBuf,
    directory: File,
    _lock: DirectoryLock,
    identity: Identity,
    wal: Option<BufWriter<File>>,
    bytes: u64,
    seq: u64,
    repaired: u64,
    failed: bool,
    witness: Option<WriterSeal>,
}

impl Disk {
    /// Apply into an unpublished shard. The caller must discard it on any error.
    #[cfg(test)]
    pub(crate) fn open(
        dir: &Path,
        id: usize,
        shards: usize,
        wal: bool,
        apply: impl FnMut(u64, &[u8], Option<&[u8]>),
    ) -> io::Result<Self> {
        Self::open_mode(dir, id, shards, wal, None, apply)
    }

    pub(crate) fn open_mode(
        dir: &Path,
        id: usize,
        shards: usize,
        wal: bool,
        branch: Option<&Branch>,
        mut apply: impl FnMut(u64, &[u8], Option<&[u8]>),
    ) -> io::Result<Self> {
        if id >= shards || shards > u32::MAX as usize {
            return Err(invalid("invalid shard configuration"));
        }
        let (id, shards) = (id as u32, shards as u32);
        fs::create_dir_all(dir)?;
        let directory = File::open(dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(".lock"))?;
        lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "shard is already open")
            }
            TryLockError::Error(e) => e,
        })?;
        let lock = DirectoryLock(lock);
        let mut has_root = false;
        let mut initializing = false;
        let mut has_data = false;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().ok_or_else(|| invalid("unknown shard file"))?;
            if !entry.file_type()?.is_file() || !FILES.contains(&name) {
                return Err(invalid("foreign entry in shard directory"));
            }
            has_root |= name == "manifest";
            initializing |= name == "init.pending";
            has_data |= name != ".lock" && name != "init.pending";
        }
        let root = if has_root {
            // Complete a previous possibly unsynced rename before recycling any slot.
            directory.sync_all()?;
            Manifest::read(dir, id, shards, wal)?
        } else {
            if branch.is_some_and(|b| b.established) || (has_data && !initializing) {
                return Err(invalid("missing shard manifest"));
            }
            if !initializing {
                File::create_new(dir.join("init.pending"))?.sync_all()?;
                directory.sync_all()?;
            }
            let ident = Identity {
                id,
                shards,
                generation: 0,
                cut: 0,
            };
            let mut hash = branch.map(|_| Sha256::new());
            let root = snapshot(dir, ident, wal, true, hash.as_mut(), |_| Ok(()))?;
            if wal {
                create_wal(dir, ident, true)?;
            }
            if let Some((b, h)) = branch.zip(hash) {
                WriterSeal::generation(b, root, h, true)?;
            }
            install(dir, &directory, root, true)?;
            root
        };
        let mut witness = branch.map(|b| WriterSeal::recover(b, root)).transpose()?;
        load_snapshot(dir, root, witness.as_ref().map(|w| &w.expected), &mut apply)?;
        let ident = root.identity;
        let (writer, bytes, seq, repaired) = if wal {
            let replayed = replay(dir, ident, witness.as_mut(), &mut apply)?;
            (
                Some(replayed.writer),
                replayed.bytes,
                replayed.seq,
                replayed.repaired,
            )
        } else {
            (None, 0, ident.cut, 0)
        };
        for name in ["snapshot", "wal"] {
            remove_if_present(dir.join(format!("{name}.{}", 1 - (ident.generation & 1))))?;
        }
        if !wal {
            remove_if_present(dir.join(ident.name("wal")))?;
        }
        remove_if_present(dir.join("manifest.next"))?;
        if initializing || !has_root {
            remove_if_present(dir.join("init.pending"))?;
            directory.sync_all()?;
        }
        Ok(Self {
            path: dir.into(),
            directory,
            _lock: lock,
            identity: ident,
            wal: writer,
            bytes,
            seq,
            repaired,
            witness,
            failed: false,
        })
    }

    pub(super) fn pin_checkpoint(&self) -> io::Result<(u64, PinnedShard)> {
        self.healthy()?;
        let mut pinned = PinnedShard::open(&self.path, self.identity.id, self.identity.shards)?;
        // The sole IO owner flushed the cut batch before this point. A fresh
        // read handle pins each inode across unlink and later slot reuse.
        if pinned.root.identity.cut != self.identity.cut
            || pinned.root.identity.generation != self.identity.generation
            || pinned.wal_len != HEADER as u64 + self.bytes
        {
            return Err(invalid("selected shard files changed while open"));
        }
        pinned.seal = self.witness.as_ref().map(|w| w.expected.clone());
        Ok((self.seq, pinned))
    }

    pub(crate) fn last_seq(&self) -> u64 {
        self.seq
    }
    pub(crate) fn wal_bytes(&self) -> u64 {
        self.bytes
    }
    pub(crate) fn repaired_bytes(&self) -> u64 {
        self.repaired
    }

    fn healthy(&self) -> io::Result<()> {
        if self.failed {
            Err(io::Error::other("reopen required after storage failure"))
        } else {
            Ok(())
        }
    }

    pub(crate) fn append(&mut self, seq: u64, key: &[u8], value: Option<&[u8]>) -> io::Result<()> {
        self.healthy()?;
        if self.seq.checked_add(1) != Some(seq) {
            return Err(invalid("nonconsecutive append"));
        }
        let opcode = if value.is_some() { 1 } else { 2 };
        let value = value.unwrap_or_default();
        lengths(key, value)?;
        let mut fields = [0; WAL_FIELDS];
        fields[0] = opcode;
        fields[1..9].copy_from_slice(&seq.to_le_bytes());
        fields[9..13].copy_from_slice(&(key.len() as u32).to_le_bytes());
        fields[13..].copy_from_slice(&(value.len() as u32).to_le_bytes());
        let crc_bytes = (!crc(crc(crc(!0, &fields), key), value)).to_le_bytes();
        let wal = self.wal.as_mut().ok_or_else(|| invalid("WAL disabled"))?;
        self.failed = true;
        wal.write_all(&fields)?;
        wal.write_all(key)?;
        wal.write_all(value)?;
        wal.write_all(&crc_bytes)?;
        if let Some(w) = self.witness.as_mut() {
            w.appended(&fields, key, value, &crc_bytes);
        }
        self.bytes += (WAL_FIELDS + 4 + key.len() + value.len()) as u64;
        self.seq = seq;
        self.failed = false;
        Ok(())
    }

    pub(crate) fn flush(&mut self, sync: bool) -> io::Result<()> {
        self.healthy()?;
        if let Some(wal) = self.wal.as_mut() {
            self.failed = true;
            wal.flush()?;
            if sync {
                wal.get_ref().sync_data()?;
            }
            if let Some(w) = self.witness.as_mut() {
                w.flush(self.seq, self.bytes, sync)?;
            }
            self.failed = false;
        }
        Ok(())
    }

    pub(crate) fn checkpoint(
        &mut self,
        cut: u64,
        sync_generation: bool,
        stream: impl FnOnce(&mut Emit<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.healthy()?;
        if cut < self.seq {
            return Err(invalid("snapshot precedes written WAL"));
        }
        let generation = self
            .identity
            .generation
            .checked_add(1)
            .ok_or_else(|| invalid("generation exhausted"))?;
        let ident = Identity {
            generation,
            cut,
            ..self.identity
        };
        self.failed = true;
        // Drain even when an old WAL descriptor will shortly be dropped. A crash
        // before the selector rename should expose its valid already-written prefix.
        if let Some(old) = self.wal.as_mut() {
            old.flush()?;
        }
        let has_wal = self.wal.is_some();
        let mut hash = self.witness.as_ref().map(|_| Sha256::new());
        let root = snapshot(
            &self.path,
            ident,
            has_wal,
            sync_generation,
            hash.as_mut(),
            stream,
        )?;
        let new_wal = if has_wal {
            Some(create_wal(&self.path, ident, sync_generation)?)
        } else {
            None
        };
        if let Some((w, h)) = self.witness.as_mut().zip(hash) {
            *w = WriterSeal::generation(&w.branch, root, h, sync_generation)?;
        }
        install(&self.path, &self.directory, root, sync_generation)?;
        self.wal = new_wal;
        self.identity = ident;
        self.bytes = 0;
        self.seq = cut;
        for name in ["snapshot", "wal"] {
            remove_if_present(self.path.join(format!("{name}.{}", 1 - (generation & 1))))?;
        }
        self.failed = false;
        Ok(())
    }
}

#[cfg(test)]
fn pause_publication(generation: u64, stage: &str) {
    if generation != 0 && std::env::var("NAZO_SHARD_DISK_TEST_STAGE").as_deref() == Ok(stage) {
        fs::write(
            std::env::var_os("NAZO_SHARD_DISK_TEST_READY").unwrap(),
            stage,
        )
        .unwrap();
        loop {
            std::thread::park()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "nazo-shard-disk-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    type Map = BTreeMap<Vec<u8>, Vec<u8>>;
    fn open(path: &Path) -> (Disk, Map) {
        let mut map = Map::new();
        let disk = Disk::open(path, 0, 1, true, |_, k, v| {
            if let Some(v) = v {
                map.insert(k.to_vec(), v.to_vec());
            } else {
                map.remove(k);
            }
        })
        .unwrap();
        (disk, map)
    }

    #[test]
    fn castagnoli_matches_reference_for_unaligned_and_split_input() {
        assert_eq!(!crc(!0, b"123456789"), 0xe306_9283);
        let bytes: Vec<_> = (0..4097).map(|i| ((i * 41 + i / 7) % 256) as u8).collect();
        for off in 0..8 {
            for n in [0, 1, 7, 8, 9, 31, 32, 63, 64, 65, 1023, 4089] {
                let input = &bytes[off..off + n];
                let mut reference = !0u32;
                for &byte in input {
                    reference ^= byte as u32;
                    for _ in 0..8 {
                        reference =
                            (reference >> 1) ^ (0x82f6_3b78 & 0u32.wrapping_sub(reference & 1));
                    }
                }
                assert_eq!(portable_crc(!0, input), reference);
                assert_eq!(crc(crc(!0, &input[..n / 2]), &input[n / 2..]), reference);
            }
        }
    }

    #[test]
    fn every_partial_tail_and_interior_bad_crc_repair_the_prefix() {
        let d = Dir::new();
        let (mut disk, _) = open(&d.0);
        disk.append(1, b"k", Some(b"old")).unwrap();
        disk.flush(false).unwrap();
        let first = HEADER + disk.wal_bytes() as usize;
        disk.append(2, b"k", Some(b"new")).unwrap();
        disk.append(3, b"k", None).unwrap();
        disk.flush(true).unwrap();
        drop(disk);
        let wal = d.0.join("wal.0");
        let complete = fs::read(&wal).unwrap();
        for cut in first + 1..first + (WAL_FIELDS + 1 + 3 + 4) {
            fs::write(&wal, &complete[..cut]).unwrap();
            let (disk, map) = open(&d.0);
            assert_eq!(disk.repaired_bytes(), (cut - first) as u64);
            assert_eq!(disk.last_seq(), 1);
            assert_eq!(map[b"k".as_slice()], b"old");
            assert_eq!(fs::metadata(&wal).unwrap().len(), first as u64);
        }
        let mut broken = complete.clone();
        broken[first + WAL_FIELDS + 1] ^= 0x44;
        fs::write(&wal, broken).unwrap();
        let (mut disk, map) = open(&d.0);
        assert_eq!(disk.repaired_bytes(), (complete.len() - first) as u64);
        assert_eq!(map[b"k".as_slice()], b"old");
        disk.append(2, b"k", None).unwrap();
        disk.append(3, b"", Some(b"")).unwrap();
        disk.flush(false).unwrap();
        drop(disk);
        let (disk, map) = open(&d.0);
        assert_eq!(disk.repaired_bytes(), 0);
        assert_eq!(disk.last_seq(), 3);
        assert_eq!(map.len(), 1);
        assert_eq!(map[b"".as_slice()], Vec::<u8>::new());
    }

    #[test]
    fn checkpoint_can_subsume_queued_tail_and_retires_all_old_generations() {
        let d = Dir::new();
        let (mut disk, _) = open(&d.0);
        disk.append(1, b"gone", Some(b"v")).unwrap();
        for cut in [3, 3, 4, 5, 6, 7] {
            disk.checkpoint(cut, cut % 2 == 0, |emit| emit(b"new", &cut.to_le_bytes()))
                .unwrap();
            assert_eq!(disk.last_seq(), cut);
            assert_eq!(disk.wal_bytes(), 0);
            assert_eq!(fs::read_dir(&d.0).unwrap().count(), 4);
        }
        assert!(disk.append(7, b"", None).is_err());
        disk.append(8, b"z", Some(b"after")).unwrap();
        disk.flush(true).unwrap();
        drop(disk);
        let (disk, map) = open(&d.0);
        assert_eq!(disk.last_seq(), 8);
        assert_eq!(map.len(), 2);
        assert_eq!(map[b"new".as_slice()], 7u64.to_le_bytes());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_checkpoint_ignores_later_appends_and_multiple_slot_reuses() {
        use std::os::unix::fs::MetadataExt;
        let source = Dir::new();
        let target = Dir::new();
        let (mut disk, _) = open(&source.0);
        disk.checkpoint(1, false, |emit| emit(b"k", b"base"))
            .unwrap();
        disk.append(2, b"k", Some(b"captured")).unwrap();
        disk.flush(false).unwrap();
        let (seq, pinned) = disk.pin_checkpoint().unwrap();
        let inode = pinned.wal.metadata().unwrap().ino();
        disk.append(3, b"k", Some(b"later")).unwrap();
        disk.flush(false).unwrap();
        assert!(pinned.wal.metadata().unwrap().len() > pinned.wal_len);
        for cut in 4..=7 {
            disk.checkpoint(cut, false, |emit| emit(b"k", b"rotated"))
                .unwrap();
        }
        assert_ne!(fs::metadata(source.0.join("wal.1")).unwrap().ino(), inode);
        assert_eq!(pinned.wal.metadata().unwrap().nlink(), 0);
        assert_eq!(pinned.snapshot.metadata().unwrap().nlink(), 0);
        pinned.publishable_copy(&target.0, seq).unwrap();
        let (restored, map) = open(&target.0);
        assert_eq!(restored.last_seq(), 2);
        assert_eq!(restored.repaired_bytes(), 0);
        assert_eq!(map[b"k".as_slice()], b"captured");
    }

    #[test]
    fn interrupted_stream_keeps_selected_snapshot_and_wal() {
        let d = Dir::new();
        let (mut disk, _) = open(&d.0);
        disk.append(1, b"A", Some(b"old")).unwrap();
        assert!(
            disk.checkpoint(2, false, |emit| {
                emit(b"A", b"new")?;
                Err(io::Error::other("snapshot source interrupted"))
            })
            .is_err()
        );
        assert!(disk.append(2, b"B", Some(b"new")).is_err());
        drop(disk);
        let (disk, map) = open(&d.0);
        assert_eq!(disk.last_seq(), 1);
        assert_eq!(&map[b"A".as_slice()], b"old");
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 4);
    }

    #[test]
    fn corrupt_selected_snapshot_manifest_or_wal_header_fail_without_repair() {
        for name in ["snapshot.1", "manifest", "wal.1"] {
            let d = Dir::new();
            let (mut disk, _) = open(&d.0);
            disk.checkpoint(1, false, |emit| emit(b"", b"v")).unwrap();
            drop(disk);
            let path = d.0.join(name);
            let mut bytes = fs::read(&path).unwrap();
            *bytes.last_mut().unwrap() ^= 8;
            fs::write(&path, &bytes).unwrap();
            assert!(Disk::open(&d.0, 0, 1, true, |_, _, _| {}).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn changing_mode_count_or_id_cannot_silently_reinitialize() {
        let d = Dir::new();
        let mut disk = Disk::open(&d.0, 0, 2, false, |_, _, _| {}).unwrap();
        assert!(Disk::open(&d.0, 0, 2, false, |_, _, _| {}).is_err());
        disk.checkpoint(8, true, |emit| emit(b"k", b"v")).unwrap();
        assert!(!d.0.join("wal.1").exists());
        let path = d.0.join("manifest");
        let bytes = fs::read(&path).unwrap();
        drop(disk);
        for (id, n, wal) in [(0, 2, true), (1, 2, false), (0, 3, false)] {
            assert!(Disk::open(&d.0, id, n, wal, |_, _, _| {}).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        fs::remove_file(path).unwrap();
        assert!(Disk::open(&d.0, 0, 2, false, |_, _, _| {}).is_err());
    }

    #[test]
    #[ignore = "entry point for parent-controlled process kill"]
    fn child_checkpoint_publication() {
        let path = PathBuf::from(std::env::var_os("NAZO_SHARD_DISK_TEST_PATH").unwrap());
        let (mut disk, _) = open(&path);
        let sync_generation = std::env::var("NAZO_SHARD_DISK_TEST_SYNC").unwrap() == "true";
        disk.checkpoint(4, sync_generation, |emit| {
            emit(b"a", b"4")?;
            emit(b"b", b"4")
        })
        .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn process_kill_on_both_sides_of_shard_manifest_rename() {
        for sync_generation in [false, true] {
            for (stage, want, seq) in [("before-rename", b"2", 2), ("after-rename", b"4", 4)] {
                let parent = Dir::new();
                let d = parent.0.join("shard");
                let ready = parent.0.join("ready");
                let (mut disk, _) = open(&d);
                disk.append(1, b"a", Some(b"2")).unwrap();
                disk.append(2, b"b", Some(b"2")).unwrap();
                disk.flush(false).unwrap();
                drop(disk);
                let mut child = Command::new(std::env::current_exe().unwrap())
                    .args(["--ignored", "child_checkpoint_publication"])
                    .env("NAZO_SHARD_DISK_TEST_STAGE", stage)
                    .env("NAZO_SHARD_DISK_TEST_SYNC", sync_generation.to_string())
                    .env("NAZO_SHARD_DISK_TEST_READY", &ready)
                    .env("NAZO_SHARD_DISK_TEST_PATH", &d)
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap();
                let stop = Instant::now() + Duration::from_secs(10);
                while !ready.exists() && Instant::now() < stop {
                    if let Some(status) = child.try_wait().unwrap() {
                        panic!("child exited with {status}");
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                child.kill().unwrap();
                child.wait().unwrap();
                assert!(ready.exists());
                let (disk, map) = open(&d);
                assert_eq!(disk.last_seq(), seq);
                assert_eq!(map[b"a".as_slice()], want);
                assert_eq!(map[b"b".as_slice()], want);
                assert_eq!(fs::read_dir(&d).unwrap().count(), 4);
            }
        }
    }
}
