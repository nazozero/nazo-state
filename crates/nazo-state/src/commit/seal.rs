//! A single successor is prepared by the checkpoint worker, never by append.
//! Only the ordinary Linux TCP checkpoint worker opts in. Both SYNC policies
//! use the same cut. A failed projection leaves a recoverable two-WAL intent.
use super::*;
use crate::journal::fixed::{self, HEADER, Root};
use std::{
    fs::{self, File},
    path::PathBuf,
};

pub(crate) struct Plan {
    dir: PathBuf,
    intent: Root,
    successor: Option<File>,
    retry: bool,
    pub begin: u64,
    pub origin: u64,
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
        let current = Root::read(&dir)?;
        let area = dir.join(fixed::DIR);
        if current.is_none() {
            fs::create_dir(&area)?;
            fs::hard_link(dir.join("state.wal"), fixed::wal(&dir, 1))?;
        }
        let root = current.unwrap_or(Root {
            snapshot: 0,
            length: 0,
            previous: 0,
            active: 1,
            start: HEADER,
        });
        let input = File::open(fixed::wal(&dir, root.active))?;
        let (intent, successor) = if root.previous == 0 {
            let active = root
                .active
                .checked_add(1)
                .ok_or_else(|| io::Error::other("generation overflow"))?;
            let file = Journal::new_generation(&fixed::wal(&dir, active))?;
            file.sync_all()?;
            File::open(&area)?.sync_all()?;
            File::open(&dir)?.sync_all()?;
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
        let output = Journal::new_generation(&area.join("checkpoint.tmp"))?;
        let mut state = self.idle_journal()?;
        let begin = state.journal.as_mut().unwrap().end()?;
        Ok((
            Plan {
                dir,
                intent,
                retry: successor.is_none(),
                successor,
                begin,
                origin: state.written_frames(),
            },
            input,
            output,
        ))
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn seal(&self, plan: &mut Plan) -> io::Result<(u64, u64)> {
        let Some(next) = plan.successor.take() else {
            return self.snapshot_end();
        };
        // Publish intent before any writer can see the successor. A crash before
        // the exchange leaves an empty (header-only) active file.
        plan.intent.publish(&plan.dir)?;
        self.complete_visible(self.issued())?;
        let _gate = self.sync_gate.lock();
        let mut state = self.idle_journal()?;
        let journal = state.journal.as_mut().unwrap();
        let end = journal.end()?;
        let old = journal.swap_file(next);
        let frames = state.written_frames();
        let ticket = state.completed;
        drop(state);
        // Appends proceed on the new descriptor. Periodic and explicit fences
        // cannot pass this gate until the old prefix is durable. SYNC appends
        // already synchronized every completed batch before the exchange.
        if !SYNC {
            old.sync_data().inspect_err(|_| self.fence())?;
            let mut state = self.state.lock();
            debug_assert!(state.durable <= ticket && ticket <= state.completed);
            state.durable = ticket;
        }
        Ok((end, frames))
    }
}

impl Plan {
    pub(crate) fn publish(self, end: u64, output: File) -> io::Result<()> {
        output.sync_all()?;
        let id = self.intent.active;
        fs::rename(
            self.dir.join(fixed::DIR).join("checkpoint.tmp"),
            fixed::snapshot(&self.dir, id),
        )?;
        File::open(self.dir.join(fixed::DIR))?.sync_all()?;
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
        fs::remove_file(fixed::wal(&self.dir, self.intent.previous))?;
        if self.intent.snapshot != 0 {
            fs::remove_file(fixed::snapshot(&self.dir, self.intent.snapshot))?;
        }
        Ok(())
    }
}
