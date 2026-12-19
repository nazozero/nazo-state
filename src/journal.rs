//! A synchronous, single-writer journal. The caller defines the payload format.
//!
//! Append writes whole frames; its compile-time policy optionally adds `sync_data`.
//! An explicit barrier synchronizes previously written frames. An I/O error makes the outcome
//! uncertain and poisons this handle: close and recover before writing again.
//! Recovery discards only an incomplete final frame, never a checksum failure.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"NZSTWAL2";
const FRAME_HEADER_LEN: usize = 20;
// A short Write frame uses this much staging space on the I/O leader's
// stack, independent of queue length.
const SMALL_FRAME: usize = 128;
pub(crate) const SMALL_PAYLOAD: usize = SMALL_FRAME - FRAME_HEADER_LEN;
const WAL_NAME: &str = "state.wal";
const TEMP_NAME: &str = "checkpoint.tmp";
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
    directory: File,
    path: PathBuf,
    // Keep a separate inode locked while checkpoint replaces the WAL inode.
    _lock: DirectoryLock,
    poisoned: bool,
    gathered: Option<Box<[u8; 32768]>>,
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
        let directory = open_directory(&path)?;
        let wal_path = path.join(WAL_NAME);
        let mut file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&wal_path)
        {
            Ok(mut file) => {
                file.write_all(MAGIC)?;
                file
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let mut file = OpenOptions::new().read(true).write(true).open(&wal_path)?;
                if let Some(valid_end) = replay(&mut file)? {
                    file.set_len(valid_end)?;
                }
                file
            }
            Err(error) => return Err(error),
        };
        file.seek(SeekFrom::End(0))?;
        file.sync_all()?;
        // Also sync on reopen: a preceding failed open may have created a valid
        // WAL but failed before making its directory entry durable.
        directory.sync_all()?;
        Ok(Self {
            file,
            directory,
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

    pub(crate) fn append_batch_with_sync<const SYNC: bool>(
        &mut self,
        payloads: impl IntoIterator<Item = impl AsRef<[u8]>>,
    ) -> io::Result<()> {
        self.append_with_sync::<SYNC>(|file| {
            for payload in payloads {
                write_frame::<SYNC>(file, payload.as_ref())?;
            }
            Ok(())
        })
    }

    // Explicit ordered groups may gather writes. Ordinary concurrent callers
    // keep their established frame I/O while sharing the same final barrier.
    pub(crate) fn append_buffered_frame<const SYNC: bool>(
        &mut self,
        payload: &[u8],
    ) -> io::Result<()> {
        self.append_with_sync::<SYNC>(|file| write_small(file, payload))
    }

    // Linux accepts 1024 iovecs. Each WAL frame uses a header and a body.
    pub(crate) fn append_gathered<'a, const SYNC: bool>(
        &mut self,
        mut frames: impl Iterator<Item = &'a Vec<u8>>,
    ) -> io::Result<()> {
        if SYNC {
            return self.append_with_sync::<SYNC>(|file| {
                write_group(
                    file,
                    frames,
                    if cfg!(target_os = "linux") { 512 } else { 16 },
                )
            });
        }
        // Small records amortize one kernel copy over many WAL frames.
        // Large payloads still use vectored I/O without an extra copy.
        let mut buffer = self.gathered.take();
        let result = self.append_with_sync::<SYNC>(|file| {
            let mut used = 0;
            for frame in frames.by_ref() {
                let len = FRAME_HEADER_LEN + frame.len();
                if len > 512 {
                    if let Some(bytes) = &buffer {
                        file.write_all(&bytes[..used])?;
                    }
                    return write_group(
                        file,
                        std::iter::once(frame).chain(frames),
                        if cfg!(target_os = "linux") { 64 } else { 16 },
                    );
                }
                let scratch = buffer.get_or_insert_with(|| Box::new([0; 32768]));
                if used + len > scratch.len() {
                    file.write_all(&scratch[..used])?;
                    used = 0;
                }
                scratch[used..used + FRAME_HEADER_LEN].copy_from_slice(&frame_header(frame));
                scratch[used + FRAME_HEADER_LEN..used + len].copy_from_slice(frame);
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

    pub(crate) fn append_segments<'a, const SYNC: bool>(
        &mut self,
        segments: impl Iterator<Item = (&'a [Vec<u8>], bool)>,
    ) -> io::Result<()> {
        self.append_with_sync::<SYNC>(|file| {
            for (frames, ordered) in segments {
                if ordered && frames.len() > 1 {
                    write_group(file, frames.iter(), 16)?;
                } else {
                    for payload in frames {
                        write_frame::<SYNC>(file, payload)?;
                    }
                }
            }
            Ok(())
        })
    }

    fn append_with_sync<const SYNC: bool>(
        &mut self,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        write(&mut self.file)?;
        if SYNC {
            self.file.sync_data()?;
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
    pub(crate) fn sync_count(&self) -> usize {
        self.syncs
    }

    #[cfg(test)]
    pub(crate) fn fail_writes(&mut self) {
        // Real read-only descriptor, not an alternate storage implementation.
        self.file = File::open(self.path.join(WAL_NAME)).unwrap();
    }

    pub(crate) fn checkpoint_path(&self) -> PathBuf {
        self.path.join(TEMP_NAME)
    }

    /// Write and sync only the unpublished inode. A barrier on the active WAL
    /// can proceed independently until the caller takes ownership for rename.
    pub(crate) fn prepare_checkpoint(
        path: &Path,
        payload: &mut SnapshotPayload<'_>,
    ) -> io::Result<File> {
        let mut replacement = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        replacement.write_all(MAGIC)?;
        write_snapshot_frame(&mut replacement, payload, frame_header_from_parts)?;
        replacement.sync_all()?;
        Ok(replacement)
    }

    pub(crate) fn publish_checkpoint(
        &mut self,
        path: &Path,
        replacement: File,
    ) -> io::Result<File> {
        self.check_healthy()?;
        self.poisoned = true;
        fs::rename(path, self.path.join(WAL_NAME))?;
        self.directory.sync_all()?;
        let old = std::mem::replace(&mut self.file, replacement);
        self.poisoned = false;
        Ok(old)
    }

    #[cfg(test)]
    fn checkpoint(&mut self, payload: &mut SnapshotPayload<'_>) -> io::Result<()> {
        self.check_healthy()?;
        let path = self.checkpoint_path();
        let replacement =
            Self::prepare_checkpoint(&path, payload).inspect_err(|_| self.poisoned = true)?;
        self.publish_checkpoint(&path, replacement).map(drop)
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

fn frame_header(payload: &[u8]) -> [u8; FRAME_HEADER_LEN] {
    frame_header_from_parts(payload.len() as u64, crc32fast::hash(payload))
}

fn frame_header_from_parts(length: u64, checksum: u32) -> [u8; FRAME_HEADER_LEN] {
    let mut header = [0; FRAME_HEADER_LEN];
    header[..8].copy_from_slice(&length.to_le_bytes());
    header[8..16].copy_from_slice(&(!length).to_le_bytes());
    header[16..].copy_from_slice(&checksum.to_le_bytes());
    header
}

// Both WAL formats publish a fresh file after the complete checkpoint is synced.
// This private temporary file can be backpatched without changing the on-disk header.
pub(crate) type SnapshotPayload<'a> = dyn FnMut(&mut File) -> io::Result<(u64, u32)> + 'a;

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
fn write_group<T: AsRef<[u8]>>(
    file: &mut impl Write,
    mut payloads: impl Iterator<Item = T>,
    max_frames: usize,
) -> io::Result<()> {
    use io::IoSlice;
    use smallvec::SmallVec;
    loop {
        let group: SmallVec<[T; 16]> = payloads.by_ref().take(max_frames).collect();
        if group.is_empty() {
            return Ok(());
        }
        // On Windows one IoSlice cannot exceed ULONG_MAX. Keep the public
        // embedded API usable even for a frame larger than that limit.
        #[cfg(windows)]
        if group.iter().any(|p| p.as_ref().len() > u32::MAX as usize) {
            for payload in &group {
                file.write_all(&frame_header(payload.as_ref()))?;
                file.write_all(payload.as_ref())?;
            }
            continue;
        }
        let headers: SmallVec<[_; 16]> = group.iter().map(|p| frame_header(p.as_ref())).collect();
        let mut slices = SmallVec::<[IoSlice<'_>; 32]>::with_capacity(2 * group.len());
        for (header, payload) in headers.iter().zip(&group) {
            slices.push(IoSlice::new(header));
            slices.push(IoSlice::new(payload.as_ref()));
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

fn write_small(file: &mut File, payload: &[u8]) -> io::Result<()> {
    let mut frame = [0; SMALL_FRAME];
    let end = FRAME_HEADER_LEN + payload.len();
    frame[..FRAME_HEADER_LEN].copy_from_slice(&frame_header(payload));
    frame[FRAME_HEADER_LEN..end].copy_from_slice(payload);
    file.write_all(&frame[..end])
}

pub(crate) fn scan(
    file: &mut File,
    length: u64,
    frame: &mut impl FnMut(&mut BufReader<&mut File>, usize, u32, u64) -> io::Result<()>,
) -> io::Result<Option<u64>> {
    let capacity = length.clamp(1, 32 * 1024) as usize;
    let mut reader = BufReader::with_capacity(capacity, file);
    let mut magic = [0; MAGIC.len()];
    if length < MAGIC.len() as u64 {
        return Err(invalid("incomplete journal header"));
    }
    reader.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("invalid journal magic or version"));
    }

    let mut valid_end = MAGIC.len() as u64;
    while valid_end < length {
        let remaining = length - valid_end;
        if remaining < FRAME_HEADER_LEN as u64 {
            break;
        }
        let mut header = [0; FRAME_HEADER_LEN];
        reader.read_exact(&mut header)?;
        let frame_length = u64::from_le_bytes(header[..8].try_into().unwrap());
        let inverted_length = u64::from_le_bytes(header[8..16].try_into().unwrap());
        if frame_length != !inverted_length {
            return Err(invalid("journal frame length checksum mismatch"));
        }
        if frame_length > remaining - FRAME_HEADER_LEN as u64 {
            break;
        }
        let payload_length = usize::try_from(frame_length)
            .map_err(|_| invalid("journal frame does not fit this address space"))?;
        let checksum = u32::from_le_bytes(header[16..].try_into().unwrap());
        let end = valid_end + FRAME_HEADER_LEN as u64 + frame_length;
        frame(&mut reader, payload_length, checksum, end)?;
        valid_end = end;
    }
    Ok((valid_end != length).then_some(valid_end))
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

fn open_directory(path: &Path) -> io::Result<File> {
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
    for parent in path.ancestors().skip(1) {
        open_directory(parent)?.sync_all()?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
            Self(parent.join(format!("nazo-journal-{}-{id}", std::process::id())))
        }

        fn wal(&self) -> PathBuf {
            self.0.join(WAL_NAME)
        }

        fn open(&self) -> Journal {
            Journal::open(&self.0, |_| Ok(())).unwrap()
        }

        fn replay(&self) -> io::Result<Vec<Vec<u8>>> {
            let mut frames = Vec::new();
            let _journal = Journal::open(&self.0, |payload| {
                frames.push(payload.to_vec());
                Ok(())
            })?;
            Ok(frames)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn append_replays_each_frame_including_empty_payload() {
        let dir = TestDirectory::new();
        {
            let mut journal = dir.open();
            journal.append(b"first").unwrap();
            journal.append(b"").unwrap();
            journal.append(b"last").unwrap();
        }
        assert_eq!(
            dir.replay().unwrap(),
            [b"first".to_vec(), vec![], b"last".to_vec()]
        );
    }

    #[test]
    fn gathered_short_and_interrupted_writes_cross_frame_and_chunk_boundaries() {
        struct Short(Vec<u8>, bool);
        impl Write for Short {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let len = data.len().min(7);
                self.0.extend_from_slice(&data[..len]);
                Ok(len)
            }
            fn write_vectored(&mut self, parts: &[io::IoSlice<'_>]) -> io::Result<usize> {
                self.1 = !self.1;
                if self.1 {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let bytes = parts.iter().flat_map(|p| p.iter()).take(11).copied();
                let before = self.0.len();
                self.0.extend(bytes);
                Ok(self.0.len() - before)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let payloads: Vec<_> = (0..35).map(|n| vec![n; (n % 5) as usize]).collect();
        let mut expected = vec![];
        for p in &payloads {
            expected.extend(frame_header(p));
            expected.extend(p);
        }
        let mut short = Short(vec![], false);
        write_group(&mut short, payloads.iter(), 16).unwrap();
        assert_eq!(short.0, expected);
    }

    #[test]
    fn write_matches_sync_bytes_across_the_stack_frame_boundary() {
        let payloads = [
            0,
            1,
            SMALL_PAYLOAD - 1,
            SMALL_PAYLOAD,
            SMALL_PAYLOAD + 1,
            65536,
        ]
        .map(|len| vec![0xa5; len]);
        let sync_dir = TestDirectory::new();
        let write_dir = TestDirectory::new();
        {
            let mut sync = sync_dir.open();
            let mut write = write_dir.open();
            sync.append_batch(payloads.iter().map(Vec::as_slice))
                .unwrap();
            write.append_batch_with_sync::<false>(&payloads).unwrap();
            assert_eq!(sync.sync_count(), 1);
            assert_eq!(write.sync_count(), 0);
        }
        assert_eq!(
            fs::read(sync_dir.wal()).unwrap(),
            fs::read(write_dir.wal()).unwrap()
        );
        assert_eq!(write_dir.replay().unwrap(), payloads);
    }

    #[test]
    fn batch_keeps_frame_boundaries_and_uses_one_sync() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal
            .append_batch([b"first".as_slice(), b"", b"last"])
            .unwrap();
        assert_eq!(journal.sync_count(), 1);
        drop(journal);
        assert_eq!(
            dir.replay().unwrap(),
            [b"first".to_vec(), vec![], b"last".to_vec()]
        );
    }

    #[test]
    fn truncates_only_incomplete_tail_and_can_append_again() {
        // Every possible cut of the final frame, including its header.
        for tail_length in 1..FRAME_HEADER_LEN + 6 {
            let dir = TestDirectory::new();
            let mut journal = dir.open();
            journal.append(b"good").unwrap();
            let valid_length = journal.file.metadata().unwrap().len();
            journal.append(b"broken").unwrap();
            journal
                .file
                .set_len(valid_length + tail_length as u64)
                .unwrap();
            journal.file.sync_all().unwrap();
            drop(journal);
            assert_eq!(dir.replay().unwrap(), [b"good".to_vec()]);
            assert_eq!(fs::metadata(dir.wal()).unwrap().len(), valid_length);
            let mut journal = dir.open();
            journal.append(b"next").unwrap();
            drop(journal);
            assert_eq!(dir.replay().unwrap(), [b"good".to_vec(), b"next".to_vec()]);
        }
    }

    #[test]
    fn rejects_complete_corrupt_frames_without_truncating() {
        for corrupt_offset in [0, 8, 16, FRAME_HEADER_LEN] {
            let dir = TestDirectory::new();
            let mut journal = dir.open();
            journal.append(b"payload").unwrap();
            drop(journal);
            let mut bytes = fs::read(dir.wal()).unwrap();
            bytes[MAGIC.len() + corrupt_offset] ^= 1;
            fs::write(dir.wal(), &bytes).unwrap();
            assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
        }
    }

    #[test]
    fn rejects_incomplete_or_unknown_file_header() {
        let dir = TestDirectory::new();
        drop(dir.open());
        for bytes in [
            b"".as_slice(),
            &MAGIC[..7],
            b"BADMAGIC",
            b"NZSTWAL1",
            b"NZSTPAR1",
        ] {
            fs::write(dir.wal(), bytes).unwrap();
            assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
        }
    }

    #[test]
    fn an_interrupted_checkpoint_body_preserves_the_published_root() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"committed").unwrap();
        let before = fs::read(dir.wal()).unwrap();
        let err = journal
            .checkpoint(&mut |file| {
                file.write_all(b"partial replacement")?;
                Err(io::Error::from(io::ErrorKind::WriteZero))
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::WriteZero);
        assert!(journal.append(b"later").is_err());
        assert_eq!(fs::read(dir.wal()).unwrap(), before);
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
    }

    #[test]
    fn checkpoint_replaces_history_and_preserves_directory_lock() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"old").unwrap();
        assert_eq!(
            Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        journal
            .checkpoint(&mut crate::journal::snapshot_bytes(b"snapshot"))
            .unwrap();
        assert_eq!(
            Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        journal.append(b"new").unwrap();
        drop(journal);
        assert_eq!(
            dir.replay().unwrap(),
            [b"snapshot".to_vec(), b"new".to_vec()]
        );
    }

    #[cfg(unix)]
    #[test]
    fn dropping_journal_releases_lock_with_duplicated_descriptor() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"committed").unwrap();
        // dup shares the open file description, just as a concurrent fork
        // can before exec closes inherited close-on-exec descriptors.
        let inherited = journal._lock.0.try_clone().unwrap();
        assert_eq!(
            Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(journal);

        let mut frames = Vec::new();
        let journal = Journal::open(&dir.0, |payload| {
            frames.push(payload.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(frames, [b"committed".to_vec()]);
        drop(inherited);
        // Closing the old description cannot unlock the new writer.
        assert_eq!(
            Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
    }

    #[test]
    fn abandoned_checkpoint_does_not_replace_committed_wal() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"committed").unwrap();
        drop(journal);
        fs::write(dir.0.join(TEMP_NAME), b"incomplete checkpoint").unwrap();
        assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
        let mut journal = dir.open();
        journal
            .checkpoint(&mut crate::journal::snapshot_bytes(b"replacement"))
            .unwrap();
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"replacement".to_vec()]);
    }

    #[test]
    fn append_failure_poisons_the_handle() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        // A read-only descriptor makes the actual write fail without a mock I/O layer.
        journal.file = File::open(dir.wal()).unwrap();
        assert!(journal.append(b"fail").is_err());
        journal.file = OpenOptions::new().append(true).open(dir.wal()).unwrap();
        assert!(journal.append(b"must not continue").is_err());
        assert!(
            journal
                .checkpoint(&mut crate::journal::snapshot_bytes(b"must not continue"))
                .is_err()
        );
        drop(journal);
        assert!(dir.replay().unwrap().is_empty());
    }

    #[test]
    fn checkpoint_failure_poisons_the_handle() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"committed").unwrap();
        // A directory at the temporary filename makes creation fail.
        fs::create_dir(dir.0.join(TEMP_NAME)).unwrap();
        assert!(
            journal
                .checkpoint(&mut crate::journal::snapshot_bytes(b"fail"))
                .is_err()
        );
        fs::remove_dir(dir.0.join(TEMP_NAME)).unwrap();
        assert!(journal.append(b"must not continue").is_err());
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
    }

    #[test]
    fn failed_checkpoint_rename_does_not_allow_later_writes() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"committed").unwrap();
        let backup = dir.0.join("saved.wal");
        fs::rename(dir.wal(), &backup).unwrap();
        fs::create_dir(dir.wal()).unwrap();
        assert!(
            journal
                .checkpoint(&mut crate::journal::snapshot_bytes(b"fail"))
                .is_err()
        );
        fs::remove_dir(dir.wal()).unwrap();
        fs::rename(backup, dir.wal()).unwrap();
        assert!(journal.append(b"must not continue").is_err());
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
    }

    #[test]
    fn rejected_replay_releases_lock_and_preserves_wal() {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"first").unwrap();
        drop(journal);
        let length = fs::metadata(dir.wal()).unwrap().len();
        assert!(Journal::open(&dir.0, |_| Err(io::Error::other("rejected payload"))).is_err());
        assert_eq!(fs::metadata(dir.wal()).unwrap().len(), length);
        assert_eq!(dir.replay().unwrap(), [b"first".to_vec()]);
    }

    #[test]
    fn creates_nested_directory() {
        let dir = TestDirectory::new();
        let nested = dir.0.join("nested").join("again");
        let mut journal = Journal::open(&nested, |_| Ok(())).unwrap();
        journal.append(b"nested payload").unwrap();
        drop(journal);
        let mut seen = false;
        let _journal = Journal::open(&nested, |payload| {
            assert_eq!(payload, b"nested payload");
            seen = true;
            Ok(())
        })
        .unwrap();
        assert!(seen);
    }

    #[test]
    #[ignore = "subprocess entrypoint for acknowledged_frames_survive_process_kill"]
    fn crash_writer_subprocess() {
        let dir = PathBuf::from(std::env::var_os("NAZO_JOURNAL_CHILD_DIRECTORY").unwrap());
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        for i in 0u64..64 {
            journal.append(&i.to_le_bytes()).unwrap();
        }
        println!("journal-acknowledged");
        io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn acknowledged_frames_survive_process_kill() {
        let dir = TestDirectory::new();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "journal::tests::crash_writer_subprocess",
                "--nocapture",
            ])
            .env("NAZO_JOURNAL_CHILD_DIRECTORY", &dir.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            assert_ne!(output.read_line(&mut line).unwrap(), 0, "child failed");
            if line.contains("journal-acknowledged") {
                break;
            }
            line.clear();
        }
        assert_eq!(
            Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
        let frames = dir.replay().unwrap();
        assert_eq!(frames.len(), 64);
        for (i, payload) in frames.iter().enumerate() {
            assert_eq!(payload, &(i as u64).to_le_bytes());
        }
    }
}
