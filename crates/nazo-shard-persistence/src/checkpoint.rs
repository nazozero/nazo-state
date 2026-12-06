use super::disk::{self, DirectoryLock, PinnedShard};
use super::{Config, EngineWith, Mode, Shard, ShardState, validate_directory};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

pub(super) type Reply = mpsc::Sender<io::Result<(u64, PinnedShard)>>;
pub(super) struct Request {
    pub cut: u64,
    pub reply: Reply,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn location(path: &Path) -> io::Result<PathBuf> {
    if path.try_exists()? {
        return path.canonicalize();
    }
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent.canonicalize()?.join(name))
}

fn separate(left: &Path, right: &Path) -> io::Result<()> {
    if left.starts_with(right) || right.starts_with(left) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "live and archive directories overlap",
        ));
    }
    Ok(())
}

// Linux renameat2 publishes a complete directory without replacing an existing
// empty destination created after the initial check.
#[cfg(target_os = "linux")]
fn install_live(stage: &Path, live: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let source = CString::new(stage.as_os_str().as_bytes())?;
    let target = CString::new(live.as_os_str().as_bytes())?;
    // SAFETY: both strings remain alive for the call and are NUL-terminated.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "linux"))]
fn install_live(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "checkpoint restore requires Linux directory publication",
    ))
}

const MAGIC: &[u8; 8] = b"NZWCUT02";
struct Root {
    epoch: u64,
    shards: Vec<(u64, u32)>,
}

impl Root {
    fn read(dir: &Path, count: usize) -> io::Result<Self> {
        let mut f = File::open(dir.join("epoch.root"))?;
        let len = 24 + count as u64 * 12;
        if f.metadata()?.len() != len {
            return Err(invalid("checkpoint root length mismatch"));
        }
        let mut b = Vec::new();
        f.read_to_end(&mut b)?;
        if b.len() as u64 != len
            || &b[..8] != MAGIC
            || u32::from_le_bytes(b[16..20].try_into().unwrap()) as usize != count
            || u32::from_le_bytes(b[b.len() - 4..].try_into().unwrap())
                != !disk::crc(!0, &b[..b.len() - 4])
        {
            return Err(invalid("checkpoint root identity or checksum mismatch"));
        }
        let epoch = u64::from_le_bytes(b[8..16].try_into().unwrap());
        let shards = b[20..b.len() - 4]
            .as_chunks::<12>()
            .0
            .iter()
            .map(|v| {
                (
                    u64::from_le_bytes(v[..8].try_into().unwrap()),
                    u32::from_le_bytes(v[8..].try_into().unwrap()),
                )
            })
            .collect();
        Ok(Self { epoch, shards })
    }

    fn publish(&self, dir: &Path, directory: &File) -> io::Result<()> {
        let mut b = Vec::with_capacity(24 + self.shards.len() * 12);
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&self.epoch.to_le_bytes());
        b.extend_from_slice(&(self.shards.len() as u32).to_le_bytes());
        for (cut, crc) in &self.shards {
            b.extend_from_slice(&cut.to_le_bytes());
            b.extend_from_slice(&crc.to_le_bytes());
        }
        b.extend_from_slice(&(!disk::crc(!0, &b)).to_le_bytes());
        let mut f = File::create(dir.join("epoch.next"))?;
        f.write_all(&b)?;
        f.sync_all()?;
        directory.sync_all()?;
        fs::rename(dir.join("epoch.next"), dir.join("epoch.root"))?;
        directory.sync_all()
    }

    fn slot(&self, dir: &Path) -> PathBuf {
        dir.join(format!("image.{}", self.epoch & 1))
    }
}

struct Archive {
    dir: PathBuf,
    directory: DirectoryLock,
    root: Root,
}

impl Archive {
    fn open(dir: PathBuf, count: usize, create: bool) -> io::Result<Self> {
        if create {
            match fs::create_dir(&dir) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        let directory = File::open(&dir)?;
        directory.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                io::Error::new(io::ErrorKind::WouldBlock, "checkpoint archive in use")
            }
            TryLockError::Error(e) => e,
        })?;
        let directory = DirectoryLock(directory);
        // Finish any previous uncertain selector rename before reusing a slot.
        directory.0.sync_all()?;
        let mut has_image = false;
        let mut has_root = false;
        for e in fs::read_dir(&dir)? {
            let e = e?;
            let t = e.file_type()?;
            match e.file_name().to_str() {
                Some("image.0" | "image.1") if t.is_dir() => has_image = true,
                Some("epoch.root") if t.is_file() => has_root = true,
                Some("epoch.next") if t.is_file() => (),
                _ => return Err(invalid("unexpected checkpoint archive entry")),
            }
        }
        let root = if has_root {
            Root::read(&dir, count)?
        } else if create && !has_image {
            let empty = Root {
                epoch: 0,
                shards: vec![(0, 0); count],
            };
            empty.publish(&dir, &directory.0)?;
            empty
        } else {
            return Err(invalid("missing checkpoint root"));
        };
        if create {
            File::open(dir.parent().ok_or(io::ErrorKind::InvalidInput)?)?.sync_all()?;
        }
        Ok(Self {
            dir,
            directory,
            root,
        })
    }
}

impl<S> Shard<S> {
    fn export_checkpoint(
        &self,
        receiver: mpsc::Receiver<io::Result<(u64, PinnedShard)>>,
        target: &Path,
        id: usize,
        cut: u64,
    ) -> io::Result<u32> {
        let (seq, pinned) = receiver
            .recv()
            .map_err(|_| io::Error::other("checkpoint worker failed"))??;
        if seq != cut {
            return Err(invalid(
                "worker did not reach the requested checkpoint sequence",
            ));
        }
        let dir = target.join(format!("shard_{id}"));
        fs::create_dir(&dir)?;
        pinned.publishable_copy(&dir, cut)
    }
    fn restore_files(
        source: &Path,
        dest: &Path,
        id: usize,
        count: usize,
        cut: u64,
        expected: u32,
    ) -> io::Result<()> {
        let name = format!("shard_{id}");
        let pinned = PinnedShard::open(&source.join(&name), id as u32, count as u32)?;
        if pinned.publishable_copy(&dest.join(name), cut)? != expected {
            return Err(invalid("checkpoint shard checksum mismatch"));
        }
        Ok(())
    }
}
impl<S: ShardState> EngineWith<S> {
    /// Publish a reusable whole-engine recovery point. The archive is an
    /// exclusively managed directory separate from the running database.
    /// The returned sequence vector is sampled under all native shard locks.
    pub fn save_checkpoint(&self, archive: impl AsRef<Path>) -> io::Result<Vec<u64>> {
        if self.config.mode != Mode::AsyncWalAndSnapshot {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint requires WAL mode",
            ));
        }
        let path = location(archive.as_ref())?;
        separate(&path, &self.live_path)?;
        let count = self.shards.len();
        let archive = Archive::open(path, count, true)?;
        let mut root = Root {
            epoch: archive
                .root
                .epoch
                .checked_add(1)
                .ok_or_else(|| invalid("checkpoint epoch exhausted"))?,
            shards: Vec::with_capacity(count),
        };
        let target = root.slot(&archive.dir);
        if target.try_exists()? {
            fs::remove_dir_all(&target)?;
        }
        fs::create_dir(&target)?;

        // Allocate channels before acquiring the shard locks. All worker
        // handoffs are installed while every shard is stopped at the same cut.
        let channels = (0..count).map(|_| mpsc::channel()).collect::<Vec<_>>();
        let mut replies = Vec::with_capacity(count);
        {
            let mut locals = self
                .shards
                .iter()
                .map(|s| s.shared.local.lock())
                .collect::<Vec<_>>();
            for local in &locals {
                if let Some(error) = &local.stats.error {
                    return Err(io::Error::other(error.clone()));
                }
                if local.checkpoint.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "checkpoint already pending",
                    ));
                }
            }
            for (local, (reply, receiver)) in locals.iter_mut().zip(channels) {
                local.checkpoint = Some(Request {
                    cut: local.stats.sequence,
                    reply,
                });
                replies.push((local.stats.sequence, receiver));
            }
        }
        for shard in &self.shards {
            shard.shared.wake.notify_one();
        }
        for (id, (cut, receiver)) in replies.into_iter().enumerate() {
            let checksum = self.shards[id].export_checkpoint(receiver, &target, id, cut)?;
            root.shards.push((cut, checksum));
        }
        File::open(&target)?.sync_all()?;
        root.publish(&archive.dir, &archive.directory.0)?;
        Ok(root.shards.into_iter().map(|(cut, _)| cut).collect())
    }

    /// Recover the selected whole-engine checkpoint into a new writable live
    /// directory. Its parent must exist. The archive remains independently reusable.
    pub fn restore_checkpoint(
        archive: impl AsRef<Path>,
        live: impl AsRef<Path>,
        config: Config,
    ) -> io::Result<Self> {
        config.validate()?;
        if config.mode != Mode::AsyncWalAndSnapshot {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "checkpoint requires WAL mode",
            ));
        }
        let archive = location(archive.as_ref())?;
        let live = location(live.as_ref())?;
        separate(&archive, &live)?;
        let count = config.shards;
        let archive = Archive::open(archive, count, false)?;
        if archive.root.epoch == 0 {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no checkpoint published",
            ));
        }
        if live.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        // A killed restore must never leave a normal live path that opens
        // as a partially initialized store. Only the final rename exposes it.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = live.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let stage = loop {
            let candidate = parent.join(format!(
                ".nazo-restore-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            if candidate == live || candidate == archive.dir {
                continue;
            }
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let prepare = (|| {
            validate_directory(&stage, count, config.mode)?;
            let slot = archive.root.slot(&archive.dir);
            for (id, (cut, expected)) in archive.root.shards.iter().enumerate() {
                Shard::<S>::restore_files(&slot, &stage, id, count, *cut, *expected)?;
            }
            File::open(stage.join("state.wal"))?.sync_all()?;
            File::open(&stage)?.sync_all()?;
            install_live(&stage, &live)
        })();
        if let Err(cause) = prepare {
            if let Err(cleanup) = fs::remove_dir_all(&stage) {
                return Err(io::Error::new(
                    cause.kind(),
                    format!("{cause}; removing restore stage: {cleanup}"),
                ));
            }
            return Err(cause);
        }
        File::open(parent)?.sync_all()?;
        Self::open_with_state(&live, config)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn archive_lock_ends_with_checkpoint_ownership() {
        let path = std::env::temp_dir().join(format!("nazo-archive-lock-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let open = || Archive::open(path.clone(), 2, true);
        let owner = open().unwrap();
        // dup and fork can both retain the same open file description.
        let duplicate = owner.directory.0.try_clone().unwrap();
        assert_eq!(open().err().unwrap().kind(), io::ErrorKind::WouldBlock);
        drop(owner);
        let next = open().unwrap();
        drop(duplicate);
        assert_eq!(open().err().unwrap().kind(), io::ErrorKind::WouldBlock);
        drop(next);
        fs::remove_dir_all(path).unwrap();
    }
}
