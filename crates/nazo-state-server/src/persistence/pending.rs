//! EXEC keeps CONFIG order while delaying the physical AOF switch until the
//! native commit. Redis also postpones an initial AOF rewrite until EXEC ends.
use super::*;
use std::{cell::RefCell, rc::Rc};

struct View {
    owner: usize,
    initial: Options,
    current: Options,
    configured: bool,
    stopped: bool,
}
impl View {
    fn snapshot_needed(&self) -> bool {
        self.current.appendonly && (!self.initial.appendonly || self.stopped)
    }
}
thread_local! {
    static VIEW: RefCell<Option<Rc<RefCell<View>>>> = const { RefCell::new(None) };
}
fn with_view<T>(owner: &Persistence, read: impl FnOnce(&View) -> T) -> Option<T> {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let view = slot.as_ref()?.borrow();
        (view.owner == owner as *const Persistence as usize).then(|| read(&view))
    })
}
pub(super) fn options(owner: &Persistence) -> Option<Options> {
    with_view(owner, |view| view.current.clone())
}
pub(super) fn enabled(owner: &Persistence) -> Option<bool> {
    with_view(owner, |view| view.current.appendonly)
}
pub(super) fn snapshot_needed(owner: &Persistence) -> bool {
    with_view(owner, View::snapshot_needed).unwrap_or(false)
}
pub(super) fn stopped(owner: &Persistence) -> bool {
    with_view(owner, |view| view.stopped).unwrap_or(false)
}
pub(super) fn rewrite_status(owner: &Persistence) -> Option<(bool, bool)> {
    with_view(owner, |view| {
        if view.snapshot_needed() {
            Some((false, true))
        } else if view.stopped {
            Some((false, false))
        } else {
            None
        }
    })
    .flatten()
}
pub(super) fn configure(owner: &Persistence, next: &Options) -> bool {
    VIEW.with(|slot| {
        let slot = slot.borrow();
        let Some(view) = slot.as_ref() else {
            return false;
        };
        let mut view = view.borrow_mut();
        if view.owner != owner as *const Persistence as usize {
            return false;
        }
        view.stopped |= view.current.appendonly && !next.appendonly;
        view.current = next.clone();
        view.configured = true;
        true
    })
}

/// A prepared generation has no manifest reference. On native failure its
/// files can be removed. Once publication is attempted, retain them on error:
/// a directory fsync can fail after the manifest rename has already succeeded.
struct Prepared {
    journal: Option<journal::Journal>,
    unpublished: bool,
}
impl Drop for Prepared {
    fn drop(&mut self) {
        if self.unpublished
            && let Some(journal) = self.journal.take()
        {
            let paths = vec![journal.base.clone(), journal.incr.clone()];
            drop(journal);
            journal::cleanup(paths);
        }
    }
}

pub(crate) struct Pending {
    owner: Arc<Persistence>,
    view: Rc<RefCell<View>>,
    previous: Option<Rc<RefCell<View>>>,
    installed: bool,
    prepared: Option<Prepared>,
}
impl Pending {
    pub(crate) fn begin(owner: &Arc<Persistence>) -> Self {
        let initial = owner.options();
        let view = Rc::new(RefCell::new(View {
            owner: Arc::as_ptr(owner) as usize,
            current: initial.clone(),
            initial,
            configured: false,
            stopped: false,
        }));
        let previous = VIEW.replace(Some(view.clone()));
        Self {
            owner: owner.clone(),
            view,
            previous,
            installed: true,
            prepared: None,
        }
    }

    /// Called with the final merged dataset, before the native WAL publishes.
    pub(crate) fn prepare(&mut self, db: &impl Engine) -> io::Result<()> {
        let view = self.view.borrow();
        if view.stopped && view.initial.appendonly {
            self.owner.fsync()?;
        }
        if view.snapshot_needed() {
            let snapshot = snapshot(db)?;
            let journal = journal::Journal::create(&view.current)?;
            let mut prepared = Prepared {
                journal: Some(journal),
                unpublished: true,
            };
            prepared.journal.as_mut().unwrap().prepare(&snapshot)?;
            self.prepared = Some(prepared);
        }
        Ok(())
    }

    fn detach(&mut self) {
        if self.installed {
            VIEW.set(self.previous.take());
            self.installed = false;
        }
    }

    /// No manifest, AOF handle or acknowledgement changes before this point.
    /// Other CONFIG controls have their existing ordinary execution semantics.
    pub(crate) fn commit(
        mut self,
        db: &impl Engine,
        shared: &Waiters,
        publications: &crate::pubsub::Pending<'_>,
    ) -> io::Result<()> {
        self.detach();
        let view = self.view.borrow();
        if !view.configured {
            return Ok(());
        }
        let snapshot = view.snapshot_needed();
        let next = view.current.clone();
        if snapshot {
            // Observer registration takes store guards, so it belongs after
            // command_scope has released them, never in CONFIG's child call.
            shared.primary.enable(db)?;
        }
        let mut obsolete = Vec::new();
        {
            let mut state = self.owner.state.lock().unwrap();
            if let Some(error) = &state.error {
                return Err(io::Error::other(error.clone()));
            }
            if let Some(mut prepared) = self.prepared.take() {
                prepared.unpublished = false;
                let journal = prepared.journal.take().unwrap();
                obsolete = match journal.publish() {
                    Ok(obsolete) => obsolete,
                    Err(error) => {
                        state.error = Some(error.to_string());
                        self.owner.failed.store(true, Ordering::Release);
                        return Err(error);
                    }
                };
                state.aof = Some(journal);
                state.aof_generation = state.aof_generation.wrapping_add(1);
                self.owner
                    .durable
                    .store(self.owner.sequence(), Ordering::Release);
                self.owner
                    .upstream_durable
                    .store(state.upstream_offset, Ordering::Release);
            } else if view.stopped {
                state.aof = None;
                state.aof_generation = state.aof_generation.wrapping_add(1);
                self.owner.durable_offset.store(-1, Ordering::Release);
                self.owner.upstream_durable.store(-1, Ordering::Release);
            }
            if view.stopped {
                state.scheduled_rewrite = false;
                if state.backup.active() {
                    state.backup.generation = state.backup.generation.wrapping_add(1);
                    state.backup.phase = "failed";
                    state.backup.error = "appendonly is stopped".into();
                    Persistence::clear_backup_files(&mut state);
                }
            }
            if snapshot || view.stopped {
                // The replacement snapshot contains this entire EXEC. Keep
                // replica frames and ownership coverage, and preserve the
                // independent incremental stream of a still-active BACKUP.
                let effects = publications.take_aof();
                if !effects.is_empty()
                    && let Some(writer) = &mut state.backup.writer
                {
                    let mut atomic = Vec::new();
                    crate::replication::primary::wire(&mut atomic, &[b"MULTI"]);
                    atomic.extend(effects);
                    crate::replication::primary::wire(&mut atomic, &[b"EXEC"]);
                    if let Err(error) = writer.write_all(&atomic) {
                        state.error = Some(error.to_string());
                        self.owner.failed.store(true, Ordering::Release);
                        return Err(error);
                    }
                }
            }
            self.owner.note_recording(&state);
        }
        journal::cleanup(obsolete);
        // A fresh snapshot has already synced the complete prefix. An options
        // only promotion retains ConfigBatch's existing end-of-EXEC sync rule.
        let previous_fsync = if snapshot {
            next.fsync
        } else {
            view.initial.fsync
        };
        self.owner.configure_options(next, previous_fsync)
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.detach();
    }
}
