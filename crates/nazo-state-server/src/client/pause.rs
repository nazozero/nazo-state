//! Protocol admission uses per-connection activity cells. Ordinary commands do
//! not contend on a global reader count; a pause transition closes admission,
//! waits for already admitted commands, then publishes its deadline.
use super::{Record, Registry};
use crate::{
    engine::Engine,
    resp::{self, Args},
};
#[cfg(feature = "replication")]
use std::io;
use std::{
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, TryLockError,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering, compiler_fence},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const UNINITIALIZED: u8 = 0;
const STRONG: u8 = 1;
const PRIVATE: u8 = 2;
#[cfg(target_os = "linux")]
const GLOBAL: u8 = 3;
static MEMBARRIER: AtomicU8 = AtomicU8::new(UNINITIALIZED);
#[cfg(all(test, target_os = "linux"))]
pub(crate) static FORCE_EXPEDITED_FAILURE_FOR_TEST: AtomicBool = AtomicBool::new(false);

pub(crate) fn init_membarrier() {
    if MEMBARRIER.load(Ordering::Relaxed) != UNINITIALIZED {
        return;
    }
    #[cfg(target_os = "linux")]
    let enabled = {
        const CMD_QUERY: libc::c_int = 0;
        const CMD_PRIVATE_EXPEDITED: libc::c_int = 8;
        const CMD_REGISTER_PRIVATE_EXPEDITED: libc::c_int = 16;
        unsafe {
            let mask = libc::syscall(libc::SYS_membarrier, CMD_QUERY, 0);
            mask > 0
                && (mask as libc::c_int & CMD_PRIVATE_EXPEDITED) != 0
                && libc::syscall(libc::SYS_membarrier, CMD_REGISTER_PRIVATE_EXPEDITED, 0) == 0
                && libc::syscall(libc::SYS_membarrier, CMD_PRIVATE_EXPEDITED, 0) == 0
        }
    };
    #[cfg(not(target_os = "linux"))]
    let enabled = false;
    // Concurrent registrations can finish after another thread has already
    // fallen back. Only the first probe may publish an initial strategy.
    let _ = MEMBARRIER.compare_exchange(
        UNINITIALIZED,
        if enabled { PRIVATE } else { STRONG },
        Ordering::Release,
        Ordering::Relaxed,
    );
}

#[inline(always)]
pub(crate) fn membarrier_enabled() -> bool {
    MEMBARRIER.load(Ordering::Relaxed) == PRIVATE
}

/// After a private barrier fails, future entrants use strong stores. A worker
/// may already have selected a relaxed store and been descheduled before it.
/// Keep issuing global barriers on the cold control path for that case, even
/// when another instance is still in the middle of its own fallback.
#[cold]
fn membarrier_expedited() {
    #[cfg(target_os = "linux")]
    match MEMBARRIER.load(Ordering::SeqCst) {
        PRIVATE => {
            const CMD_PRIVATE_EXPEDITED: libc::c_int = 8;
            #[cfg(test)]
            let inject = FORCE_EXPEDITED_FAILURE_FOR_TEST.swap(false, Ordering::SeqCst);
            #[cfg(not(test))]
            let inject = false;
            if !inject
                && unsafe { libc::syscall(libc::SYS_membarrier, CMD_PRIVATE_EXPEDITED, 0) } == 0
            {
                return;
            }
            MEMBARRIER.store(GLOBAL, Ordering::SeqCst);
            return global_barrier();
        }
        GLOBAL => return global_barrier(),
        _ => {}
    }
    std::sync::atomic::fence(Ordering::SeqCst);
}

#[cfg(target_os = "linux")]
fn global_barrier() {
    const CMD_GLOBAL: libc::c_int = 1;
    // Never acknowledge an exclusive transition without ordering prior entrants.
    if unsafe { libc::syscall(libc::SYS_membarrier, CMD_GLOBAL, 0) } != 0 {
        panic!(
            "Linux membarrier fallback failed: {}",
            std::io::Error::last_os_error()
        );
    }
}

const ALL: u64 = 1 << 63;
const DEADLINE: u64 = ALL - 1;
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Barrier {
    None,
    Pause,

    Resume,
}

impl Barrier {
    // UNPAUSE ignores only the client pause it clears. It still waits for
    // controller transitions.
    fn blocked(self, pause: &Pause, writes: bool) -> bool {
        if self == Self::Resume {
            pause.transition.load(Ordering::SeqCst)
        } else {
            pause.blocked(writes)
        }
    }

    fn wait_kind(self) -> WaitKind {
        if self == Self::Resume {
            WaitKind::Resume
        } else {
            WaitKind::Work
        }
    }
}

pub(crate) struct Classification {
    pub(crate) writes: bool,
    pub(crate) allow_busy: bool,
}

#[derive(Default)]
pub(crate) struct Pause {
    transition: AtomicBool,
    // Ownership and waiter notification share one atomic transition: an old
    // owner must never clear a newly admitted owner's contention bit.
    monitor: AtomicU8,
    state: AtomicU64,
    shutdown: AtomicU64,
    #[cfg(feature = "replication")]
    failover: AtomicU64,
    modes: OnceLock<crate::modes::Modes>,
    control: Mutex<()>,
    controller: Mutex<Option<std::thread::Thread>>,
}

pub(crate) struct FastActivity<'a> {
    record: &'a Record,
    pause: &'a Pause,
    membarrier: bool,
}

pub(crate) struct MonitorToken<'a>(&'a Registry);

impl Drop for MonitorToken<'_> {
    #[cold]
    fn drop(&mut self) {
        if self.0.pause.monitor.swap(0, Ordering::AcqRel) & 2 != 0 {
            self.0.wake_waiting();
        }
    }
}

impl<'a> FastActivity<'a> {
    #[inline(always)]
    pub(crate) fn enter_with(record: &'a Record, pause: &'a Pause, membarrier: bool) -> Self {
        if membarrier {
            record.executing.store(true, Ordering::Relaxed);
            compiler_fence(Ordering::SeqCst);
        } else {
            record.executing.store(true, Ordering::SeqCst);
        }
        Self {
            record,
            pause,
            membarrier,
        }
    }
}

impl Drop for FastActivity<'_> {
    #[inline(always)]
    fn drop(&mut self) {
        if self.membarrier {
            compiler_fence(Ordering::SeqCst);
            self.record.executing.store(false, Ordering::Release);
            compiler_fence(Ordering::SeqCst);
            if self.pause.transition.load(Ordering::Relaxed) {
                self.pause.unpark_controller();
            }
        } else {
            self.record.executing.store(false, Ordering::SeqCst);
            if self.pause.transition.load(Ordering::SeqCst) {
                self.pause.unpark_controller();
            }
        }
    }
}

pub(crate) enum Admission<'a> {
    Active { _activity: Activity<'a> },
    Exclusive { _exclusive: Exclusive<'a> },
    Blocked(Wait),
}
pub(crate) struct Activity<'a> {
    record: &'a Record,
    pause: &'a Pause,
    monitor: Option<&'a Registry>,
}
pub(crate) struct Exclusive<'a> {
    registry: &'a Registry,
    control: Option<MutexGuard<'a, ()>>,
}
pub(crate) struct Wait {
    pause: Arc<Pause>,
    writes: bool,
    deadline: Option<Instant>,
    kind: WaitKind,
}

#[derive(Clone, Copy)]
enum WaitKind {
    Work,
    Resume,

    Monitor,
    #[cfg(feature = "replication")]
    Replication,
}

fn millis(at: Instant) -> u64 {
    crate::engine::clock()
        .sample_at(at)
        .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

impl Pause {
    pub(crate) fn bind_modes(&self, modes: &crate::modes::Modes) {
        let _ = self.modes.set(modes.clone());
    }

    #[inline]
    fn set_mode(&self, bits: u32, enabled: bool, order: Ordering) {
        if let Some(modes) = self.modes.get() {
            modes.set_to(bits, enabled, order);
        }
    }

    #[cold]
    fn unpark_controller(&self) {
        if let Some(controller) = self.controller.lock().unwrap().as_ref() {
            controller.unpark();
        }
    }

    fn acquire_monitor(&self) -> bool {
        let mut observed = self.monitor.load(Ordering::Acquire);
        loop {
            let busy = observed & 1 != 0;
            let next = if busy { observed | 2 } else { 1 };
            match self
                .monitor
                .compare_exchange(observed, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return !busy,
                Err(current) => observed = current,
            }
        }
    }
    fn lifecycle_pending(&self) -> bool {
        if self.shutdown.load(Ordering::SeqCst) != 0 {
            return true;
        }
        #[cfg(feature = "replication")]
        {
            self.failover.load(Ordering::SeqCst) != 0
        }
        #[cfg(not(feature = "replication"))]
        {
            false
        }
    }
    fn blocked(&self, writes: bool) -> bool {
        if self.transition.load(Ordering::SeqCst) {
            return true;
        }
        self.state_blocked(writes)
    }
    fn state_blocked(&self, writes: bool) -> bool {
        if writes && self.lifecycle_pending() {
            return true;
        }
        self.client_blocked(writes)
    }
    fn client_blocked(&self, writes: bool) -> bool {
        let state = self.state.load(Ordering::Acquire);
        if state == 0 {
            return false;
        }
        if state & DEADLINE <= millis(Instant::now()) {
            if self
                .state
                .compare_exchange(state, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                self.set_mode(crate::modes::PAUSE_STATE, false, Ordering::Release);
            }
            return false;
        }
        writes || state & ALL != 0
    }
}

impl Wait {
    fn new(pause: Arc<Pause>, writes: bool, kind: WaitKind) -> Self {
        let mut wait = Self {
            pause,
            writes,
            deadline: None,
            kind,
        };
        wait.refresh_deadline();
        wait
    }
    fn refresh_deadline(&mut self) {
        #[cfg(feature = "replication")]
        if matches!(self.kind, WaitKind::Replication) {
            self.deadline = if !self.pause.transition.load(Ordering::SeqCst)
                && self.pause.monitor.load(Ordering::Acquire) & 1 == 0
            {
                UNIX_EPOCH
                    .checked_add(Duration::from_millis(
                        self.pause.state.load(Ordering::Acquire) & DEADLINE,
                    ))
                    .and_then(|wall| crate::engine::clock().to_instant(wall))
            } else {
                None
            };
            return;
        }
        if self.writes && self.pause.lifecycle_pending() {
            self.deadline = None;
            return;
        }
        if matches!(self.kind, WaitKind::Monitor)
            && self.pause.monitor.load(Ordering::Acquire) & 1 != 0
        {
            self.deadline = None;
            return;
        }

        if self.pause.transition.load(Ordering::Acquire) {
            self.deadline = None;
            return;
        }
        if matches!(self.kind, WaitKind::Resume) {
            self.deadline = None;
            return;
        }
        self.deadline = UNIX_EPOCH
            .checked_add(Duration::from_millis(
                self.pause.state.load(Ordering::Acquire) & DEADLINE,
            ))
            .and_then(|wall| crate::engine::clock().to_instant(wall));
    }
    pub(crate) fn poll(&mut self) -> bool {
        let ready = match self.kind {
            WaitKind::Resume => !self.pause.transition.load(Ordering::SeqCst),
            WaitKind::Monitor => {
                // A wake does not reserve the permit. Another command may
                // acquire it before this waiter is polled, so re-arm the
                // current owner's notification before sleeping again.
                self.pause.monitor.fetch_or(2, Ordering::AcqRel) & 1 == 0
                    && !self.pause.blocked(self.writes)
            }
            #[cfg(feature = "replication")]
            WaitKind::Replication => {
                !self.pause.transition.load(Ordering::SeqCst)
                    && self.pause.monitor.fetch_or(2, Ordering::AcqRel) & 1 == 0
                    && !self.pause.client_blocked(self.writes)
            }

            _ => !self.pause.blocked(self.writes),
        };
        if !ready {
            self.refresh_deadline();
        }
        ready
    }
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
}

impl Drop for Activity<'_> {
    fn drop(&mut self) {
        if membarrier_enabled() {
            compiler_fence(Ordering::SeqCst);
            self.record.executing.store(false, Ordering::Release);
            compiler_fence(Ordering::SeqCst);
            if let Some(registry) = self.monitor
                && self.pause.monitor.swap(0, Ordering::AcqRel) & 2 != 0
            {
                registry.wake_waiting();
            }
            if self.pause.transition.load(Ordering::Relaxed) {
                self.pause.unpark_controller();
            }
        } else {
            self.record.executing.store(false, Ordering::SeqCst);
            if let Some(registry) = self.monitor
                && self.pause.monitor.swap(0, Ordering::AcqRel) & 2 != 0
            {
                registry.wake_waiting();
            }
            if self.pause.transition.load(Ordering::SeqCst) {
                // unpark retains a permit if completion races the controller's
                // final scan. No reactor waits for the control mutex just to leave
                // an activity cell.
                self.pause.unpark_controller();
            }
        }
    }
}
impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        self.registry
            .pause
            .transition
            .store(false, Ordering::SeqCst);
        self.registry
            .pause
            .set_mode(crate::modes::PAUSE_TRANSITION, false, Ordering::Release);
        *self.registry.pause.controller.lock().unwrap() = None;
        drop(self.control.take());
        for client in self.registry.live() {
            if client.waiting.load(Ordering::Acquire) {
                client.wake();
            }
        }
    }
}

impl Registry {
    /// Cold entry for a background owner that has no client activity and holds
    /// no history, cluster, apply or storage guard. Command owners must keep
    /// their existing Exclusive instead of entering this boundary again.
    #[cfg(feature = "replication")]
    pub(crate) fn background_transition(&self) -> io::Result<Exclusive<'_>> {
        let control = self.pause.control.lock().unwrap();
        // A finishing shutdown can leave admission closed after releasing
        // control. Do not take over that owner's transition or reopen it.
        if self.pause.transition.load(Ordering::SeqCst) {
            return Err(io::Error::other("service admission is already closing"));
        }
        let exclusive = Exclusive {
            registry: self,
            control: Some(control),
        };
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause
            .set_mode(crate::modes::PAUSE_TRANSITION, true, Ordering::SeqCst);
        self.pause.transition.store(true, Ordering::SeqCst);
        membarrier_expedited();
        self.await_activities();
        membarrier_expedited();
        // Exclusive's existing Drop reopens the transient gate and wakes
        // waiters; CLIENT PAUSE and failover/shutdown generations stay intact.
        Ok(exclusive)
    }

    #[cfg(feature = "replication")]
    pub(crate) fn failover_request(&self, generation: u64) {
        self.pause
            .set_mode(crate::modes::FAILOVER, generation != 0, Ordering::SeqCst);
        self.pause.failover.store(generation, Ordering::SeqCst);
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_cancel(&self, generation: u64) {
        if self
            .pause
            .failover
            .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.pause
                .set_mode(crate::modes::FAILOVER, false, Ordering::Release);
        }
        self.wake_waiting();
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_quiesce(&self, db: &impl Engine, generation: u64) {
        let _control = self.pause.control.lock().unwrap();
        if self.pause.failover.load(Ordering::SeqCst) != generation
            || self.pause.shutdown.load(Ordering::Acquire) != 0
        {
            return;
        }
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause
            .set_mode(crate::modes::PAUSE_TRANSITION, true, Ordering::SeqCst);
        self.pause.transition.store(true, Ordering::SeqCst);
        membarrier_expedited();
        self.await_activities();
        membarrier_expedited();
        db.set_expiry_pause(DEADLINE);
        self.pause.transition.store(false, Ordering::SeqCst);
        self.pause
            .set_mode(crate::modes::PAUSE_TRANSITION, false, Ordering::Release);
        *self.pause.controller.lock().unwrap() = None;
        self.wake_waiting();
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_resume(&self, db: &impl Engine, generation: u64) {
        let _control = self.pause.control.lock().unwrap();
        if self
            .pause
            .failover
            .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.pause
                .set_mode(crate::modes::FAILOVER, false, Ordering::Release);
            db.set_expiry_pause(if self.pause.lifecycle_pending() {
                DEADLINE
            } else {
                self.pause.state.load(Ordering::Acquire) & DEADLINE
            });
            self.wake_waiting();
        }
    }
    pub(crate) fn shutdown_request(&self, generation: u64) {
        self.pause
            .set_mode(crate::modes::SHUTDOWN, generation != 0, Ordering::SeqCst);
        self.pause.shutdown.store(generation, Ordering::SeqCst);
    }
    pub(crate) fn shutdown_quiesce(&self, db: &impl Engine, generation: u64, finishing: bool) {
        let _control = self.pause.control.lock().unwrap();
        if self.pause.shutdown.load(Ordering::SeqCst) != generation {
            return;
        }
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause
            .set_mode(crate::modes::PAUSE_TRANSITION, true, Ordering::SeqCst);
        self.pause.transition.store(true, Ordering::SeqCst);
        membarrier_expedited();
        self.await_activities();
        membarrier_expedited();
        db.set_expiry_pause(DEADLINE);
        if !finishing {
            self.pause.transition.store(false, Ordering::SeqCst);
            self.pause
                .set_mode(crate::modes::PAUSE_TRANSITION, false, Ordering::Release);
            *self.pause.controller.lock().unwrap() = None;
        }
        self.wake_waiting();
    }
    pub(crate) fn shutdown_resume(&self, db: &impl Engine, generation: u64) {
        let _control = self.pause.control.lock().unwrap();
        if self
            .pause
            .shutdown
            .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.pause
                .set_mode(crate::modes::SHUTDOWN, false, Ordering::Release);
            db.set_expiry_pause(if self.pause.lifecycle_pending() {
                DEADLINE
            } else {
                self.pause.state.load(Ordering::Acquire) & DEADLINE
            });

            self.pause.transition.store(false, Ordering::SeqCst);
            self.pause
                .set_mode(crate::modes::PAUSE_TRANSITION, false, Ordering::Release);
            *self.pause.controller.lock().unwrap() = None;
            self.wake_waiting();
        }
    }
    pub(crate) fn shutdown_close(&self) {
        for client in self.live() {
            client.closed.store(true, Ordering::Release);
            client.wake();
        }
    }
    pub(crate) fn wake_waiting(&self) {
        for client in self.live() {
            if client.waiting.load(Ordering::Acquire) {
                client.wake();
            }
        }
    }

    /// Previously blocked clients are resumed by the normal event-loop turn,
    /// never by the restricted BUSY loop. Keep their timeout/ACK work outside
    /// local CLIENT PAUSE and
    /// MONITOR ordering. Independent failover/shutdown write admission must
    /// still allow replication to catch up before the role changes.
    #[cfg(feature = "replication")]
    pub(crate) fn admit_replication<'a>(
        &'a self,
        record: &'a Record,
        writes: impl FnOnce() -> bool,
    ) -> Admission<'a> {
        record.executing.store(true, Ordering::SeqCst);
        let mut activity = Activity {
            record,
            pause: &self.pause,
            monitor: None,
        };
        let writes = self.pause.state.load(Ordering::Acquire) != 0 && writes();
        if self.pause.transition.load(Ordering::SeqCst) || self.pause.client_blocked(writes) {
            drop(activity);
            return Admission::Blocked(Wait::new(
                self.pause.clone(),
                writes,
                WaitKind::Replication,
            ));
        }
        if self.diagnostics.monitors.active() {
            if !self.pause.acquire_monitor() {
                drop(activity);
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    writes,
                    WaitKind::Replication,
                ));
            }
            activity.monitor = Some(self);
        }
        Admission::Active {
            _activity: activity,
        }
    }

    pub(crate) fn admit_wait<'a>(
        &'a self,
        record: &'a Record,
        writes: Option<bool>,
    ) -> Admission<'a> {
        record.executing.store(true, Ordering::SeqCst);
        let activity = Activity {
            record,
            pause: &self.pause,
            monitor: None,
        };

        if let Some(writes) = writes
            && self.pause.blocked(writes)
        {
            let kind = WaitKind::Work;
            drop(activity);
            return Admission::Blocked(Wait::new(self.pause.clone(), writes, kind));
        }
        Admission::Active {
            _activity: activity,
        }
    }

    fn await_activities(&self) {
        let clients = self
            .clients
            .lock()
            .unwrap()
            .values()
            .filter_map(std::sync::Weak::upgrade)
            .collect::<Vec<_>>();
        while clients
            .iter()
            .any(|client| client.executing.load(Ordering::SeqCst))
        {
            #[cfg(test)]
            crate::turn_admission_tests::controller_waiting_for_activity(|| {
                clients
                    .iter()
                    .any(|client| client.executing.load(Ordering::SeqCst))
            });
            std::thread::park();
        }
    }

    #[cfg(feature = "replication")]
    pub(crate) fn replication_paused(&self) -> bool {
        self.pause.transition.load(Ordering::SeqCst) || self.pause.client_blocked(true)
    }
    #[cfg(feature = "replication")]
    pub(crate) fn with_replication_active<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        // A cold control lock orders this background action with PAUSE/BUSY.
        // try_lock prevents a reactor from blocking on a transition it serves.
        let _control = self.pause.control.try_lock().ok()?;
        if self.replication_paused() {
            return None;
        }
        Some(run())
    }
    pub(crate) fn with_maintenance<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        // IDMP cleanup continues during CLIENT PAUSE; the storage scheduler
        // independently suspends ordinary key/field expiry. Still order the
        // whole cycle with pause publication.
        let _control = self.pause.control.try_lock().ok()?;
        if self.pause.transition.load(Ordering::Acquire) || self.pause.lifecycle_pending() {
            return None;
        }
        Some(run())
    }
    pub(crate) fn memory_paused(&self) -> bool {
        self.pause.transition.load(Ordering::Acquire)
            || self.pause.lifecycle_pending()
            || self.pause.client_blocked(true)
    }
    #[cfg(all(test, feature = "replication"))]
    pub(crate) fn pause_active(&self) -> bool {
        self.pause.transition.load(Ordering::Acquire)
            || self.pause.lifecycle_pending()
            || self.pause.state.load(Ordering::Acquire) != 0
    }
    #[cfg(test)]
    pub(crate) fn admit<'a>(
        &'a self,
        record: &'a Record,
        exclusive: bool,
        classify: impl Fn() -> Option<bool>,
    ) -> Admission<'a> {
        self.admit_command(
            record,
            if exclusive {
                Barrier::Pause
            } else {
                Barrier::None
            },
            || {
                classify().map(|writes| Classification {
                    writes,
                    allow_busy: false,
                })
            },
        )
    }

    #[inline(always)]
    pub(crate) fn fast_activity_with<'a>(
        &'a self,
        record: &'a Record,
        membarrier: bool,
    ) -> FastActivity<'a> {
        FastActivity::enter_with(record, &self.pause, membarrier)
    }

    #[cold]
    pub(crate) fn try_acquire_monitor(&self) -> Option<MonitorToken<'_>> {
        self.pause.acquire_monitor().then(|| MonitorToken(self))
    }

    pub(crate) fn admit_command<'a>(
        &'a self,
        record: &'a Record,
        barrier: Barrier,
        classify: impl Fn() -> Option<Classification>,
    ) -> Admission<'a> {
        if membarrier_enabled() {
            record.executing.store(true, Ordering::Relaxed);
            compiler_fence(Ordering::SeqCst);
        } else {
            record.executing.store(true, Ordering::SeqCst);
        }
        let mut activity = Activity {
            record,
            pause: &self.pause,
            monitor: None,
        };
        // Classification is cold: no catalog lookup or command-clock sample
        // is needed while admission is open and no pause is configured.

        let paused = if let Some(modes) = self.pause.modes.get() {
            (modes.raw()
                & (crate::modes::PAUSE_TRANSITION
                    | crate::modes::PAUSE_STATE
                    | crate::modes::SHUTDOWN
                    | crate::modes::FAILOVER))
                != 0
        } else {
            self.pause.transition.load(Ordering::SeqCst)
                || self.pause.lifecycle_pending()
                || self.pause.state.load(Ordering::Acquire) != 0
        };
        if paused && let Some(class) = classify() {
            let writes = class.writes;
            if barrier.blocked(&self.pause, writes) {
                drop(activity);
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    writes,
                    barrier.wait_kind(),
                ));
            }
        }
        if barrier == Barrier::None {
            if self.diagnostics.monitors.active()
                && let Some(class) = classify()
                && !class.allow_busy
            {
                if !self.pause.acquire_monitor() {
                    drop(activity);
                    return Admission::Blocked(Wait::new(
                        self.pause.clone(),
                        class.writes,
                        WaitKind::Monitor,
                    ));
                }
                activity.monitor = Some(self);
            }
            return Admission::Active {
                _activity: activity,
            };
        }
        drop(activity);
        let control = match self.pause.control.try_lock() {
            Ok(control) => control,
            Err(TryLockError::WouldBlock) => {
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    classify().is_some_and(|class| class.writes),
                    barrier.wait_kind(),
                ));
            }
            Err(TryLockError::Poisoned(error)) => {
                panic!("client admission control poisoned: {error}")
            }
        };
        // Finishing shutdown retains its transition after releasing control.
        // Invalid arguments have no classification, but must not replace that
        // owner's closing gate with an Exclusive whose Drop would reopen it.
        if self.pause.transition.load(Ordering::SeqCst) {
            return Admission::Blocked(Wait::new(
                self.pause.clone(),
                classify().is_some_and(|class| class.writes),
                barrier.wait_kind(),
            ));
        }
        if let Some(class) = classify()
            && barrier.blocked(&self.pause, class.writes)
        {
            return Admission::Blocked(Wait::new(
                self.pause.clone(),
                class.writes,
                barrier.wait_kind(),
            ));
        }
        // SeqCst supplies the store/load ordering between this transition and
        // each connection's activity announcement. They cannot both miss one
        // another; an overlapping command either waits or is awaited.
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());

        self.pause
            .set_mode(crate::modes::PAUSE_TRANSITION, true, Ordering::SeqCst);
        self.pause.transition.store(true, Ordering::SeqCst);
        membarrier_expedited();
        #[cfg(test)]
        crate::turn_admission_tests::transition_published();
        self.await_activities();
        membarrier_expedited();
        Admission::Exclusive {
            _exclusive: Exclusive {
                registry: self,
                control: Some(control),
            },
        }
    }

    pub(crate) fn pause_snapshot(&self) -> Pending {
        Pending {
            state: self.pause.state.load(Ordering::Acquire),
            changed: false,
        }
    }

    pub(crate) fn pause_command(
        &self,
        db: &impl Engine,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> bool {
        if !control(args) {
            return false;
        }
        let mut pending = self.pause_snapshot();
        if !pending.command(args, db.command_time(), out) {
            return false;
        }
        self.publish_pause(db, pending);
        true
    }

    pub(crate) fn publish_pause(&self, db: &impl Engine, pending: Pending) {
        if pending.changed {
            debug_assert!(self.pause.transition.load(Ordering::Acquire));
            db.set_expiry_pause(if self.pause.lifecycle_pending() {
                DEADLINE
            } else {
                pending.state & DEADLINE
            });
            self.pause.set_mode(
                crate::modes::PAUSE_STATE,
                pending.state != 0,
                Ordering::Release,
            );
            self.pause.state.store(pending.state, Ordering::Release);
        }
    }
}

#[inline]
pub(crate) fn changes_replication_role(word: &[u8]) -> bool {
    #[cfg(feature = "replication")]
    {
        word.eq_ignore_ascii_case(b"REPLICAOF") || word.eq_ignore_ascii_case(b"SLAVEOF")
    }
    #[cfg(not(feature = "replication"))]
    {
        let _ = word;
        false
    }
}
pub(crate) fn control(args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(b"CLIENT")
        && args.get(1).is_some_and(|sub| {
            sub.eq_ignore_ascii_case(b"PAUSE") || sub.eq_ignore_ascii_case(b"UNPAUSE")
        })
}

#[derive(Clone, Copy)]
pub(crate) struct Pending {
    state: u64,
    changed: bool,
}
impl Pending {
    pub(crate) fn command(&mut self, args: Args<'_>, at: Instant, out: &mut Vec<u8>) -> bool {
        if !control(args) {
            return false;
        }
        if args.at(1).eq_ignore_ascii_case(b"UNPAUSE") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"client|unpause");
            } else {
                self.state = 0;
                self.changed = true;
                out.extend_from_slice(resp::OK);
            }
            return true;
        }
        if args.len() < 3 {
            resp::wrong_arity(out, b"client|pause");
            return true;
        }
        if args.len() > 4 {
            resp::error(
                out,
                &format!(
                    "-ERR unknown subcommand or wrong number of arguments for '{}'. Try CLIENT HELP.",
                    String::from_utf8_lossy(args.at(1)),
                ),
            );
            return true;
        }
        let all = match args.get(3) {
            None => true,
            Some(mode) if mode.eq_ignore_ascii_case(b"ALL") => true,
            Some(mode) if mode.eq_ignore_ascii_case(b"WRITE") => false,
            _ => {
                resp::error(out, "-ERR CLIENT PAUSE mode must be WRITE or ALL");
                return true;
            }
        };
        let Ok(timeout) = crate::commands::integer::<i64>(args.at(2)) else {
            resp::error(out, "-ERR timeout is not an integer or out of range");
            return true;
        };
        if timeout < 0 {
            resp::error(out, "-ERR timeout is negative");
            return true;
        }
        let now = millis(at);
        let Some(end) = now
            .checked_add(timeout as u64)
            .filter(|end| *end <= DEADLINE)
        else {
            resp::error(out, "-ERR timeout is out of range");
            return true;
        };
        if self.state & DEADLINE <= now {
            self.state = 0;
        }
        let previous = self.state;
        self.state = (previous & DEADLINE).max(if timeout == 0 { 0 } else { end });
        if self.state > now && (all || previous & ALL != 0) {
            self.state |= ALL;
        }
        self.changed = true;
        out.extend_from_slice(resp::OK);
        true
    }
}

#[cfg(test)]
mod finishing_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn maintenance_expires_producers_during_pause_and_resumes() {
        use nazo_state::native::{Native, NativeBackend};

        let registry = Registry::default();
        let controller = Record::new(1);
        registry.register(&controller);
        let db = crate::memory::Memory::new(2);
        let stream = Native::new(&db);
        stream.xadd(b"s", b"1-0", &[(b"f", b"value")]).unwrap();
        stream
            .xidmprecord(b"s", b"producer", b"chosen", b"1-0")
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(600);
        db.native_expire(b"s", Some(deadline)).unwrap();

        let barrier = registry.admit(&controller, true, || Some(false));
        registry.publish_pause(
            &db,
            Pending {
                state: millis(Instant::now()) + 60_000,
                changed: true,
            },
        );
        assert!(registry.with_maintenance(|| Engine::sweep(&db)).is_none());
        drop(barrier);
        #[cfg(feature = "replication")]
        assert!(registry.replication_paused());
        registry
            .with_maintenance(|| Engine::sweep(&db))
            .unwrap()
            .unwrap();
        stream
            .visit_xinfo_stream(b"s", |info| {
                assert_eq!((info.producer.entries, info.producer.added), (0, 1));
                Ok(())
            })
            .unwrap();
        assert_eq!(db.expiration(b"s"), Some(Some(deadline)));
        assert_eq!(stream.xlen(b"s").unwrap(), 1);

        let barrier = registry.admit(&controller, true, || Some(false));
        registry.publish_pause(
            &db,
            Pending {
                state: 0,
                changed: true,
            },
        );
        drop(barrier);

        assert_eq!(registry.with_maintenance(|| 1), Some(1));
    }

    #[test]
    fn transition_waits_for_running_commands_including_closed_transports() {
        for closed in [false, true] {
            let registry = Registry::default();
            let writer = Record::new(1);
            let controller = Record::new(2);
            registry.register(&writer);
            registry.register(&controller);
            std::thread::scope(|scope| {
                let activity = registry.admit(&writer, false, || Some(true));
                if closed {
                    writer.closed.store(true, Ordering::Release);
                    assert!(registry.live().iter().all(|record| record.id != writer.id));
                }
                let (acquired, result) = mpsc::channel();
                let gate = &registry;
                let controller = &controller;
                scope.spawn(move || {
                    let _barrier = gate.admit(controller, true, || Some(false));
                    acquired.send(()).unwrap();
                });
                let until = Instant::now() + Duration::from_secs(2);
                while !registry.pause.transition.load(Ordering::Acquire) {
                    assert!(
                        Instant::now() < until,
                        "controller never entered its barrier"
                    );
                    std::thread::yield_now();
                }
                assert!(
                    result.try_recv().is_err(),
                    "barrier overtook an admitted command"
                );
                drop(activity);
                result.recv_timeout(Duration::from_secs(2)).unwrap();
            });
        }
    }

    #[test]
    fn transition_keeps_reactors_available_while_commands_wait() {
        let registry = Registry::default();
        let controller = Record::new(1);
        let ordinary = Record::new(2);
        for record in [&controller, &ordinary] {
            registry.register(record);
        }
        std::thread::scope(|scope| {
            let barrier = registry.admit(&controller, true, || Some(false));
            let (finished, result) = mpsc::channel();
            let (gate, ordinary) = (&registry, &ordinary);
            scope.spawn(move || {
                let queued = gate.admit(ordinary, false, || Some(false));
                assert!(matches!(queued, Admission::Blocked(_)));
                finished.send(()).unwrap();
            });
            result
                .recv_timeout(Duration::from_secs(2))
                .expect("reactor waited on the controller's mutex");
            drop(barrier);
        });
    }
}
