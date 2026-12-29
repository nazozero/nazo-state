//! A synchronous, single-writer journal. The caller defines the payload format.
//!
//! Append writes whole frames; its compile-time policy optionally adds `sync_data`.
//! An explicit barrier synchronizes previously written frames. An I/O error makes the outcome
//! uncertain and poisons this handle: close and recover before writing again.
//! Recovery discards only an incomplete final frame, never a checksum failure.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Only the adaptive WAL worker supplies a slot. It remains empty when
/// another leader already synchronized the requested prefix.
pub(crate) type SyncSample<'a> = Option<&'a mut Option<Duration>>;

pub(crate) fn sync_data(file: &File, sample: SyncSample<'_>) -> io::Result<()> {
    let Some(sample) = sample else {
        return file.sync_data();
    };
    let start = Instant::now();
    file.sync_data()?;
    *sample = Some(start.elapsed());
    Ok(())
}

pub(crate) mod fixed;
pub(crate) mod retire;

pub(crate) const MAGIC: &[u8; 8] = b"NZSTLOG1";
pub(crate) const FRAME_HEADER_LEN: usize = 20;
// A short Write frame uses this much staging space on the I/O leader's
// stack, independent of queue length.
const SMALL_FRAME: usize = 128;
pub(crate) const SMALL_PAYLOAD: usize = SMALL_FRAME - FRAME_HEADER_LEN;
pub(crate) const WAL_NAME: &str = "state.wal";
pub(crate) const TEMP_NAME: &str = "checkpoint.tmp";
const LOCK_NAME: &str = ".lock";

// A separately owned, explicitly released file lock. On Unix a fork or dup can
// temporarily retain the open file description after our File is closed.
// Release only locks we successfully acquired, including on open/replay errors.
pub(crate) struct DirectoryLock(File);

impl Drop for DirectoryLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) struct Journal {
    file: File,

    path: PathBuf,
    // Keep a separate inode locked while checkpoint replaces the WAL inode.
    _lock: DirectoryLock,
    poisoned: bool,
    gathered: Option<Box<[u8; 262_144]>>,
    #[cfg(test)]
    syncs: usize,
}

impl Journal {
    #[cfg(target_os = "linux")]
    pub(crate) fn memory_filesystem(&self) -> bool {
        use std::os::fd::AsFd;
        nazo_linux_io::is_memory_filesystem(self.file.as_fd())
    }

    #[cfg(test)]
    pub(crate) fn open(
        dir: &Path,
        mut replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let mut payload = Vec::new();
        Self::open_frames(dir, |reader, length, checksum| {
            payload.resize(length, 0);
            reader.read_exact(&mut payload)?;
            if crc32fast::hash(&payload) != checksum {
                return Err(invalid("journal frame checksum mismatch"));
            }
            replay(&payload)
        })
    }

    #[cfg(test)]
    pub(crate) fn open_frames(
        dir: &Path,
        mut frame: impl FnMut(&mut dyn Read, usize, u32) -> io::Result<()>,
    ) -> io::Result<Self> {
        let (path, lock) = lock_directory(dir)?;
        Self::open_locked(path, lock, |file| {
            scan(file, file.metadata()?.len(), &mut |r, n, crc, _| {
                frame(r, n, crc)
            })
        })
    }
    pub(crate) fn open_locked(
        path: PathBuf,
        lock: DirectoryLock,
        replay: impl FnOnce(&mut File) -> io::Result<Option<u64>>,
    ) -> io::Result<Self> {
        // An older experimental writer may have committed a suffix outside state.wal.
        if path.join(".nazo-parts/base").try_exists()? {
            return Err(invalid(
                "consolidate the legacy WAL with a compatible Linux release before opening this store",
            ));
        }
        let directory = open_directory(&path)?;
        let wal_path = path.join(WAL_NAME);
        let root = fixed::Root::read(&path)?;
        let mut file = if let Some(root) = root {
            fixed::recover(&path, root, replay)?
        } else {
            open_ordinary(&wal_path, replay)?
        };
        file.seek(SeekFrom::End(0))?;
        file.sync_all()?;
        // Also sync on reopen: a preceding failed open may have created a valid
        // WAL but failed before making its directory entry durable.
        directory.sync_all()?;
        fixed::cleanup(&path, root)?;
        Ok(Self {
            file,

            path,
            _lock: lock,
            poisoned: false,
            gathered: None,
            #[cfg(test)]
            syncs: 0,
        })
    }

    /// Append one atomic frame. An error may still have reached stable storage.
    #[cfg(test)]
    pub(crate) fn append(&mut self, payload: &[u8]) -> io::Result<()> {
        self.append_batch(std::iter::once(payload))
    }

    /// Keep each transaction in its own frame, then synchronize the entire batch.
    /// Callers may acknowledge only after this method returns success.
    #[cfg(test)]
    pub(crate) fn append_batch<'a>(
        &mut self,
        payloads: impl IntoIterator<Item = &'a [u8]>,
    ) -> io::Result<()> {
        self.append_batch_with_sync::<true>(payloads)
    }

    #[cfg(test)]
    pub(crate) fn append_batch_with_sync<const SYNC: bool>(
        &mut self,
        payloads: impl IntoIterator<Item = impl AsRef<[u8]>>,
    ) -> io::Result<()> {
        self.append_with_sync::<SYNC>(None, |file| {
            for payload in payloads {
                write_frame::<SYNC>(file, payload.as_ref())?;
            }
            Ok(())
        })
    }

    /// Write one already-framed `[20B header | payload]` buffer in a single syscall.
    pub(crate) fn append_framed_single<const SYNC: bool>(
        &mut self,
        frame: &[u8],
        sample: SyncSample<'_>,
    ) -> io::Result<()> {
        debug_assert!(frame.len() >= FRAME_HEADER_LEN);
        self.append_with_sync::<SYNC>(sample, |file| file.write_all(frame))
    }

    // Linux accepts 1024 iovecs. Each pre-framed WAL record uses one iovec.
    pub(crate) fn append_framed_gathered<'a, const SYNC: bool>(
        &mut self,
        mut frames: impl Iterator<Item = &'a Vec<u8>>,
        sample: SyncSample<'_>,
    ) -> io::Result<()> {
        if SYNC {
            return self.append_with_sync::<SYNC>(sample, |file| {
                write_framed_group(
                    file,
                    frames,
                    if cfg!(target_os = "linux") { 1024 } else { 32 },
                )
            });
        }
        // Small pre-framed records amortize one kernel copy over many WAL frames.
        // Large payloads still use vectored I/O without an extra copy.
        let mut buffer = self.gathered.take();
        let result = self.append_with_sync::<SYNC>(sample, |file| {
            let mut used = 0;
            for frame in frames.by_ref() {
                let len = frame.len();
                if len > 2048 {
                    if let Some(bytes) = &buffer {
                        file.write_all(&bytes[..used])?;
                    }
                    return write_framed_group(
                        file,
                        std::iter::once(frame).chain(frames),
                        if cfg!(target_os = "linux") { 128 } else { 32 },
                    );
                }
                let scratch = buffer.get_or_insert_with(|| Box::new([0; 262_144]));
                if used + len > scratch.len() {
                    file.write_all(&scratch[..used])?;
                    used = 0;
                }
                scratch[used..used + len].copy_from_slice(frame);
                used += len;
            }
            if let Some(bytes) = &buffer {
                file.write_all(&bytes[..used])?;
            }
            Ok(())
        });
        self.gathered = buffer;
        result
    }

    fn append_with_sync<const SYNC: bool>(
        &mut self,
        sample: SyncSample<'_>,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        write(&mut self.file)?;
        if SYNC {
            sync_data(&self.file, sample)?;
            #[cfg(test)]
            {
                self.syncs += 1;
            }
        }
        self.poisoned = false;
        Ok(())
    }

    pub(crate) fn sync_handle(&self) -> io::Result<File> {
        self.file.try_clone()
    }

    pub(crate) fn sync(&mut self) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        self.file.sync_data()?;
        #[cfg(test)]
        {
            self.syncs += 1;
        }
        self.poisoned = false;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn record_sync(&mut self) {
        self.syncs += 1;
    }

    #[cfg(test)]
    pub(crate) fn sync_count(&self) -> usize {
        self.syncs
    }

    #[cfg(test)]
    pub(crate) fn fail_writes(&mut self) {
        // Real read-only descriptor, not an alternate storage implementation.
        self.file = File::open(self.path.join(WAL_NAME)).unwrap();
    }

    pub(crate) fn directory_path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn swap_file(&mut self, next: File) -> File {
        std::mem::replace(&mut self.file, next)
    }

    pub(crate) fn end(&mut self) -> io::Result<u64> {
        self.file.stream_position()
    }

    pub(crate) fn new_generation(path: &Path) -> io::Result<File> {
        let mut replacement = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        replacement.write_all(MAGIC)?;
        Ok(replacement)
    }

    #[cfg(test)]
    pub(crate) fn checkpoint(&mut self, payload: &mut SnapshotPayload<'_>) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        // Embedded callers already own an exact cut and exclude appenders.
        // Use the same intent, exchange, and publication as an online scan.
        let (mut plan, _, mut output) =
            crate::commit::seal::Plan::prepare(self.directory_path().to_owned())?;
        write_snapshot_frame(&mut output, payload, frame_header_from_parts)?;
        let end = self.end()?;
        if let Some(next) = plan.prepare_switch()? {
            self.swap_file(next).sync_data()?;
        }
        plan.publish(end, output)?.retire();
        self.poisoned = false;
        Ok(())
    }

    fn check_healthy(&self) -> io::Result<()> {
        if self.poisoned {
            Err(io::Error::other(
                "journal I/O failed; close and recover before writing again",
            ))
        } else {
            Ok(())
        }
    }
}

/// Populate the leading 20-byte WAL frame header for a pre-allocated `[header | payload]` buffer.
pub(crate) fn seal_frame(frame: &mut [u8]) {
    debug_assert!(frame.len() >= FRAME_HEADER_LEN);
    let header = frame_header(&frame[FRAME_HEADER_LEN..]);
    frame[..FRAME_HEADER_LEN].copy_from_slice(&header);
}

#[cfg(test)]
pub(crate) fn wrap_frame(payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
    frame.extend_from_slice(&frame_header(payload));
    frame.extend_from_slice(payload);
    frame
}

fn frame_header(payload: &[u8]) -> [u8; FRAME_HEADER_LEN] {
    frame_header_from_parts(payload.len() as u64, crc32fast::hash(payload))
}

pub(crate) fn frame_header_from_parts(length: u64, checksum: u32) -> [u8; FRAME_HEADER_LEN] {
    let mut header = [0; FRAME_HEADER_LEN];
    header[..8].copy_from_slice(&length.to_le_bytes());
    header[8..16].copy_from_slice(&(!length).to_le_bytes());
    header[16..].copy_from_slice(&checksum.to_le_bytes());
    header
}

#[cfg(test)]
pub(crate) type SnapshotPayload<'a> = dyn FnMut(&mut File) -> io::Result<(u64, u32)> + 'a;

#[cfg(test)]
pub(crate) fn write_snapshot_frame<const N: usize>(
    file: &mut File,
    payload: &mut SnapshotPayload<'_>,
    header: impl FnOnce(u64, u32) -> [u8; N],
) -> io::Result<()> {
    let position = file.stream_position()?;
    file.seek_relative(N as i64)?;
    let (length, checksum) = payload(file)?;
    file.seek(SeekFrom::Start(position))?;
    file.write_all(&header(length, checksum))?;
    // The single-file journal appends through this descriptor after publication.
    file.seek(SeekFrom::End(0))?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn snapshot_bytes(bytes: &[u8]) -> impl FnMut(&mut File) -> io::Result<(u64, u32)> + '_ {
    |file| {
        file.write_all(bytes)?;
        Ok((bytes.len() as u64, crc32fast::hash(bytes)))
    }
}

/// Write two borrowed fields in order, finishing at the current file offset after a short write.
#[cfg(test)]
pub(crate) fn write_pair(file: &mut File, prefix: &[u8], field: &[u8]) -> io::Result<()> {
    if field.is_empty() {
        return file.write_all(prefix);
    }
    // Darwin regular files limit the sum of a writev to INT_MAX. Both prefixes are bounded.
    #[cfg(target_os = "macos")]
    let limit = i32::MAX as usize - prefix.len();
    // One IoSlice on Windows accepts at most ULONG_MAX bytes.
    #[cfg(not(target_os = "macos"))]
    let limit = u32::MAX as usize;
    let initial = &field[..field.len().min(limit)];
    let sent = match file.write_vectored(&[io::IoSlice::new(prefix), io::IoSlice::new(initial)]) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(n) => n,
        Err(error) if error.kind() == io::ErrorKind::Interrupted => 0,
        Err(error) => return Err(error),
    };
    file.write_all(&prefix[sent.min(prefix.len())..])?;
    file.write_all(&field[sent.saturating_sub(prefix.len())..])
}

#[cfg(test)]
fn write_frame<const SYNC: bool>(file: &mut File, payload: &[u8]) -> io::Result<()> {
    if !SYNC && payload.len() <= SMALL_PAYLOAD {
        write_small(file, payload)
    } else if SYNC && !cfg!(target_os = "macos") {
        file.write_all(&frame_header(payload))?;
        file.write_all(payload)
    } else {
        write_pair(file, &frame_header(payload), payload)
    }
}

// Bound the descriptor work space independently of the number or size of
// queued frames. Complete short writes before taking the next chunk.
fn write_framed_group<T: AsRef<[u8]>>(
    file: &mut impl Write,
    mut frames: impl Iterator<Item = T>,
    max_frames: usize,
) -> io::Result<()> {
    use io::IoSlice;
    use smallvec::SmallVec;
    loop {
        let group: SmallVec<[T; 32]> = frames.by_ref().take(max_frames).collect();
        if group.is_empty() {
            return Ok(());
        }
        // On Windows one IoSlice cannot exceed ULONG_MAX. Keep the public
        // embedded API usable even for a frame larger than that limit.
        #[cfg(windows)]
        if group.iter().any(|p| p.as_ref().len() > u32::MAX as usize) {
            for frame in &group {
                file.write_all(frame.as_ref())?;
            }
            continue;
        }
        let mut slices = SmallVec::<[IoSlice<'_>; 32]>::with_capacity(group.len());
        for frame in &group {
            slices.push(IoSlice::new(frame.as_ref()));
        }
        let mut rest = slices.as_mut_slice();
        while !rest.is_empty() {
            match file.write_vectored(rest) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => IoSlice::advance_slices(&mut rest, n),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                #[cfg(target_os = "macos")]
                Err(error)
                    if error.kind() == io::ErrorKind::InvalidInput
                        && rest.iter().map(|s| s.len()).sum::<usize>() > i32::MAX as usize =>
                {
                    for slice in rest {
                        file.write_all(slice)?;
                    }
                    break;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
fn write_small(file: &mut File, payload: &[u8]) -> io::Result<()> {
    let mut frame = [0; SMALL_FRAME];
    let end = FRAME_HEADER_LEN + payload.len();
    frame[..FRAME_HEADER_LEN].copy_from_slice(&frame_header(payload));
    frame[FRAME_HEADER_LEN..end].copy_from_slice(payload);
    file.write_all(&frame[..end])
}

pub(crate) fn read_magic(reader: &mut impl Read, length: u64) -> io::Result<u64> {
    if length < MAGIC.len() as u64 {
        return Err(invalid("incomplete journal header"));
    }
    let mut magic = [0; MAGIC.len()];
    reader.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("invalid journal magic or version"));
    }
    Ok(MAGIC.len() as u64)
}

pub(crate) fn parse_frame_header(header: &[u8]) -> io::Result<(u64, u32)> {
    let frame_length = u64::from_le_bytes(header[..8].try_into().unwrap());
    let inverted_length = u64::from_le_bytes(header[8..16].try_into().unwrap());
    if frame_length != !inverted_length {
        return Err(invalid("journal frame length checksum mismatch"));
    }
    let checksum = u32::from_le_bytes(header[16..20].try_into().unwrap());
    Ok((frame_length, checksum))
}

pub(crate) fn scan<R: Read>(
    file: &mut R,
    length: u64,
    frame: &mut impl FnMut(&mut BufReader<&mut R>, usize, u32, u64) -> io::Result<()>,
) -> io::Result<Option<u64>> {
    let capacity = length.clamp(1, 32 * 1024) as usize;
    let mut reader = BufReader::with_capacity(capacity, file);
    let start = read_magic(&mut reader, length)?;
    scan_frames(&mut reader, start, length, frame)
}

pub(crate) fn scan_frames<R: Read>(
    reader: &mut BufReader<&mut R>,
    mut valid_end: u64,
    length: u64,
    frame: &mut impl FnMut(&mut BufReader<&mut R>, usize, u32, u64) -> io::Result<()>,
) -> io::Result<Option<u64>> {
    while valid_end < length {
        let remaining = length - valid_end;
        if remaining < FRAME_HEADER_LEN as u64 {
            break;
        }
        let mut header = [0; FRAME_HEADER_LEN];
        reader.read_exact(&mut header)?;
        let (frame_length, checksum) = parse_frame_header(&header)?;
        if frame_length > remaining - FRAME_HEADER_LEN as u64 {
            break;
        }
        let payload_length = usize::try_from(frame_length)
            .map_err(|_| invalid("journal frame does not fit this address space"))?;
        let end = valid_end + FRAME_HEADER_LEN as u64 + frame_length;
        frame(reader, payload_length, checksum, end)?;
        valid_end = end;
    }
    Ok((valid_end != length).then_some(valid_end))
}

fn open_ordinary(
    wal_path: &Path,
    replay: impl FnOnce(&mut File) -> io::Result<Option<u64>>,
) -> io::Result<File> {
    Ok(
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(wal_path)
        {
            Ok(mut file) => {
                file.write_all(MAGIC)?;
                file
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let mut file = OpenOptions::new().read(true).write(true).open(wal_path)?;
                if let Some(valid_end) = replay(&mut file)? {
                    file.set_len(valid_end)?;
                }
                file
            }
            Err(error) => return Err(error),
        },
    )
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Sync new directory names as well as their eventual contents. This matters
/// when open creates a nested path and the machine loses power immediately.
pub(crate) fn lock_directory(dir: &Path) -> io::Result<(PathBuf, DirectoryLock)> {
    let path = create_directory(dir)?;

    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.join(LOCK_NAME))?;
    lock.try_lock().map_err(|error| match error {
        TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock,
            "another writer owns the state directory",
        ),
        TryLockError::Error(error) => error,
    })?;

    let lock = DirectoryLock(lock);

    Ok((path, lock))
}

pub(crate) fn open_directory(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        // FlushFileBuffers needs write access. Propagate an ACL or FS refusal.
        OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }
    #[cfg(not(windows))]
    File::open(path)
}

fn create_directory(path: &Path) -> io::Result<PathBuf> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut missing = Vec::new();
    let mut ancestor = path.as_path();
    while !ancestor.try_exists()? {
        missing.push(ancestor.to_owned());
        ancestor = ancestor
            .parent()
            .ok_or_else(|| io::Error::other("state directory has no existing ancestor"))?;
    }
    for new_directory in missing.iter().rev() {
        match fs::create_dir(new_directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let path = fs::canonicalize(path)?;
    // An earlier open can stop after mkdir but before syncing its parent. On
    // retry that directory already exists, so `missing` cannot establish which
    // names are durable. Re-establish the ancestor chain before returning a
    // writer; the WAL and its containing directory are synced by `open`.
    for (depth, parent) in path.ancestors().skip(1).enumerate() {
        match open_directory(parent) {
            Ok(directory) => directory.sync_all()?,
            // Mobile apps can traverse system directories outside their container
            // without being allowed to open them. Always sync at least the parent
            // and every directory containing a name created during this open.
            Err(error)
                if cfg!(any(target_os = "android", target_os = "ios"))
                    && error.kind() == io::ErrorKind::PermissionDenied
                    && depth >= missing.len().max(1) =>
            {
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(path)
}

#[cfg(test)]
#[path = "../tests/unit/journal.rs"]
mod tests;
