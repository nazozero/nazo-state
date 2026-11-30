//! A synchronous, single-writer journal. The caller defines the payload format.
//!
//! A successful append has reached `sync_data`. An I/O error makes the outcome
//! uncertain and poisons this handle: close and recover before writing again.
//! Recovery discards only an incomplete final frame, never a checksum failure.

use postcard::ser_flavors::{AllocVec, Flavor};
use serde::Serialize;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, IoSlice, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"NZSTATE1";
const FRAME_HEADER_LEN: usize = 20;
// Only group frames already ready to write. Each owns its header and payload,
// so no concatenation, batching delay or larger transaction is required.
const WRITE_BATCH_FRAMES: usize = 4;
const WAL_NAME: &str = "state.wal";
const TEMP_NAME: &str = "checkpoint.tmp";
const LOCK_NAME: &str = ".lock";

/// A complete frame, prepared before entering the single-writer journal path.
/// Keeping the bytes private prevents appending an unframed payload by mistake.
pub(crate) struct PreparedFrame(Vec<u8>);

impl PreparedFrame {
    pub(crate) fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Self, postcard::Error> {
        let mut buffer = AllocVec::new();
        buffer.try_extend(&[0; FRAME_HEADER_LEN])?;
        let mut bytes = postcard::serialize_with_flavor(value, buffer)?;
        let header = frame_header(&bytes[FRAME_HEADER_LEN..]);
        bytes[..FRAME_HEADER_LEN].copy_from_slice(&header);
        Ok(Self(bytes))
    }

    #[cfg(test)]
    pub(crate) fn from_payload(payload: &[u8]) -> Self {
        let mut bytes = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
        bytes.extend_from_slice(&frame_header(payload));
        bytes.extend_from_slice(payload);
        Self(bytes)
    }
}

// A separately owned, explicitly released file lock. On Unix a fork or dup can
// temporarily retain the open file description after our File is closed.
// Release only locks we successfully acquired, including on open/replay errors.
struct DirectoryLock(File);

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
    #[cfg(test)]
    syncs: usize,
}

impl Journal {
    pub(crate) fn open(
        dir: &Path,
        mut replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let path = create_directory(dir)?;
        let directory = File::open(&path)?;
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
                recover(&mut file, &mut replay)?;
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
            #[cfg(test)]
            syncs: 0,
        })
    }

    /// Append one atomic frame. An error may still have reached stable storage.
    #[cfg(test)]
    pub(crate) fn append(&mut self, payload: &[u8]) -> io::Result<()> {
        self.append_batch(std::iter::once(payload))
    }

    #[cfg(test)]
    pub(crate) fn append_batch<'a>(
        &mut self,
        payloads: impl IntoIterator<Item = &'a [u8]>,
    ) -> io::Result<()> {
        let frames: Vec<_> = payloads
            .into_iter()
            .map(PreparedFrame::from_payload)
            .collect();
        self.append_frames(&frames)
    }

    /// Keep each transaction in its own frame, then synchronize the entire batch.
    /// Callers may acknowledge only after this method returns success.
    pub(crate) fn append_frames<'a>(
        &mut self,
        frames: impl IntoIterator<Item = &'a PreparedFrame>,
    ) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        let mut frames = frames.into_iter();
        loop {
            let mut slices = [IoSlice::new(&[]); WRITE_BATCH_FRAMES];
            let mut count = 0;
            for slice in &mut slices {
                let Some(frame) = frames.next() else {
                    break;
                };
                *slice = IoSlice::new(&frame.0);
                count += 1;
            }
            if count == 0 {
                break;
            }
            if count == 1 {
                self.file.write_all(&slices[0])?;
            } else {
                write_slices(&mut self.file, &mut slices[..count])?;
            }
            if count < WRITE_BATCH_FRAMES {
                break;
            }
        }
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

    /// Replace the journal by one caller-provided snapshot frame.
    ///
    /// The caller must exclude concurrent logical writes and construct a snapshot
    /// of all committed state. The same directory lock remains held throughout.
    pub(crate) fn checkpoint(&mut self, payload: &[u8]) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        let temp_path = self.path.join(TEMP_NAME);
        let mut replacement = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp_path)?;
        replacement.write_all(MAGIC)?;
        write_frame(&mut replacement, payload)?;
        replacement.sync_all()?;
        fs::rename(&temp_path, self.path.join(WAL_NAME))?;
        self.directory.sync_all()?;
        self.file = replacement;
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

fn frame_header(payload: &[u8]) -> [u8; FRAME_HEADER_LEN] {
    let length = payload.len() as u64;
    let mut header = [0; FRAME_HEADER_LEN];
    header[..8].copy_from_slice(&length.to_le_bytes());
    header[8..16].copy_from_slice(&(!length).to_le_bytes());
    header[16..].copy_from_slice(&crc32fast::hash(payload).to_le_bytes());
    header
}

fn write_frame(file: &mut File, payload: &[u8]) -> io::Result<()> {
    let header = frame_header(payload);
    write_slices(file, &mut [IoSlice::new(&header), IoSlice::new(payload)])
}

fn write_slices(file: &mut File, mut remaining: &mut [IoSlice<'_>]) -> io::Result<()> {
    // One syscall on the normal path, without copying the serialized payload.
    // A vectored write may stop inside either slice; only advance bytes actually
    // written. The enclosing append/checkpoint retains the sync and poison rules.
    while !remaining.is_empty() {
        match file.write_vectored(remaining) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => IoSlice::advance_slices(&mut remaining, written),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn recover(file: &mut File, replay: &mut impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let length = file.metadata()?.len();
    let mut reader = BufReader::new(&mut *file);
    let mut magic = [0; MAGIC.len()];
    if length < MAGIC.len() as u64 {
        return Err(invalid("incomplete journal header"));
    }
    reader.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("invalid journal magic or version"));
    }

    let mut valid_end = MAGIC.len() as u64;
    let mut payload = Vec::new();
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
        payload.resize(payload_length, 0);
        reader.read_exact(&mut payload)?;
        let checksum = u32::from_le_bytes(header[16..].try_into().unwrap());
        if crc32fast::hash(&payload) != checksum {
            return Err(invalid("journal frame checksum mismatch"));
        }
        replay(&payload)?;
        valid_end += FRAME_HEADER_LEN as u64 + frame_length;
    }
    drop(reader);
    if valid_end != length {
        file.set_len(valid_end)?;
    }
    Ok(())
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Sync new directory names as well as their eventual contents. This matters
/// when open creates a nested path and the machine loses power immediately.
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
        File::open(new_directory.parent().unwrap())?.sync_all()?;
    }
    fs::canonicalize(path)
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
    fn prepared_frames_preserve_legacy_payload_bytes() {
        fn check<T: Serialize + ?Sized>(value: &T) {
            let payload = postcard::to_stdvec(value).unwrap();
            let frame = PreparedFrame::encode(value).unwrap();
            let directory = TestDirectory::new();
            let mut journal = directory.open();
            journal.append_frames(std::iter::once(&frame)).unwrap();
            drop(journal);
            let mut expected = MAGIC.to_vec();
            expected.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            expected.extend_from_slice(&(!(payload.len() as u64)).to_le_bytes());
            expected.extend_from_slice(&crc32fast::hash(&payload).to_le_bytes());
            expected.extend_from_slice(&payload);
            assert_eq!(fs::read(directory.wal()).unwrap(), expected);
            assert_eq!(directory.replay().unwrap(), [payload]);
        }
        check(&());
        check(&(u64::MAX, "native state", [0u8, 255], Some(2u64)));
        for length in [0, 1, 64, 127, 128, 4096, 16384] {
            check(&vec![42u8; length]);
        }
    }

    #[test]
    fn prepared_frame_serializes_once_before_submission() {
        struct Counted<'a>(&'a AtomicU64);
        impl Serialize for Counted<'_> {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                self.0.fetch_add(1, Ordering::Relaxed);
                serializer.serialize_u64(123)
            }
        }
        let calls = AtomicU64::new(0);
        let frame = PreparedFrame::encode(&Counted(&calls)).unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        let directory = TestDirectory::new();
        let mut journal = directory.open();
        journal.append_frames(std::iter::once(&frame)).unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        drop(journal);
        assert_eq!(directory.replay().unwrap(), [vec![123]]);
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
        for bytes in [b"".as_slice(), b"NZSTATE", b"NZSTATE2"] {
            fs::write(dir.wal(), bytes).unwrap();
            assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
        }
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
        journal.checkpoint(b"snapshot").unwrap();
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
        journal.checkpoint(b"replacement").unwrap();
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
        assert!(journal.checkpoint(b"must not continue").is_err());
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
        assert!(journal.checkpoint(b"fail").is_err());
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
        assert!(journal.checkpoint(b"fail").is_err());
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
