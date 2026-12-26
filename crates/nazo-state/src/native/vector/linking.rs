//! Only graph edges may lag an acknowledged insertion. The vector and its
//! metadata are already resident. Never queue WAL work or commands here.
use super::diskann_store::NativeVector;
use parking_lot::{Condvar, Mutex};
use std::{
    cell::OnceCell,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread,
};

pub struct Link {
    owner: Weak<NativeVector>,
    slot: u32,
    query: Vec<f32>,
}

impl Link {
    pub fn run(self) {
        if let Some(nv) = self.owner.upgrade() {
            let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                nv.link_slot(self.slot, &self.query).is_ok()
            }))
            .unwrap_or(false);
            nv.links.complete(ok);
        }
    }
}

/// The host owns scheduling. Embedded stores and exhausted queues link inline.
pub struct Linkers {
    start: Box<dyn Fn() -> std::io::Result<mpsc::SyncSender<Link>> + Sync + Send>,
    tx: OnceLock<Option<mpsc::SyncSender<Link>>>,
}

thread_local! {
    static LOCAL: OnceCell<Arc<Linkers>> = const { OnceCell::new() };
}

impl Linkers {
    pub fn new(
        start: impl Fn() -> std::io::Result<mpsc::SyncSender<Link>> + Sync + Send + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            start: Box::new(start),
            tx: OnceLock::new(),
        })
    }

    pub fn install(self: Arc<Self>) {
        LOCAL.with(|local| {
            let _ = local.set(self);
        });
    }
}

#[derive(Default)]
pub(super) struct Pending {
    busy: AtomicBool,
    streak: AtomicU8,
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    writer: Option<thread::ThreadId>,
    active: usize,
    readers: usize,
    failed: bool,
}

impl Pending {
    pub(super) fn offer(
        &self,
        owner: &Weak<NativeVector>,
        slot: u32,
        query: Vec<f32>,
    ) -> Result<(), Vec<f32>> {
        LOCAL.with(|local| {
            let Some(group) = local.get() else {
                return Err(query);
            };
            let mut state = self.state.lock();
            if state.readers != 0 || state.failed {
                return Err(query);
            }
            // Multiple reactors already build in parallel. Only recruit help
            // for a sustained run from one producer, never a lone insertion.
            let writer = thread::current().id();
            let streak = if state.writer.replace(writer) == Some(writer) {
                self.streak.load(Ordering::Relaxed)
            } else {
                0
            };
            if streak < 8 {
                self.streak.store(streak + 1, Ordering::Relaxed);
                return Err(query);
            }
            let Some(tx) = group.tx.get_or_init(|| (group.start)().ok()) else {
                return Err(query);
            };
            let link = Link {
                owner: owner.clone(),
                slot,
                query,
            };
            match tx.try_send(link) {
                Ok(()) => {
                    state.active += 1;
                    self.busy.store(true, Ordering::Release);
                    Ok(())
                }
                Err(mpsc::TrySendError::Full(link) | mpsc::TrySendError::Disconnected(link)) => {
                    Err(link.query)
                }
            }
        })
    }

    fn complete(&self, ok: bool) {
        let mut state = self.state.lock();
        state.failed |= !ok;
        state.active -= 1;
        if state.active == 0 {
            self.busy.store(state.failed, Ordering::Release);
            self.ready.notify_all();
        }
    }

    /// Stop new handoffs during a drain. A continuous writer cannot starve
    /// a graph reader or race deletion with a queued link to a recycled ID.
    pub(super) fn drain(&self) -> bool {
        // A graph consumer ends a write burst. Subsequent inserts stay
        // inline during mixed traffic instead of stalling every search.
        if self.streak.load(Ordering::Relaxed) != 0 {
            self.streak.store(0, Ordering::Relaxed);
        }
        if !self.busy.load(Ordering::Acquire) {
            return true;
        }
        let mut state = self.state.lock();
        if state.active != 0 {
            state.readers += 1;
            while state.active != 0 {
                self.ready.wait(&mut state);
            }
            state.readers -= 1;
        }
        !state.failed
    }
}
