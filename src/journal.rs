//! A synchronous, single-writer journal. The caller defines the payload format.
//!
//! A successful append has reached `sync_data`. An I/O error makes the outcome
//! uncertain and poisons this handle: close and recover before writing again.
//! Recovery discards only an incomplete final frame, never a checksum failure.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"NZSTATE1";
const FRAME_HEADER_LEN: usize = 20;
const WAL_NAME: &str = "state.wal";
const TEMP_NAME: &str = "checkpoint.tmp";
const LOCK_NAME: &str = ".lock";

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
    magic: &'static [u8; 8],
    #[cfg(test)]
    syncs: usize,
}

impl Journal {
    pub(crate) fn open(
        dir: &Path,
        replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<Self> {
        let (mut journal, end) = Self::inspect(dir, replay)?;
        journal.finish_open(end)?;
        Ok(journal)
    }

    #[cfg(feature = "command-aof")]
    pub(crate) fn index_aof(
        dir: &Path,
        mut index: impl FnMut(u64, &[u8]) -> io::Result<()>,
    ) -> io::Result<(Self, u64)> {
        let (mut journal, created) = Self::lock_open_magic(dir, b"NZAOF002")?;
        if created {
            return Ok((journal, MAGIC.len() as u64));
        }
        let length = journal.file.metadata()?.len();
        let mut frames =
            FrameReader::new(BufReader::new(&mut journal.file), length, journal.magic)?;
        loop {
            let frame_start = frames.valid_end();
            let Some(payload) = frames.next()? else { break };
            index(frame_start + FRAME_HEADER_LEN as u64, payload)?;
        }
        let end = frames.valid_end();
        Ok((journal, end))
    }

    /// Read a range already verified by the index pass, under the same file lock.
    #[cfg(feature = "command-aof")]
    pub(crate) fn read_indexed(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(buf)
    }

    /// Hold the writer lock and scan complete frames without changing the tail.
    pub(crate) fn inspect(
        dir: &Path,
        mut replay: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<(Self, u64)> {
        let (mut journal, created) = Self::lock_open(dir)?;
        let end = if created {
            MAGIC.len() as u64
        } else {
            scan(&mut journal.file, journal.magic, &mut replay)?
        };
        Ok((journal, end))
    }

    pub(crate) fn lock_open(dir: &Path) -> io::Result<(Self, bool)> {
        Self::lock_open_magic(dir, MAGIC)
    }

    fn lock_open_magic(dir: &Path, magic: &'static [u8; 8]) -> io::Result<(Self, bool)> {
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
        let (file, created) = match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&wal_path)
        {
            Ok(mut file) => {
                file.write_all(magic)?;
                (file, true)
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let file = OpenOptions::new().read(true).write(true).open(&wal_path)?;
                (file, false)
            }
            Err(error) => return Err(error),
        };
        Ok((
            Self {
                file,
                directory,
                path,
                _lock: lock,
                poisoned: false,
                magic,
                #[cfg(test)]
                syncs: 0,
            },
            created,
        ))
    }

    pub(crate) fn finish_open(&mut self, end: u64) -> io::Result<()> {
        let length = self.file.metadata()?.len();
        if end > length {
            return Err(invalid("journal was shortened during recovery"));
        }
        if end != length {
            self.file.set_len(end)?;
        }
        self.file.seek(SeekFrom::Start(end))?;
        self.file.sync_all()?;
        // A preceding failed open may have created a WAL before syncing its directory.
        self.directory.sync_all()
    }

    /// Append one atomic frame. An error may still have reached stable storage.
    #[cfg(test)]
    pub(crate) fn append(&mut self, payload: &[u8]) -> io::Result<()> {
        self.append_batch(std::iter::once(payload))
    }

    /// Keep each transaction in its own frame, then synchronize the entire batch.
    /// Callers may acknowledge only after this method returns success.
    pub(crate) fn append_batch<'a>(
        &mut self,
        payloads: impl IntoIterator<Item = &'a [u8]>,
    ) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        for payload in payloads {
            write_frame(&mut self.file, payload)?;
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
        replacement.write_all(self.magic)?;
        write_frame(&mut replacement, payload)?;
        replacement.sync_all()?;
        fs::rename(&temp_path, self.path.join(WAL_NAME))?;
        self.directory.sync_all()?;
        self.file = replacement;
        self.poisoned = false;
        Ok(())
    }

    /// Read the already recovered journal without changing its append offset.
    /// The caller must retain ownership and exclude new appends while iterating.
    #[cfg(feature = "worker-wal")]
    pub(crate) fn frames(&self) -> io::Result<FrameReader<BufReader<File>>> {
        let file = File::open(self.path.join(WAL_NAME))?;
        let length = file.metadata()?.len();
        FrameReader::new(BufReader::new(file), length, self.magic)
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

fn write_frame(file: &mut File, payload: &[u8]) -> io::Result<()> {
    let length = payload.len() as u64;
    let mut header = [0; FRAME_HEADER_LEN];
    header[..8].copy_from_slice(&length.to_le_bytes());
    header[8..16].copy_from_slice(&(!length).to_le_bytes());
    header[16..].copy_from_slice(&crc32fast::hash(payload).to_le_bytes());
    file.write_all(&header)?;
    file.write_all(payload)
}

fn scan(
    file: &mut File,
    magic: &[u8; 8],
    replay: &mut impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<u64> {
    let length = file.metadata()?.len();
    let mut frames = FrameReader::new(BufReader::new(&mut *file), length, magic)?;
    while let Some(payload) = frames.next()? {
        replay(payload)?;
    }
    Ok(frames.valid_end())
}

/// One checked frame buffer. Both ordinary recovery and parallel-journal merge
/// use the same corruption and incomplete-final-frame rules.
pub(crate) struct FrameReader<R> {
    reader: R,
    length: u64,
    valid_end: u64,
    payload: Vec<u8>,
    finished: bool,
}

impl<R: Read> FrameReader<R> {
    pub(crate) fn valid_end(&self) -> u64 {
        self.valid_end
    }

    fn new(mut reader: R, length: u64, expected_magic: &[u8; 8]) -> io::Result<Self> {
        let mut magic = [0; MAGIC.len()];
        if length < MAGIC.len() as u64 {
            return Err(invalid("incomplete journal header"));
        }
        reader.read_exact(&mut magic)?;
        if &magic != expected_magic {
            return Err(invalid("invalid journal magic or version"));
        }
        Ok(Self {
            reader,
            length,
            valid_end: MAGIC.len() as u64,
            payload: Vec::new(),
            finished: false,
        })
    }

    #[cfg(feature = "worker-wal")]
    pub(crate) fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub(crate) fn next(&mut self) -> io::Result<Option<&[u8]>> {
        if self.finished || self.valid_end == self.length {
            return Ok(None);
        }
        let remaining = self.length - self.valid_end;
        if remaining < FRAME_HEADER_LEN as u64 {
            self.finished = true;
            return Ok(None);
        }
        let mut header = [0; FRAME_HEADER_LEN];
        self.reader.read_exact(&mut header)?;
        let frame_length = u64::from_le_bytes(header[..8].try_into().unwrap());
        let inverted_length = u64::from_le_bytes(header[8..16].try_into().unwrap());
        if frame_length != !inverted_length {
            return Err(invalid("journal frame length checksum mismatch"));
        }
        if frame_length > remaining - FRAME_HEADER_LEN as u64 {
            self.finished = true;
            return Ok(None);
        }
        let payload_length = usize::try_from(frame_length)
            .map_err(|_| invalid("journal frame does not fit this address space"))?;
        self.payload.resize(payload_length, 0);
        self.reader.read_exact(&mut self.payload)?;
        let checksum = u32::from_le_bytes(header[16..].try_into().unwrap());
        if crc32fast::hash(&self.payload) != checksum {
            return Err(invalid("journal frame checksum mismatch"));
        }
        self.valid_end += FRAME_HEADER_LEN as u64 + frame_length;
        Ok(Some(&self.payload))
    }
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
    }
    let path = fs::canonicalize(path)?;
    // An earlier open can stop after mkdir but before syncing its parent. On
    // retry that directory already exists, so `missing` cannot establish which
    // names are durable. Re-establish the ancestor chain before returning a
    // writer; the WAL and its containing directory are synced by `open`.
    for parent in path.ancestors().skip(1) {
        File::open(parent)?.sync_all()?;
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
