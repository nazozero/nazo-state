use super::disk::{self, PinnedShard};
use super::{Config, EngineWith, Event, Mode, ShardState, validate_directory};
use sha2::{Digest, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

pub(super) type Reply = mpsc::Sender<io::Result<(u64, PinnedShard)>>;
pub(super) struct Request {
    pub events: Vec<Event>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckpointMode {
    FullCopy,
    ReuseSnapshot,
}

const SEALED_MAGIC: &[u8; 8] = b"NZWCUT03";
const MAGIC: &[u8; 8] = b"NZWCUT02";
struct Root {
    epoch: u64,
    shards: Vec<(u64, u32)>,
    seals: Option<Vec<disk::Seal>>,
}

impl Root {
    fn read(dir: &Path, count: usize) -> io::Result<Self> {
        let mut f = File::open(dir.join("epoch.root"))?;
        let mut magic = [0; 8];
        f.read_exact(&mut magic)?;
        let sealed = &magic == SEALED_MAGIC;
        let stride = 12 + if sealed { disk::SEAL_LEN } else { 0 };
        let trailer = if sealed { 32 } else { 4 };
        let len = 20 + count as u64 * stride as u64 + trailer as u64;
        if f.metadata()?.len() != len {
            return Err(invalid("checkpoint root length mismatch"));
        }
        let mut b = magic.to_vec();
        f.read_to_end(&mut b)?;
        if b.len() as u64 != len {
            return Err(invalid("short checkpoint root"));
        }
        let (body, digest) = b.split_at(b.len() - trailer);
        let digest_ok = if sealed {
            Sha256::digest(body).as_slice() == digest
        } else {
            (!disk::crc(!0, body)).to_le_bytes() == digest
        };
        if !digest_ok
            || (!sealed && &b[..8] != MAGIC)
            || u32::from_le_bytes(b[16..20].try_into().unwrap()) as usize != count
        {
            return Err(invalid("checkpoint root identity or checksum mismatch"));
        }
        let epoch = u64::from_le_bytes(b[8..16].try_into().unwrap());
        let shards = body[20..]
            .chunks_exact(stride)
            .map(|v| {
                (
                    u64::from_le_bytes(v[..8].try_into().unwrap()),
                    u32::from_le_bytes(v[8..12].try_into().unwrap()),
                )
            })
            .collect();
        let seals = sealed
            .then(|| {
                body[20..]
                    .chunks_exact(stride)
                    .map(|v| disk::Seal::decode(&v[12..]))
                    .collect::<io::Result<Vec<_>>>()
            })
            .transpose()?;
        Ok(Self {
            epoch,
            shards,
            seals,
        })
    }

    fn publish(&self, dir: &Path, directory: &File) -> io::Result<()> {
        let mut b = Vec::with_capacity(24 + self.shards.len() * 12);
        b.extend_from_slice(if self.seals.is_some() {
            SEALED_MAGIC
        } else {
            MAGIC
        });
        b.extend_from_slice(&self.epoch.to_le_bytes());
        b.extend_from_slice(&(self.shards.len() as u32).to_le_bytes());
        for (id, (cut, crc)) in self.shards.iter().enumerate() {
            b.extend_from_slice(&cut.to_le_bytes());
            b.extend_from_slice(&crc.to_le_bytes());
            if let Some(seals) = &self.seals {
                b.extend_from_slice(&seals[id].encode());
            }
        }
        if self.seals.is_some() {
            b.extend_from_slice(&Sha256::digest(&b));
        } else {
            b.extend_from_slice(&(!disk::crc(!0, &b)).to_le_bytes());
        }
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
    directory: File,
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
        // Finish any previous uncertain selector rename before reusing a slot.
        directory.sync_all()?;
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
                seals: None,
            };
            empty.publish(&dir, &directory)?;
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

// A save owns one unpublished directory per shard. Join every copy before
// publishing. The caller participates and at most three extra threads exist.
fn copy_shards<I: Send, O: Send>(
    inputs: Vec<I>,
    copy: impl Fn(I) -> io::Result<O> + Sync,
) -> io::Result<Vec<O>> {
    let lanes = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4);
    let count = inputs.len();
    if count <= 1 || lanes == 1 {
        return inputs.into_iter().map(copy).collect();
    }
    let chunk = count.div_ceil(lanes);
    let mut remaining = inputs.into_iter();
    let copy = &copy;
    std::thread::scope(|scope| {
        let mut workers = Vec::new();
        while remaining.len() > chunk {
            let group: Vec<_> = remaining.by_ref().take(chunk).collect();
            workers.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                group.into_iter().map(copy).collect::<io::Result<Vec<_>>>()
            })?);
        }
        let last = remaining.map(copy).collect::<io::Result<Vec<_>>>();
        let mut result = Vec::with_capacity(count);
        for worker in workers {
            result.extend(
                worker
                    .join()
                    .map_err(|_| io::Error::other("archive worker panicked"))??,
            );
        }
        result.extend(last?);
        Ok(result)
    })
}

impl<S: ShardState> EngineWith<S> {
    /// Publish a reusable whole-engine recovery point. The archive is an
    /// exclusively managed directory separate from the running database.
    /// The returned sequence vector is sampled under all native shard locks.
    pub fn save_checkpoint(&self, archive: impl AsRef<Path>) -> io::Result<Vec<u64>> {
        self.save_checkpoint_with(archive, CheckpointMode::FullCopy)
    }

    pub fn save_checkpoint_with(
        &self,
        archive: impl AsRef<Path>,
        mode: CheckpointMode,
    ) -> io::Result<Vec<u64>> {
        if mode == CheckpointMode::ReuseSnapshot && !self.sealed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "snapshot reuse requires sealed source",
            ));
        }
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
        if archive.root.epoch != 0 && archive.root.seals.is_some() != self.sealed {
            return Err(invalid("checkpoint archive format mismatch"));
        }
        let mut root = Root {
            epoch: archive
                .root
                .epoch
                .checked_add(1)
                .ok_or_else(|| invalid("checkpoint epoch exhausted"))?,
            shards: Vec::with_capacity(count),
            seals: self.sealed.then(|| Vec::with_capacity(count)),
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
                let events = std::mem::take(&mut local.queue);
                local.checkpoint = Some(Request { events, reply });
                replies.push((local.stats.sequence, receiver));
            }
        }
        for shard in &self.shards {
            shard.shared.wake.notify_one();
        }
        let sealed = self.sealed;
        let copy = |(id, (cut, receiver)): (
            usize,
            (u64, mpsc::Receiver<io::Result<(u64, PinnedShard)>>),
        )| {
            let (seq, pinned) = receiver
                .recv()
                .map_err(|_| io::Error::other("checkpoint worker failed"))??;
            if seq != cut {
                return Err(invalid(
                    "worker did not reach the requested checkpoint sequence",
                ));
            }
            let dir = target.join(format!("shard-{id}"));
            fs::create_dir(&dir)?;
            let previous = archive.root.slot(&archive.dir).join(format!("shard-{id}"));
            let mut prior = None;
            if sealed {
                let seal = pinned
                    .seal
                    .as_ref()
                    .ok_or_else(|| invalid("missing writer seal"))?;
                if archive
                    .root
                    .seals
                    .as_ref()
                    .is_some_and(|old| seal.same_snapshot(&old[id]))
                {
                    prior = Some((previous.as_path(), mode == CheckpointMode::ReuseSnapshot));
                }
            }
            let seal = pinned.seal.clone();
            let checksum = pinned.copy_with_snapshot(&dir, cut, prior)?;
            Ok(((cut, checksum), seal))
        };
        let inputs: Vec<_> = replies.into_iter().enumerate().collect();
        for (entry, seal) in copy_shards(inputs, copy)? {
            root.shards.push(entry);
            if let Some(seals) = &mut root.seals {
                seals.push(seal.ok_or_else(|| invalid("missing writer seal"))?);
            }
        }
        File::open(&target)?.sync_all()?;
        root.publish(&archive.dir, &archive.directory)?;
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
            let sealed = archive.root.seals.is_some();
            validate_directory(&stage, count, config.mode, sealed)?;
            let branch = sealed
                .then(|| disk::Branch::open(&stage, count))
                .transpose()?;
            let slot = archive.root.slot(&archive.dir);
            for (id, (cut, expected)) in archive.root.shards.iter().enumerate() {
                let name = format!("shard-{id}");
                let mut pinned = PinnedShard::open(&slot.join(&name), id as u32, count as u32)?;
                pinned.seal = archive.root.seals.as_ref().map(|seals| seals[id].clone());
                if pinned.publishable_copy(&stage.join(name), *cut)? != *expected {
                    return Err(invalid("checkpoint shard checksum mismatch"));
                }
                if let Some((b, seals)) = branch.as_ref().zip(archive.root.seals.as_ref()) {
                    b.install(&seals[id], id, true)?;
                }
            }
            if let Some(b) = &branch {
                b.finish_initialization()?;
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
        Self::open_mode(&live, config, archive.root.seals.is_some())
    }
}
