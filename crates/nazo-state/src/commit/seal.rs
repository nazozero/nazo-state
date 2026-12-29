//! A single successor is prepared by the checkpoint worker, never by append.
//! Online and embedded checkpoints share publication. Both SYNC policies
//! use the same cut. A failed projection leaves a recoverable two-WAL intent.
use super::*;
use crate::journal::fixed::{self, HEADER, Root};
use std::{
    fs::{self, File},
    path::PathBuf,
};

#[cfg(target_os = "linux")]
fn space(file: &File, estimate: u64) -> io::Result<()> {
    use std::os::fd::AsFd;
    let left = nazo_linux_io::available_bytes(file.as_fd())?;
    if left < estimate.saturating_mul(2).saturating_add(256 << 20) {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "fixed checkpoint disk reserve",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn space(_: &File, _: u64) -> io::Result<()> {
    Ok(())
}

pub(crate) struct Plan {
    dir: PathBuf,
    intent: Root,
    successor: Option<File>,
    retry: bool,
    pub begin: u64,
    pub origin: u64,
}
impl Plan {
    pub(crate) fn dir(&self) -> &std::path::Path {
        &self.dir
    }
    pub(crate) fn snapshot_id(&self) -> u64 {
        self.intent.active
    }
}

impl<const SYNC: bool> Committer<SYNC> {
    #[cold]
    #[inline(never)]
    pub(crate) fn fixed_plan(&self) -> io::Result<(Plan, File, File)> {
        let dir = self
            .idle_journal()?
            .journal
            .as_ref()
            .unwrap()
            .directory_path()
            .to_owned();
        let (mut plan, input, output) = Plan::prepare(dir)?;
        let mut state = self.idle_journal()?;
        plan.begin = state.journal.as_mut().unwrap().end()?;
        plan.origin = state.completed;
        Ok((plan, input, output))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn seal(&self, plan: &mut Plan) -> io::Result<(u64, u64, u64)> {
        // Recheck after the scan, before publishing an intent.
        let Some(next) = plan.prepare_switch()? else {
            return self.snapshot_end();
        };
        self.complete_visible(self.issued(), None)?;
        let _gate = self.lock_sync_gate();
        let mut state = self.idle_journal()?;
        let journal = state.journal.as_mut().unwrap();
        let end = journal.end()?;
        let old = journal.swap_file(next);
        let ticket = state.completed;
        let needs_sync = !SYNC || state.durable < ticket;
        drop(state);
        #[cfg(test)]
        fixed::tests::at("exchanged")?;
        // Appends proceed on the new descriptor. Periodic and explicit fences
        // cannot pass this gate until the old prefix is durable. Any pipelined
        // SYNC writes that landed on the old descriptor before the exchange
        // must also be synchronized here before releasing their waiters.
        if needs_sync {
            old.sync_data().inspect_err(|_| self.fence())?;
            let mut state = self.state.lock();
            debug_assert!(state.durable <= ticket && ticket <= state.completed);
            state.durable = state.durable.max(ticket);
            if SYNC {
                self.ingress
                    .completed
                    .store(state.durable, Ordering::Release);
            }
        }
        // Here the entire old file is durable. A retry in snapshot_end
        // may still have a written prefix ahead of its durable ticket.
        Ok((end, ticket, ticket))
    }
}

impl Plan {
    pub(crate) fn prepare(dir: PathBuf) -> io::Result<(Self, File, File)> {
        let current = Root::read(&dir)?;
        let area = dir.join(fixed::DIR);
        if current.is_none() {
            fixed::prepare(&dir)?;
        }
        let root = current.unwrap_or(Root {
            snapshot: 0,
            length: 0,
            previous: 0,
            active: 1,
            start: HEADER,
        });
        // Android keeps the initial WAL at its original name until the exchange.
        let input = File::open(if cfg!(target_os = "android") && current.is_none() {
            dir.join(crate::journal::WAL_NAME)
        } else {
            fixed::wal(&dir, root.active)
        })?;
        // Reserve one more compact image plus recovery headroom. The live
        // WAL remains authoritative on refusal. No allocator or append hook.
        space(&input, root.length.saturating_add(input.metadata()?.len()))?;
        let (intent, successor) = if root.previous == 0 {
            let active = root
                .active
                .checked_add(1)
                .ok_or_else(|| io::Error::other("generation overflow"))?;
            let file = Journal::new_generation(&fixed::wal(&dir, active))?;
            file.sync_all()?;
            crate::journal::open_directory(&area)?.sync_all()?;
            crate::journal::open_directory(&dir)?.sync_all()?;
            (
                Root {
                    previous: root.active,
                    active,
                    ..root
                },
                Some(file),
            )
        } else {
            // Retry: snapshot the current table and project only the active suffix.
            // No third log. The next root starts at the verified second cut.
            (root, None)
        };
        let output = Journal::new_generation(&dir.join(crate::journal::TEMP_NAME))?;
        #[cfg(test)]
        fixed::tests::at("prebuilt")?;
        Ok((
            Self {
                dir,
                intent,
                retry: successor.is_none(),
                successor,
                begin: 0,
                origin: 0,
            },
            input,
            output,
        ))
    }
    pub(crate) fn prepare_switch(&mut self) -> io::Result<Option<File>> {
        self.check_reserve()?;
        if self.successor.is_some() {
            self.intent.publish(&self.dir)?;
            #[cfg(test)]
            fixed::tests::at("intent")?;
        }
        Ok(self.successor.take())
    }

    fn check_reserve(&self) -> io::Result<()> {
        let result = space(&crate::journal::open_directory(&self.dir)?, 0);
        if result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
        {
            // Only the unpublished image is disposable. After F the root
            // still names both files. The next scan must keep that chain.
            fs::remove_file(self.dir.join(crate::journal::TEMP_NAME))?;
        }
        result
    }
    pub(crate) fn publish(self, end: u64, output: File) -> io::Result<Retired> {
        self.check_reserve()?;
        // Never publish an offset beyond a durable EOF. The retry reuses
        // the active inode, so persist its covered prefix without advancing
        // any ticket or holding the Journal. Normal cuts skip this sync.
        if self.retry {
            File::options()
                .write(true)
                .open(fixed::wal(&self.dir, self.intent.active))?
                .sync_data()?;
        }
        output.sync_all()?;
        #[cfg(test)]
        fixed::tests::at("synced")?;
        let id = self.intent.active;
        fs::rename(
            self.dir.join(crate::journal::TEMP_NAME),
            fixed::snapshot(&self.dir, id),
        )?;
        crate::journal::open_directory(&self.dir.join(fixed::DIR))?.sync_all()?;
        // Metadata publication alone never advances durable. In particular do
        // not use Leadership::finish(None), which would certify post-cut writes.
        Root {
            snapshot: id,
            length: output.metadata()?.len(),
            previous: 0,
            active: id,
            start: if self.retry { end } else { HEADER },
        }
        .publish(&self.dir)?;
        #[cfg(test)]
        fixed::tests::at("published")?;
        Ok(Retired {
            dir: self.dir,
            previous: self.intent.previous,
            snapshot: self.intent.snapshot,
        })
    }
}

pub(crate) struct Retired {
    dir: PathBuf,
    previous: u64,
    snapshot: u64,
}

impl Retired {
    pub(crate) fn retire(self) {
        // Keep both inodes open across unlink. Their blocks still count
        // against fstatvfs until the bounded closer releases the generation.
        let wal = unlink_retired(fixed::wal(&self.dir, self.previous));
        #[cfg(test)]
        let _ = fixed::tests::at("retired");
        let snapshot = (self.snapshot != 0)
            .then(|| unlink_retired(fixed::snapshot(&self.dir, self.snapshot)))
            .flatten();
        // Only this retired generation belongs to us. A later checkpoint
        // may already be publishing its own graph files in the same directory.
        #[cfg(feature = "vector")]
        if self.snapshot != 0
            && let Ok(files) = fs::read_dir(self.dir.join(fixed::DIR))
        {
            for file in files.flatten() {
                if fixed::graph_generation(&file.file_name().to_string_lossy())
                    == Some(self.snapshot)
                {
                    drop(unlink_retired(file.path()));
                }
            }
        }
        crate::journal::retire::retire_unlinked([wal, snapshot]);
    }
}

// Publication is durable. A leftover file is orphaned and startup cleanup
// can retry it. Propagating this error would fence a healthy active WAL.
fn unlink_retired(path: PathBuf) -> Option<File> {
    let handle = File::open(&path).ok();
    match fs::remove_file(&path) {
        Ok(()) => handle,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            eprintln!("cannot retire {}: {e}", path.display());
            None
        }
    }
}
