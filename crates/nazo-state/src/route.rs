//! The on-disk root selects the backend for the lifetime of a store. Creation
//! of an extent root is decided by the opener only for a new directory.
use crate::{
    commit::Committer as Original,
    journal::{self, Journal},
    prefix::Prefix,
};
use serde::Serialize;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
pub(crate) enum RetiredJournal<'a> {
    Original(File),
    Parallel(crate::prefix::RetiredGeneration<'a>),
}

impl RetiredJournal<'_> {
    pub(crate) fn remove(self) -> io::Result<()> {
        match self {
            Self::Original(old) => {
                #[cfg(target_os = "linux")]
                retire_unlinked([Some(old), None]);
                #[cfg(not(target_os = "linux"))]
                drop(old);
                Ok(())
            }
            Self::Parallel(old) => old.remove(),
        }
    }
}

const LARGE_FILE: u64 = 64 << 20;
// Bound time spent in a single kernel call before yielding to foreground work.
const RETIRE_CHUNK: usize = 8 << 20;

// Only the detached generation is eligible. A surviving hard link may
// still be in use, so leave its page cache alone. Advice never gates close.
fn retire_file(file: File, mut discard: impl FnMut(std::os::fd::BorrowedFd<'_>, u64, u64) -> bool) {
    use std::os::{fd::AsFd, unix::fs::MetadataExt};
    let Ok(meta) = file.metadata() else { return };
    if !meta.is_file() || meta.nlink() != 0 || meta.len() < LARGE_FILE {
        return;
    }
    for offset in (0..meta.len()).step_by(RETIRE_CHUNK) {
        let len = (meta.len() - offset).min(RETIRE_CHUNK as u64);
        let advised = discard(file.as_fd(), offset, len);
        #[cfg(test)]
        crate::journal::fixed::tests::at("discarding").unwrap();
        if !advised {
            break;
        }
        std::thread::yield_now();
    }
}

// Linux can spend hundreds of milliseconds reclaiming an unlinked WAL on
// final close. The replacement and its directory are already durable here.
// Bound outstanding disk space to one retired generation per process. Small files,
// simultaneous retirements and thread creation failures close on the caller.
#[cfg(target_os = "linux")]
pub(crate) fn retire_unlinked(files: [Option<File>; 2]) {
    use std::sync::atomic::{AtomicBool, Ordering};

    static BUSY: AtomicBool = AtomicBool::new(false);
    struct Permit;
    impl Drop for Permit {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }

    if !files
        .iter()
        .flatten()
        .any(|file| file.metadata().is_ok_and(|meta| meta.len() >= LARGE_FILE))
        || BUSY.swap(true, Ordering::Acquire)
    {
        return;
    }
    let permit = Permit;
    // A failed spawn drops the closure, including the files and permit.
    let _ = std::thread::Builder::new()
        .name("nazo-wal-close".into())
        .spawn(move || {
            #[cfg(test)]
            crate::journal::fixed::tests::before_close(&files);
            nazo_linux_io::background_retirement();
            for file in files.into_iter().flatten() {
                retire_file(file, nazo_linux_io::discard_pages);
            }
            drop(permit);
        });
}

pub(crate) enum Committer<const SYNC: bool> {
    Original(Original<SYNC>),
    Parallel(Box<Prefix>),
}
impl<const SYNC: bool> Committer<SYNC> {
    pub(crate) fn open_frames<const ORDINARY_ONLY: bool>(
        dir: &Path,
        parallel_if_new: bool,
        mut replay: crate::durable::Recovery<'_>,
    ) -> io::Result<(Self, bool)> {
        let (path, lock) = journal::lock_directory(dir)?;
        let choose = match File::open(path.join("state.wal")) {
            Ok(mut f) => {
                let mut header = [0; 8];
                if let Err(e) = f.read_exact(&mut header) {
                    return Err(if e.kind() == io::ErrorKind::UnexpectedEof {
                        io::Error::new(io::ErrorKind::InvalidData, "incomplete journal header")
                    } else {
                        e
                    });
                }
                if header == *crate::prefix::MAGIC {
                    if ORDINARY_ONLY {
                        return Err(io::Error::new(
                            io::ErrorKind::Unsupported,
                            "publish-before-I/O requires an ordinary WAL",
                        ));
                    }
                    true
                } else {
                    if has_extent_files(&path)? {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "extent files without their root",
                        ));
                    }
                    false
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if has_extent_files(&path)? {
                    if ORDINARY_ONLY {
                        return Err(io::Error::new(
                            io::ErrorKind::Unsupported,
                            "extent files cannot be opened for publish-before-I/O",
                        ));
                    }
                    crate::prefix::discard_unpublished_empty_lanes(&path)?;
                }
                parallel_if_new
            }
            Err(e) => return Err(e),
        };
        if choose {
            Prefix::open_locked(path, lock, |r, n, crc| replay.extent(r, n, crc))
                .map(|prefix| (Self::Parallel(Box::new(prefix)), SYNC))
        } else {
            Journal::open_locked(path, lock, |file| replay.ordinary(file)).map(|j| {
                let overlap = !ORDINARY_ONLY && SYNC && !j.memory_filesystem();
                (Self::Original(Original::new(j)), overlap)
            })
        }
    }
    pub(crate) fn frame_prefix_len(&self) -> usize {
        if !SYNC && matches!(self, Self::Parallel(_)) {
            crate::prefix::HEAD
        } else {
            0
        }
    }
    pub(crate) fn encode(
        &self,
        operations: &(impl Serialize + ?Sized),
    ) -> Result<Vec<u8>, postcard::Error> {
        let prefix = self.frame_prefix_len();
        // Small logical deltas consist of many tiny serialized fields.
        // Reserve a cache line once instead of growing at 8/16/32 bytes.
        let mut frame = Vec::with_capacity(prefix + 64);
        frame.resize(prefix, 0);
        postcard::to_extend(operations, frame)
    }
    pub(crate) fn append(&self, b: Vec<u8>) -> io::Result<()> {
        match self {
            Self::Original(c) => c.append(b),
            Self::Parallel(p) => {
                if SYNC {
                    p.append_sync(&b)
                } else {
                    p.write_plain(b)
                }
            }
        }
    }
    #[cfg(feature = "fixed-clock")]
    pub(crate) fn append_frames(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        match self {
            Self::Original(c) => c.append_frames(frames),
            Self::Parallel(_) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "not a single WAL",
            )),
        }
    }

    pub(crate) fn append_ordered(&self, frames: Vec<Vec<u8>>) -> io::Result<()> {
        match self {
            Self::Original(c) => c.append_ordered(frames),
            Self::Parallel(prefix) if SYNC && frames.len() >= 2 => {
                prefix.append_group(frames.iter().map(Vec::as_slice))
            }
            Self::Parallel(prefix) => {
                for (i, frame) in frames.into_iter().enumerate() {
                    if let Err(error) = self.append(frame) {
                        // Earlier frames may already be complete although the
                        // caller cannot publish this group. This includes a
                        // later admission failure (e.g. ticket exhaustion).
                        if i != 0 {
                            prefix.fence();
                        }
                        return Err(error);
                    }
                }
                Ok(())
            }
        }
    }

    pub(crate) fn is_ordinary(&self) -> bool {
        matches!(self, Self::Original(_))
    }

    pub(crate) fn fence(&self) {
        match self {
            Self::Original(journal) => journal.fence(),
            Self::Parallel(journal) => journal.fence(),
        }
    }
    pub(crate) fn is_failed(&self) -> bool {
        match self {
            Self::Original(c) => c.is_failed(),
            Self::Parallel(p) => p.failed(),
        }
    }
    pub(crate) fn written_prefix(&self) -> io::Result<u64> {
        match self {
            Self::Original(c) => c.written_prefix(),
            Self::Parallel(p) => p.written(),
        }
    }
    pub(crate) fn sync_prefix(&self) -> io::Result<()> {
        match self {
            Self::Original(c) => c.sync_prefix(),
            Self::Parallel(p) => p.barrier(),
        }
    }
    pub(crate) fn checkpoint(
        &self,
        b: &mut journal::SnapshotPayload<'_>,
    ) -> io::Result<RetiredJournal<'_>> {
        match self {
            Self::Original(c) => c.checkpoint(b).map(RetiredJournal::Original),
            Self::Parallel(p) => p.snapshot(b).map(RetiredJournal::Parallel),
        }
    }
    #[cfg(test)]
    pub(crate) fn new(j: Journal) -> Self {
        Self::Original(Original::new(j))
    }
}

fn has_extent_files(path: &Path) -> io::Result<bool> {
    for item in std::fs::read_dir(path)? {
        let name = item?.file_name();
        let Some(tail) = name.to_str().and_then(|s| s.strip_prefix("p256-")) else {
            continue;
        };
        if let Some((generation, suffix)) = tail.split_at_checked(16)
            && generation.bytes().all(|b| b.is_ascii_hexdigit())
            && (suffix == ".write"
                || matches!(
                    suffix.as_bytes(),
                    [b'-', b'0'..=b'3', b'.', b'd', b'a', b't', b'a']
                        | [b'-', b'0'..=b'3', b'.', b'p', b'r', b'o', b'o', b'f']
                ))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
#[path = "../tests/unit/retire.rs"]
mod retire_tests;
