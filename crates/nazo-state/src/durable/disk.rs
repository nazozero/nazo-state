//! A disk-resident value log. An upgradable guard serializes blind appends
//! while readers use the previous index. Read-modify-write
//! holds an exclusive guard from its TTL observation through publication.
use super::{WalOp, invalid};
use crate::journal::{self, DirectoryLock, FRAME_HEADER_LEN, WAL_NAME};
use parking_lot::{Mutex, RwLock, RwLockUpgradableReadGuard};
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::time::{Instant, SystemTime};

mod backend;
mod cache;
mod compact;
mod index;
mod maintenance;
mod rows;
#[cfg(feature = "search")]
mod search;
mod transaction;
#[cfg(feature = "key-watch")]
mod watch;

use crate::native::field_expiry::Scheduler;
use index::Index;
use std::sync::Arc;

// Share the root filename so a different engine cannot silently create a
// second database here. Only the frame and record codecs are shared.
const MAGIC: &[u8; 8] = b"NZSTDSK1";

struct State {
    writer: File,
    end: u64,
    check_at: u64,
    index: Index,
    failed: bool,
}

impl State {
    fn install(path: &Path, mut writer: File, index: Index) -> io::Result<Self> {
        let end = writer.seek(SeekFrom::End(0))?;
        journal::open_directory(path)?.sync_all()?;
        Ok(Self {
            writer,
            end,
            // Recovery can discard expired rows before the first sweep.
            check_at: if end > MAGIC.len() as u64 {
                end
            } else {
                maintenance::MIN_LOG
            },
            index,
            failed: false,
        })
    }

    fn healthy(&self) -> io::Result<&Index> {
        if self.failed {
            return Err(io::Error::other("reopen disk store after failed commit"));
        }
        Ok(&self.index)
    }

    fn append(&self, frame: &mut [u8]) -> io::Result<()> {
        journal::seal_frame(frame);
        (&self.writer).write_all(frame)?;
        self.writer.sync_data()
    }

    fn publish(
        &mut self,
        appended: io::Result<()>,
        frame: &[u8],
        clock: Clock,
        notify: bool,
    ) -> io::Result<()> {
        self.failed = true;
        appended?;
        self.index.apply(frame, self.end, clock, notify)?;
        self.end += frame.len() as u64;
        self.failed = false;
        Ok(())
    }
}

/// Synchronously committed embedded backend with a resident key/offset index.
/// Use a dedicated directory. Values are fetched from the file on demand.
/// Use [`Self::compact`] to reclaim old versions. A failed append or sync
/// requires closing all handles and reopening the directory.
pub struct DiskStore {
    state: RwLock<State>,
    dir: PathBuf,
    peak: AtomicUsize,
    compaction: Mutex<()>,
    expiry: Arc<Scheduler>,
    #[cfg(feature = "search")]
    search: crate::native::search::order::Cache,
    _lock: DirectoryLock,
}

impl DiskStore {
    /// Exclusively open a store, verifying frames and trimming only a torn tail.
    pub fn open(dir: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_tiered(dir, 0)
    }

    /// Read through a bounded cache of encoded values. Zero bypasses the cache.
    /// Keys, metadata and in-flight reader snapshots are outside this byte budget.
    pub fn open_tiered(dir: impl AsRef<Path>, cache_bytes: usize) -> io::Result<Self> {
        let (dir, lock) = journal::lock_directory(dir.as_ref())?;
        let path = dir.join(WAL_NAME);
        let expiry = Arc::new(Scheduler::default());
        let (writer, mut index) = match File::options().read(true).write(true).open(&path) {
            Ok(mut file) => {
                let mut index = Index::new(&path, cache_bytes)?;
                index.recover(&mut file, &expiry)?;
                // A crashed compaction cannot supersede a valid root before rename.
                remove_temporary(&dir)?;
                file.sync_all()?;
                (file, index)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if dir.join(journal::fixed::DIR).try_exists()?
                    || dir.join(".nazo-parts/base").try_exists()?
                {
                    return Err(invalid("use a dedicated disk store directory"));
                }
                let (temp, file) = fresh(&dir)?;
                file.sync_all()?;
                fs::rename(temp, &path)?;
                (file, Index::new(&path, cache_bytes)?)
            }
            Err(e) => return Err(e),
        };
        #[cfg(not(feature = "search"))]
        if index.rows.get(crate::native::catalog::SEARCH).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                crate::native::catalog::MissingSearch,
            ));
        }
        #[cfg(feature = "search")]
        let search = index.search_cache()?;
        index.rows.expiry = Some(expiry.clone());
        let state = State::install(&dir, writer, index)?;
        Ok(Self {
            state: RwLock::new(state),
            dir,
            peak: AtomicUsize::new(0),
            compaction: Mutex::new(()),
            expiry,
            #[cfg(feature = "search")]
            search,
            _lock: lock,
        })
    }

    fn read<R>(&self, f: impl FnOnce(&Index) -> io::Result<R>) -> io::Result<R> {
        f(self.state.read().healthy()?)
    }

    fn put_frame(
        &self,
        encode: impl FnOnce() -> io::Result<Vec<u8>>,
        clock: Clock,
        _replacements: &[(&[u8], &[u8])],
        _deadline: Option<Instant>,
    ) -> io::Result<()> {
        #[cfg(feature = "search")]
        let indexed = || {
            self.search.generation() != 0
                && _replacements
                    .iter()
                    .any(|(key, _)| self.search.matches(key))
        };
        #[cfg(feature = "search")]
        let replace = || {
            use crate::native::search::order;
            if let [(key, value)] = _replacements {
                return order::borrowed_update(self, key, |_| {
                    (
                        crate::Change::Put {
                            value: *value,
                            expires_at: _deadline,
                        },
                        (),
                    )
                });
            }
            order::replace_many(self, _replacements)
        };
        // Avoid building a disposable WAL frame for indexed replacements.
        #[cfg(feature = "search")]
        if indexed() {
            return replace();
        }
        let mut frame = encode()?;
        let state = self.state.upgradable_read();
        state.healthy()?;
        // A concurrent CREATE or move can change admission during encoding.
        #[cfg(feature = "search")]
        if indexed() {
            drop(state);
            drop(frame);
            return replace();
        }
        let appended = state.append(&mut frame);
        RwLockUpgradableReadGuard::upgrade(state).publish(appended, &frame, clock, true)
    }

    fn write<R>(
        &self,
        prepare: impl FnOnce(&Index, Clock) -> io::Result<(Vec<u8>, R)>,
    ) -> io::Result<R> {
        self.write_then(true, prepare, |_, result| result)
    }

    fn write_then<T, R>(
        &self,
        notify: bool,
        prepare: impl FnOnce(&Index, Clock) -> io::Result<(Vec<u8>, T)>,
        published: impl FnOnce(&mut Index, T) -> R,
    ) -> io::Result<R> {
        let mut state = self.state.write();
        let clock = Clock::now();
        let (mut frame, result) = prepare(state.healthy()?, clock)?;
        if !frame.is_empty() {
            let appended = state.append(&mut frame);
            state.publish(appended, &frame, clock, notify)?;
        }
        Ok(published(&mut state.index, result))
    }
}

fn remove_temporary(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join("disk.tmp")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn fresh(dir: &Path) -> io::Result<(PathBuf, File)> {
    remove_temporary(dir)?;
    let temp = dir.join("disk.tmp");
    let mut file = File::create_new(&temp)?;
    file.write_all(MAGIC)?;
    Ok((temp, file))
}

#[derive(Clone, Copy)]
struct Clock {
    mono: Instant,
    wall: SystemTime,
}
impl Clock {
    fn now() -> Self {
        Self {
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }
    fn times(self) -> (SystemTime, Instant) {
        (self.wall, self.mono)
    }
}

fn encode(ops: &[WalOp<'_>]) -> io::Result<Vec<u8>> {
    if ops.is_empty() {
        return Ok(Vec::new());
    }
    let mut frame = Vec::new();
    encode_into(ops, &mut frame)?;
    Ok(frame)
}

fn encode_into(ops: &[WalOp<'_>], frame: &mut Vec<u8>) -> io::Result<()> {
    frame.clear();
    frame.resize(FRAME_HEADER_LEN, 0);
    postcard::to_io(ops, frame).map_err(super::codec_error)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/durable/disk.rs"]
mod tests;
