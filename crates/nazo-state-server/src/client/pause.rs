//! Protocol admission uses per-connection activity cells. Ordinary commands do
//! not contend on a global reader count; a pause transition closes admission,
//! waits for already admitted commands, then publishes its deadline.
use super::{Record, Registry};
use crate::{
    engine::Engine,
    resp::{self, Args},
};
#[cfg(any(feature = "cluster", feature = "replication"))]
use std::io;
use std::{
    sync::{
        Arc, Mutex, MutexGuard, TryLockError,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const ALL: u64 = 1 << 63;
const DEADLINE: u64 = ALL - 1;
const SCRIPT_PENDING: u8 = 1;
#[cfg(feature = "lua")]
const EVAL_RUNNING: u8 = 2;
#[cfg(feature = "lua")]
const FUNCTION_RUNNING: u8 = 3;
const EVAL_BUSY: u8 = 4;
const FUNCTION_BUSY: u8 = 5;

pub(crate) const EVAL_BUSY_ERROR: &str =
    "-BUSY Redis is busy running a script. You can only call SCRIPT KILL or SHUTDOWN NOSAVE.";
pub(crate) const FUNCTION_BUSY_ERROR: &str =
    "-BUSY Redis is busy running a script. You can only call FUNCTION KILL or SHUTDOWN NOSAVE.";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Barrier {
    None,
    Pause,
    #[cfg(feature = "lua")]
    Script,
    Resume,
}

impl Barrier {
    // UNPAUSE ignores only the client pause it clears. It still waits for
    // controller transitions; the earlier script phase checks stay intact.
    fn blocked(self, pause: &Pause, writes: bool, interrupt: bool) -> bool {
        if self == Self::Resume {
            pause.transition.load(Ordering::SeqCst)
        } else {
            pause.blocked(writes, interrupt)
        }
    }

    fn wait_kind(self, command: bool) -> WaitKind {
        if self == Self::Resume {
            WaitKind::Resume
        } else if command {
            WaitKind::Command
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
    // Monotonic: false is possible only before the first stateful admission
    // control. It is never a current-mode cache and is never reset on resume.
    checks_required: AtomicBool,
    // Ownership and waiter notification share one atomic transition: an old
    // owner must never clear a newly admitted owner's contention bit.
    monitor: AtomicU8,
    state: AtomicU64,
    shutdown: AtomicU64,
    #[cfg(feature = "replication")]
    failover: AtomicU64,
    // True permanently closes this owner. The latch reuses the cold lock's
    // payload; ordinary admission still reads the existing transition atomic.
    control: Mutex<bool>,
    controller: Mutex<Option<std::thread::Thread>>,
    #[cfg(feature = "lua")]
    script: AtomicU8,
    #[cfg(feature = "lua")]
    script_deadline: Mutex<Option<Instant>>,
}

pub(crate) enum Admission<'a> {
    Active {
        _activity: Activity<'a>,
        #[cfg(all(feature = "lua", feature = "replication"))]
        during_script: bool,
    },
    Exclusive {
        _exclusive: Exclusive<'a>,
    },
    Blocked(Wait),
    #[cfg(feature = "lua")]
    Busy {
        message: &'static str,
        _activity: Activity<'a>,
    },
}
impl Admission<'_> {
    /// Exclusive admission has quiesced other commands, but has not entered
    /// the script storage scope yet. This owner may evict before that scope.
    pub(crate) fn script_owner(&self) -> bool {
        matches!(self, Self::Exclusive { _exclusive }
            if _exclusive.registry.pause.script_phase(Ordering::Acquire) == SCRIPT_PENDING)
    }
    #[cfg(feature = "replication")]
    pub(crate) fn during_script(&self) -> bool {
        #[cfg(feature = "lua")]
        {
            matches!(
                self,
                Self::Busy { .. }
                    | Self::Active {
                        #[cfg(all(feature = "lua", feature = "replication"))]
                        during_script: true,
                        ..
                    }
            )
        }
        #[cfg(not(feature = "lua"))]
        {
            false
        }
    }
    pub(crate) fn busy_message(&self) -> Option<&'static str> {
        match self {
            #[cfg(feature = "lua")]
            Self::Busy { message, .. } => Some(*message),
            _ => None,
        }
    }
}
pub(crate) struct Activity<'a> {
    record: &'a Record,
    pause: &'a Pause,
    monitor: Option<&'a Registry>,
}
pub(crate) struct Exclusive<'a> {
    registry: &'a Registry,
    control: Option<MutexGuard<'a, bool>>,
}
pub(crate) struct Wait {
    pause: Arc<Pause>,
    writes: bool,
    deadline: Option<Instant>,
    kind: WaitKind,
    #[cfg(feature = "lua")]
    worker: Option<Arc<AtomicBool>>,
}

#[derive(Clone, Copy)]
enum WaitKind {
    Work,
    Resume,
    #[cfg(feature = "lua")]
    ScriptWork,
    Command,
    #[cfg(feature = "lua")]
    Paused,
    #[cfg(feature = "lua")]
    Worker,
    Monitor,
    #[cfg(feature = "replication")]
    Replication,
}

#[cfg(feature = "lua")]
#[derive(Clone)]
pub(crate) struct ScriptHandle {
    pause: Arc<Pause>,
    phase: u8,
    deadline: Option<Instant>,
}

#[cfg(feature = "lua")]
impl ScriptHandle {
    /// Reaching the configured threshold enables BUSY replies. It never
    /// terminates a script; only an accepted KILL requests cancellation.
    pub(crate) fn poll(&self) {
        if self.deadline.is_some_and(|at| Instant::now() >= at) {
            let _ = self.pause.script.compare_exchange(
                self.phase,
                self.phase + 2,
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
        }
    }
}

#[cfg(feature = "lua")]
pub(crate) struct ScriptRun<'a>(&'a Registry);
#[cfg(feature = "lua")]
impl Drop for ScriptRun<'_> {
    fn drop(&mut self) {
        self.0.pause.script.store(SCRIPT_PENDING, Ordering::SeqCst);
        // Commands admitted by ALLOW_BUSY must finish registering their
        // controls/WATCH tokens before the owner publishes the storage scope.
        self.0.await_activities();
    }
}

fn millis(at: Instant) -> u64 {
    crate::engine::clock()
        .sample_at(at)
        .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

impl Pause {
    fn require_checks(&self) {
        // A later publisher that observes true must also join the SC order
        // before publishing its state. A relaxed true read is insufficient
        // for the first-publication/Activity argument below.
        if !self.checks_required.load(Ordering::SeqCst) {
            self.checks_required.store(true, Ordering::SeqCst);
        }
    }

    #[inline]
    fn script_phase(&self, ordering: Ordering) -> u8 {
        #[cfg(feature = "lua")]
        {
            self.script.load(ordering)
        }
        #[cfg(not(feature = "lua"))]
        {
            let _ = ordering;
            0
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
    fn blocked(&self, writes: bool, interrupt: bool) -> bool {
        if !interrupt && self.transition.load(Ordering::SeqCst) {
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
            let _ = self
                .state
                .compare_exchange(state, 0, Ordering::AcqRel, Ordering::Acquire);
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
            #[cfg(feature = "lua")]
            worker: None,
        };
        wait.refresh_deadline();
        wait
    }
    fn refresh_deadline(&mut self) {
        #[cfg(feature = "replication")]
        if matches!(self.kind, WaitKind::Replication) {
            self.deadline = if self.pause.script_phase(Ordering::SeqCst) == 0
                && !self.pause.transition.load(Ordering::SeqCst)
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
        #[cfg(feature = "lua")]
        if matches!(self.kind, WaitKind::ScriptWork | WaitKind::Worker) {
            self.deadline = None;
            return;
        }
        #[cfg(feature = "lua")]
        let phase = self.pause.script_phase(Ordering::SeqCst);
        #[cfg(feature = "lua")]
        if phase >= EVAL_RUNNING
            && matches!(
                self.kind,
                WaitKind::Command | WaitKind::Monitor | WaitKind::Resume
            )
        {
            self.deadline = *self.pause.script_deadline.lock().unwrap();
            if self.deadline.is_some_and(|at| at <= Instant::now()) {
                // The native observer may still be finishing a bounded piece
                // of work. Recheck without spinning on an expired timer.
                self.deadline = Instant::now().checked_add(Duration::from_millis(1));
            }
            return;
        }
        #[cfg(feature = "lua")]
        let script_paused = phase >= EVAL_BUSY && matches!(self.kind, WaitKind::Paused);
        #[cfg(not(feature = "lua"))]
        let script_paused = false;
        if self.pause.transition.load(Ordering::Acquire) && !script_paused {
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
        let phase = self.pause.script_phase(Ordering::SeqCst);
        let ready = match self.kind {
            WaitKind::Resume => {
                phase >= EVAL_BUSY || phase == 0 && !self.pause.transition.load(Ordering::SeqCst)
            }
            WaitKind::Monitor => {
                // A wake does not reserve the permit. Another command may
                // acquire it before this waiter is polled, so re-arm the
                // current owner's notification before sleeping again.
                phase >= EVAL_BUSY
                    || phase == 0
                        && self.pause.monitor.fetch_or(2, Ordering::AcqRel) & 1 == 0
                        && !self.pause.blocked(self.writes, false)
            }
            #[cfg(feature = "replication")]
            WaitKind::Replication => {
                phase == 0
                    && !self.pause.transition.load(Ordering::SeqCst)
                    && self.pause.monitor.fetch_or(2, Ordering::AcqRel) & 1 == 0
                    && !self.pause.client_blocked(self.writes)
            }
            #[cfg(feature = "lua")]
            WaitKind::Worker => {
                phase != 0 || !self.worker.as_ref().unwrap().load(Ordering::Acquire)
            }
            #[cfg(feature = "lua")]
            WaitKind::ScriptWork => phase == 0,
            WaitKind::Command if phase >= EVAL_BUSY => true,
            #[cfg(feature = "lua")]
            WaitKind::Paused if phase >= EVAL_BUSY => !self.pause.state_blocked(self.writes),
            _ => !self.pause.blocked(self.writes, false),
        };
        if !ready {
            self.refresh_deadline();
            #[cfg(all(test, feature = "lua"))]
            if matches!(self.kind, WaitKind::Worker) {
                crate::script::work::ownership_tests::current_join_worker_wait_pending();
            }
        }
        ready
    }
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
    pub(crate) fn script_work(&self) -> bool {
        #[cfg(feature = "lua")]
        {
            matches!(self.kind, WaitKind::ScriptWork)
        }
        #[cfg(not(feature = "lua"))]
        {
            false
        }
    }
}

impl Drop for Activity<'_> {
    fn drop(&mut self) {
        self.record.executing.store(false, Ordering::SeqCst);
        if let Some(registry) = self.monitor
            && self.pause.monitor.swap(0, Ordering::AcqRel) & 2 != 0
        {
            registry.wake_waiting();
        }
        if self.pause.transition.load(Ordering::SeqCst) {
            // unpark retains a permit if completion races the controller's
            // final scan. No reactor waits for the control mutex just to leave
            // an activity cell; SCRIPT KILL remains reachable during a barrier.
            if let Some(controller) = self.pause.controller.lock().unwrap().as_ref() {
                controller.unpark();
            }
        }
    }
}
impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        #[cfg(feature = "lua")]
        self.registry.pause.script.store(0, Ordering::SeqCst);
        #[cfg(feature = "lua")]
        {
            *self.registry.pause.script_deadline.lock().unwrap() = None;
        }
        if !self.control.as_deref().copied().unwrap_or(true) {
            self.registry
                .pause
                .transition
                .store(false, Ordering::SeqCst);
        }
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
    #[cfg(any(feature = "cluster", feature = "replication"))]
    pub(crate) fn background_transition(&self) -> io::Result<Exclusive<'_>> {
        let control = self.pause.control.lock().unwrap();
        // A finishing shutdown can leave admission closed after releasing
        // control. Do not take over that owner's transition or reopen it.
        if *control || self.pause.transition.load(Ordering::SeqCst) {
            return Err(io::Error::other("service admission is already closing"));
        }
        let exclusive = Exclusive {
            registry: self,
            control: Some(control),
        };
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause.require_checks();
        self.pause.transition.store(true, Ordering::SeqCst);
        self.await_activities();
        // Exclusive's existing Drop reopens the transient gate and wakes
        // waiters; CLIENT PAUSE and failover/shutdown generations stay intact.
        Ok(exclusive)
    }

    #[cfg(feature = "replication")]
    pub(crate) fn failover_request(&self, generation: u64) {
        self.pause.require_checks();
        self.pause.failover.store(generation, Ordering::SeqCst);
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_cancel(&self, generation: u64) {
        let _ =
            self.pause
                .failover
                .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst);
        self.wake_waiting();
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_quiesce(&self, db: &impl Engine, generation: u64) {
        let control = self.pause.control.lock().unwrap();
        if *control
            || self.pause.failover.load(Ordering::SeqCst) != generation
            || self.pause.shutdown.load(Ordering::Acquire) != 0
        {
            return;
        }
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause.require_checks();
        self.pause.transition.store(true, Ordering::SeqCst);
        self.await_activities();
        db.set_expiry_pause(DEADLINE);
        self.pause.transition.store(false, Ordering::SeqCst);
        *self.pause.controller.lock().unwrap() = None;
        self.wake_waiting();
    }
    #[cfg(feature = "replication")]
    pub(crate) fn failover_resume(&self, db: &impl Engine, generation: u64) {
        let control = self.pause.control.lock().unwrap();
        if !*control
            && self
                .pause
                .failover
                .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
        {
            db.set_expiry_pause(if self.pause.lifecycle_pending() {
                DEADLINE
            } else {
                self.pause.state.load(Ordering::Acquire) & DEADLINE
            });
            self.wake_waiting();
        }
    }
    pub(crate) fn script_busy_message(&self) -> Option<&'static str> {
        match self.pause.script_phase(Ordering::Acquire) {
            EVAL_BUSY => Some(EVAL_BUSY_ERROR),
            FUNCTION_BUSY => Some(FUNCTION_BUSY_ERROR),
            _ => None,
        }
    }
    pub(crate) fn shutdown_request(&self, generation: u64) {
        self.pause.require_checks();
        self.pause.shutdown.store(generation, Ordering::SeqCst);
    }
    pub(crate) fn shutdown_quiesce(&self, db: &impl Engine, generation: u64, finishing: bool) {
        let control = self.pause.control.lock().unwrap();
        if *control || self.pause.shutdown.load(Ordering::SeqCst) != generation {
            return;
        }
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        self.pause.require_checks();
        self.pause.transition.store(true, Ordering::SeqCst);
        self.await_activities();
        db.set_expiry_pause(DEADLINE);
        if !finishing {
            self.pause.transition.store(false, Ordering::SeqCst);
            *self.pause.controller.lock().unwrap() = None;
        }
        self.wake_waiting();
    }
    pub(crate) fn shutdown_resume(&self, db: &impl Engine, generation: u64, quiesced: bool) {
        // An aborted grace period must leave a busy Lua loop running. That
        // loop owns control and no expiry deadline was changed on this path.
        let control = quiesced.then(|| self.pause.control.lock().unwrap());
        if control.as_deref().is_some_and(|terminal| *terminal) {
            return;
        }
        if self
            .pause
            .shutdown
            .compare_exchange(generation, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            if quiesced {
                db.set_expiry_pause(if self.pause.lifecycle_pending() {
                    DEADLINE
                } else {
                    self.pause.state.load(Ordering::Acquire) & DEADLINE
                });
            }
            if quiesced {
                self.pause.transition.store(false, Ordering::SeqCst);
                *self.pause.controller.lock().unwrap() = None;
            }
            self.wake_waiting();
        }
    }
    /// Permanently close normal command and background transition admission.
    /// Call only after shutdown has succeeded, or once the service owner has
    /// committed to returning without resuming this instance. A failed SAVE
    /// must use shutdown_resume instead and must never reach this boundary.
    ///
    /// The caller owns no activity/Exclusive, shutdown-active, history, apply
    /// or storage guard. Stop a busy Lua owner before waiting for control.
    /// This drains admitted activities; transport cancellation and worker
    /// joins remain the service owner's responsibility after this call returns.
    pub(crate) fn shutdown_terminal(&self, db: &impl Engine) {
        self.shutdown_terminal_admission();
        db.set_expiry_pause(DEADLINE);
    }
    /// Close admission without acquiring a second EngineSource view. The
    /// outer service owner uses this before scoped I/O threads have returned;
    /// their existing views may hold a caller-provided source lock.
    /// Lua's permanent registration fence must already be closed.
    pub(crate) fn shutdown_terminal_admission(&self) {
        // An Exclusive may have unwound. Only this irreversible cleanup may
        // recover the guard; ordinary users still observe the poison. Repeat
        // the drain/expiry steps if an earlier terminal cleanup unwound too.
        let mut control = self
            .pause
            .control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.pause.require_checks();
        *control = true;
        self.pause.transition.store(true, Ordering::SeqCst);
        *self
            .pause
            .controller
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(std::thread::current());
        let clients = self.terminal_records();
        while clients
            .iter()
            .any(|client| client.executing.load(Ordering::SeqCst))
        {
            // An activity can have unwound while notifying a poisoned
            // controller. Only terminal cleanup needs this fallback; command
            // barriers retain their existing notification protocol.
            std::thread::park_timeout(std::time::Duration::from_millis(1));
        }
        *self
            .pause
            .controller
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        drop(control);
        for client in clients {
            client.wake_terminal();
        }
    }
    fn terminal_records(&self) -> Vec<Arc<Record>> {
        self.clients
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .values()
            .filter_map(std::sync::Weak::upgrade)
            .collect()
    }
    pub(crate) fn shutdown_close_terminal(&self) {
        // Unlike live(), terminal traversal must also cover already-closed
        // upstream records whose Delivery notification still needs a wake.
        for client in self.terminal_records() {
            client.close_terminal();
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
    #[cfg(feature = "lua")]
    pub(crate) fn wait_for_worker(&self, worker: Arc<AtomicBool>) -> Wait {
        let mut wait = Wait::new(self.pause.clone(), false, WaitKind::Worker);
        wait.worker = Some(worker);
        wait
    }
    /// Previously blocked clients are resumed by the normal event-loop turn,
    /// never by the restricted BUSY loop. Keep their timeout/ACK work outside
    /// a script scope as well, with the same per-record transition handshake.
    /// An upstream MASTER obeys local CLIENT PAUSE, script snapshots and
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
        if self.pause.script_phase(Ordering::SeqCst) != 0
            || self.pause.transition.load(Ordering::SeqCst)
            || self.pause.client_blocked(writes)
        {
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
            #[cfg(all(feature = "lua", feature = "replication"))]
            during_script: false,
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
        #[cfg(feature = "lua")]
        if self.pause.script_phase(Ordering::SeqCst) != 0 {
            drop(activity);
            return Admission::Blocked(Wait::new(self.pause.clone(), false, WaitKind::ScriptWork));
        }
        if let Some(writes) = writes
            && self.pause.blocked(writes, false)
        {
            #[cfg(feature = "lua")]
            let kind = if self.pause.script_phase(Ordering::SeqCst) != 0 {
                WaitKind::ScriptWork
            } else {
                WaitKind::Work
            };
            #[cfg(not(feature = "lua"))]
            let kind = WaitKind::Work;
            drop(activity);
            return Admission::Blocked(Wait::new(self.pause.clone(), writes, kind));
        }
        Admission::Active {
            _activity: activity,
            #[cfg(all(feature = "lua", feature = "replication"))]
            during_script: false,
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

    #[cfg(feature = "lua")]
    pub(crate) fn begin_script(
        &self,
        function: bool,
        threshold: u64,
    ) -> (ScriptHandle, ScriptRun<'_>) {
        let deadline = (threshold != 0)
            .then(|| Instant::now().checked_add(Duration::from_millis(threshold)))
            .flatten();
        let phase = if function {
            FUNCTION_RUNNING
        } else {
            EVAL_RUNNING
        };
        self.pause.require_checks();
        *self.pause.script_deadline.lock().unwrap() = deadline;
        self.pause.script.store(phase, Ordering::SeqCst);
        for client in self.live() {
            if client.waiting.load(Ordering::Acquire) {
                client.wake();
            }
        }
        (
            ScriptHandle {
                pause: self.pause.clone(),
                phase,
                deadline,
            },
            ScriptRun(self),
        )
    }

    pub(crate) fn script_active(&self) -> bool {
        self.pause.script_phase(Ordering::Acquire) != 0
    }

    #[cfg(feature = "replication")]
    pub(crate) fn replication_paused(&self) -> bool {
        self.pause.transition.load(Ordering::SeqCst) || self.pause.client_blocked(true)
    }
    #[cfg(feature = "replication")]
    pub(crate) fn with_replication_active<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        // A cold control lock orders this background action with PAUSE/BUSY.
        // try_lock prevents a reactor from blocking on a transition it serves.
        let control = self.pause.control.try_lock().ok()?;
        if *control || self.replication_paused() {
            return None;
        }
        Some(run())
    }
    pub(crate) fn with_maintenance<T>(&self, run: impl FnOnce() -> T) -> Option<T> {
        // IDMP cleanup continues during CLIENT PAUSE; the storage scheduler
        // independently suspends ordinary key/field expiry. Still order the
        // whole cycle with pause publication and every phase of a Lua scope.
        let control = self.pause.control.try_lock().ok()?;
        if *control
            || self.pause.transition.load(Ordering::Acquire)
            || self.script_active()
            || self.pause.lifecycle_pending()
        {
            return None;
        }
        Some(run())
    }
    pub(crate) fn memory_paused(&self, script_owner: bool) -> bool {
        (!script_owner && (self.pause.transition.load(Ordering::Acquire) || self.script_active()))
            || self.pause.lifecycle_pending()
            || self.pause.client_blocked(true)
    }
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
        interrupt: bool,
        classify: impl Fn() -> Option<bool>,
    ) -> Admission<'a> {
        self.admit_inner(
            record,
            if exclusive {
                Barrier::Pause
            } else {
                Barrier::None
            },
            interrupt,
            false,
            || {
                classify().map(|writes| Classification {
                    writes,
                    allow_busy: false,
                })
            },
        )
    }

    pub(crate) fn admit_command<'a>(
        &'a self,
        record: &'a Record,
        barrier: Barrier,
        interrupt: bool,
        classify: impl Fn() -> Option<Classification>,
    ) -> Admission<'a> {
        self.admit_inner(record, barrier, interrupt, true, classify)
    }

    fn admit_inner<'a>(
        &'a self,
        record: &'a Record,
        barrier: Barrier,
        interrupt: bool,
        command: bool,
        classify: impl Fn() -> Option<Classification>,
    ) -> Admission<'a> {
        record.executing.store(true, Ordering::SeqCst);
        let mut activity = Activity {
            record,
            pause: &self.pause,
            monitor: None,
        };
        // E=true SC precedes this load. If it observes false, it precedes the
        // first require_checks publication in the same SC order; a subsequent
        // transition must therefore await this Activity or see its completion.
        let checks_required = self.pause.checks_required.load(Ordering::SeqCst);
        // Classification is cold: no catalog lookup or command-clock sample
        // is needed while admission is open and no pause is configured.
        #[cfg(feature = "lua")]
        let phase = if checks_required {
            self.pause.script_phase(Ordering::SeqCst)
        } else {
            0
        };
        #[cfg(feature = "lua")]
        if phase != 0 {
            let class = classify();
            let writes = class.as_ref().is_some_and(|class| class.writes);
            if phase < EVAL_BUSY || !command {
                drop(activity);
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    writes,
                    barrier.wait_kind(command),
                ));
            }
            if class.as_ref().is_some_and(|class| !class.allow_busy) {
                return Admission::Busy {
                    message: if phase == FUNCTION_BUSY {
                        FUNCTION_BUSY_ERROR
                    } else {
                        EVAL_BUSY_ERROR
                    },
                    _activity: activity,
                };
            }
            if class.is_some() && self.pause.state_blocked(writes) {
                drop(activity);
                return Admission::Blocked(Wait::new(self.pause.clone(), writes, WaitKind::Paused));
            }
            return Admission::Active {
                _activity: activity,
                #[cfg(all(feature = "lua", feature = "replication"))]
                during_script: true,
            };
        }
        if checks_required
            && (self.pause.transition.load(Ordering::SeqCst)
                || self.pause.lifecycle_pending()
                || self.pause.state.load(Ordering::Acquire) != 0)
            && let Some(class) = classify()
        {
            let writes = class.writes;
            let scripted = self.pause.script_phase(Ordering::SeqCst) != 0;
            if barrier.blocked(&self.pause, writes, interrupt && !scripted) {
                drop(activity);
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    writes,
                    barrier.wait_kind(scripted && command),
                ));
            }
        }
        if barrier == Barrier::None {
            if self.diagnostics.monitors.active()
                && !interrupt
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
                #[cfg(all(feature = "lua", feature = "replication"))]
                during_script: false,
            };
        }
        drop(activity);
        let control = match self.pause.control.try_lock() {
            Ok(control) => control,
            Err(TryLockError::WouldBlock) => {
                return Admission::Blocked(Wait::new(
                    self.pause.clone(),
                    classify().is_some_and(|class| class.writes),
                    barrier.wait_kind(command),
                ));
            }
            Err(TryLockError::Poisoned(error)) => {
                panic!("client admission control poisoned: {error}")
            }
        };
        if *control {
            return Admission::Blocked(Wait::new(
                self.pause.clone(),
                classify().is_some_and(|class| class.writes),
                if command {
                    WaitKind::Command
                } else {
                    WaitKind::Work
                },
            ));
        }
        if let Some(class) = classify()
            && barrier.blocked(&self.pause, class.writes, interrupt)
        {
            return Admission::Blocked(Wait::new(
                self.pause.clone(),
                class.writes,
                barrier.wait_kind(command),
            ));
        }
        // SeqCst supplies the store/load ordering between this transition and
        // each connection's activity announcement. They cannot both miss one
        // another; an overlapping command either waits or is awaited.
        *self.pause.controller.lock().unwrap() = Some(std::thread::current());
        // SCRIPT_PENDING is itself a publication, preceding transition=true.
        self.pause.require_checks();
        #[cfg(feature = "lua")]
        if barrier == Barrier::Script {
            self.pause.script.store(SCRIPT_PENDING, Ordering::SeqCst);
        }
        self.pause.transition.store(true, Ordering::SeqCst);
        #[cfg(test)]
        crate::turn_admission_tests::transition_published();
        self.await_activities();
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
            self.pause.require_checks();
            debug_assert!(self.pause.transition.load(Ordering::Acquire));
            db.set_expiry_pause(if self.pause.lifecycle_pending() {
                DEADLINE
            } else {
                pending.state & DEADLINE
            });
            self.pause.state.store(pending.state, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod cold_summary_tests;

#[cfg(test)]
#[path = "pause/terminal_tests.rs"]
mod terminal_tests;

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

pub(crate) fn interrupt(args: Args<'_>) -> bool {
    args.len() == 2
        && args.at(1).eq_ignore_ascii_case(b"KILL")
        && (args.at(0).eq_ignore_ascii_case(b"SCRIPT")
            || args.at(0).eq_ignore_ascii_case(b"FUNCTION"))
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
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn maintenance_expires_producers_during_pause_but_never_crosses_script_admission() {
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

        let barrier = registry.admit(&controller, true, false, || Some(false));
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

        // CLIENT UNPAUSE permits script admission. Its pending/running/BUSY
        // phases all own the same control boundary as the maintenance cycle.
        let barrier = registry.admit(&controller, true, true, || Some(false));
        registry.publish_pause(
            &db,
            Pending {
                state: 0,
                changed: true,
            },
        );
        drop(barrier);
        #[cfg(feature = "lua")]
        {
            let script = registry.admit_command(&controller, Barrier::Script, false, || {
                Some(Classification {
                    writes: true,
                    allow_busy: false,
                })
            });
            assert!(matches!(script, Admission::Exclusive { .. }));
            assert!(registry.with_maintenance(|| ()).is_none());
            let (_handle, running) = registry.begin_script(false, 0);
            assert!(registry.with_maintenance(|| ()).is_none());
            drop(running);
            drop(script);
        }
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
                let activity = registry.admit(&writer, false, false, || Some(true));
                if closed {
                    writer.closed.store(true, Ordering::Release);
                    assert!(registry.live().iter().all(|record| record.id != writer.id));
                }
                let (acquired, result) = mpsc::channel();
                let gate = &registry;
                let controller = &controller;
                scope.spawn(move || {
                    let _barrier = gate.admit(controller, true, false, || Some(false));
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
    fn transition_keeps_reactors_available_for_script_cancellation() {
        let registry = Registry::default();
        let controller = Record::new(1);
        let ordinary = Record::new(2);
        let interrupter = Record::new(3);
        for record in [&controller, &ordinary, &interrupter] {
            registry.register(record);
        }
        std::thread::scope(|scope| {
            let barrier = registry.admit(&controller, true, false, || Some(false));
            let (finished, result) = mpsc::channel();
            let (gate, ordinary, interrupter) = (&registry, &ordinary, &interrupter);
            scope.spawn(move || {
                let queued = gate.admit(ordinary, false, false, || Some(false));
                assert!(matches!(queued, Admission::Blocked(_)));
                let kill = gate.admit(interrupter, false, true, || Some(false));
                assert!(matches!(kill, Admission::Active { .. }));
                finished.send(()).unwrap();
            });
            result
                .recv_timeout(Duration::from_secs(2))
                .expect("reactor waited on the controller's mutex");
            drop(barrier);
        });
    }
}
