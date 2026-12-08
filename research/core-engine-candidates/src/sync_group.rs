//! Every caller keeps its shard guards until its transaction's write is fenced.
//! One fsync can cover several completed writes. A ticket issued during fsync
//! waits for a later fence, even if the kernel happened to flush it already.
use crate::{Journal, disk::Change};
use parking_lot::{Condvar, Mutex};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Frontier {
    issued: u64,
    durable: u64,
    flushing: bool,
}

#[derive(Default)]
pub(crate) struct Group {
    frontier: Mutex<Frontier>,
    changed: Condvar,
    #[cfg(test)]
    fences: std::sync::atomic::AtomicU64,
}

fn health(failed: &AtomicBool) -> io::Result<()> {
    if failed.load(Ordering::Acquire) {
        Err(io::Error::other("uncertain journal state; reopen"))
    } else {
        Ok(())
    }
}

impl Group {
    #[cfg(test)]
    pub(crate) fn fences(&self) -> u64 {
        self.fences.load(Ordering::Relaxed)
    }

    pub(crate) fn append(&self, j: &Journal, changes: &[Change<'_>]) -> io::Result<()> {
        let file = {
            let mut disk = j.disk.lock();
            health(&j.failed)?;
            match disk.write_for_group(changes) {
                Ok(file) => file,
                Err(e) => {
                    j.failed.store(true, Ordering::Release);
                    return Err(e);
                }
            }
        };
        self.fence(&j.failed, || {
            #[cfg(not(feature = "offset-cut"))]
            let target = file;
            #[cfg(feature = "offset-cut")]
            let target = {
                // A ticket for a newer generation may be part of this fence.
                // Rollover always seals and syncs every predecessor first.
                drop(file);
                j.disk.lock().current_file()
            };
            target.sync_data()
        })
    }

    fn fence(&self, failed: &AtomicBool, sync: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut state = self.frontier.lock();
        health(failed)?;
        let ticket = state.issued.checked_add(1).ok_or_else(|| {
            failed.store(true, Ordering::Release);
            io::Error::other("sync ticket exhausted")
        })?;
        state.issued = ticket;
        while state.flushing {
            self.changed.wait(&mut state);
            health(failed)?;
            if state.durable >= ticket {
                return Ok(());
            }
        }
        state.flushing = true;
        let through = state.issued;
        drop(state);
        #[cfg(test)]
        self.fences.fetch_add(1, Ordering::Relaxed);
        let result = sync();
        let mut state = self.frontier.lock();
        state.flushing = false;
        if result.is_ok() {
            state.durable = through;
        } else {
            failed.store(true, Ordering::Release);
        }
        self.changed.notify_all();
        result?;
        health(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Barrier, atomic::AtomicUsize},
        thread,
        time::{Duration, Instant},
    };

    fn simultaneous(fail: bool) {
        let group = Group::default();
        let failed = AtomicBool::new(false);
        let entered = Barrier::new(2);
        let release = Barrier::new(2);
        let syncs = AtomicUsize::new(0);
        thread::scope(|s| {
            let first = s.spawn(|| {
                group.fence(&failed, || {
                    syncs.fetch_add(1, Ordering::Relaxed);
                    entered.wait();
                    release.wait();
                    if fail {
                        Err(io::Error::other("injected fsync failure"))
                    } else {
                        Ok(())
                    }
                })
            });
            entered.wait();
            let waiters: Vec<_> = (0..3)
                .map(|_| {
                    s.spawn(|| {
                        group.fence(&failed, || {
                            syncs.fetch_add(1, Ordering::Relaxed);
                            Ok(())
                        })
                    })
                })
                .collect();
            let timeout = Instant::now() + Duration::from_secs(10);
            while group.frontier.lock().issued != 4 && Instant::now() < timeout {
                thread::yield_now();
            }
            let issued = group.frontier.lock().issued;
            release.wait();
            assert_eq!(issued, 4);
            assert_eq!(first.join().unwrap().is_err(), fail);
            for waiter in waiters {
                assert_eq!(waiter.join().unwrap().is_err(), fail);
            }
        });
        assert_eq!(syncs.load(Ordering::Relaxed), if fail { 1 } else { 2 });
    }

    #[test]
    fn overlapping_submissions_share_the_next_fence() {
        simultaneous(false);
    }

    #[test]
    fn failed_fence_releases_every_waiter_without_publication() {
        simultaneous(true);
    }
}
