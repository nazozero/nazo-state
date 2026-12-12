//! Local worker/TLS/state controls. No protocol or network fault interaction.
//! Gates are released before supplemental cleanup, and observations are saved
//! before that cleanup. The external runner still owns the hard deadline.
use super::{Capture, ExitWitness, FAULT, Owner, ProbeFailure, Progress, Reclaim, STOP};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    io,
    panic::panic_any,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);
impl Gate {
    fn wait(&self) {
        let (lock, changed) = &*self.0;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = changed.wait(open).unwrap();
        }
    }
    fn open(&self) {
        let (lock, changed) = &*self.0;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        changed.notify_all();
    }
}

fn observe(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + WAIT;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::yield_now();
    }
}

struct TlsExit {
    entered: mpsc::Sender<()>,
    gate: Gate,
    done: Arc<AtomicBool>,
}
impl Drop for TlsExit {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        self.gate.wait();
        self.done.store(true, Ordering::Release);
    }
}
thread_local! {
    static EXIT: RefCell<Option<TlsExit>> = const { RefCell::new(None) };
}

struct Fixture {
    owner: Arc<Owner>,
    shared: Arc<crate::session::Waiters>,
    gates: Vec<Gate>,
    callers: Vec<JoinHandle<()>>,
}
impl Fixture {
    fn new() -> Self {
        let owner = Arc::new(Owner::default());
        let shared = Arc::new(crate::session::Waiters::default());
        owner.bind_service(&shared).unwrap();
        Self {
            owner,
            shared,
            gates: Vec::new(),
            callers: Vec::new(),
        }
    }
    fn gate(&mut self) -> Gate {
        let gate = Gate::default();
        self.gates.push(gate.clone());
        gate
    }
    fn finish(&mut self) -> (bool, bool, bool) {
        for gate in &self.gates {
            gate.open();
        }
        self.owner.request_stop();
        self.shared.reaper.request_stop();
        let cold = self.shared.reaper.join().is_ok();
        let terminal = self.owner.join().is_ok();
        let callers = self
            .callers
            .drain(..)
            .map(|handle| handle.join().is_ok())
            .collect::<Vec<_>>();
        (cold, terminal, callers.into_iter().all(|joined| joined))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn dynamic_count(owner: &Owner) -> usize {
    owner
        .registry
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .workers
        .iter()
        .filter(|worker| !matches!(worker.capture, Capture::Fixed))
        .count()
}

fn incoming(owner: &Arc<Owner>, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    owner.spawn_dynamic(|launch| super::super::spawn_incoming(launch, &active, work))
}

#[test]
fn normal_dynamic_history_is_reaped_while_fixed_managers_remain_owned() {
    let mut fixture = Fixture::new();
    let (wake, _reader) = crate::admission::wake_pair().unwrap();
    let mut startup = fixture.owner.begin_start(wake).unwrap();
    startup.spawn("nazo-cluster-fixed-test-one", || {}).unwrap();
    startup.spawn("nazo-cluster-fixed-test-two", || {}).unwrap();
    drop(startup);
    let lazy = !fixture.owner.registry.lock().unwrap().registered;
    let active = Arc::new(AtomicUsize::new(0));
    let running = Arc::new(Mutex::new(BTreeSet::new()));
    let executed = Arc::new(AtomicUsize::new(0));
    let mut reclaimed = true;
    for batch in 0..8 {
        for index in 0..4 {
            let done = executed.clone();
            fixture
                .owner
                .spawn_dynamic(|launch| {
                    super::super::spawn_incoming(launch, &active, move || {
                        done.fetch_add(1, Ordering::AcqRel);
                    })
                })
                .unwrap();
            let done = executed.clone();
            // A typed identity for the local capacity map; no socket is opened.
            let target = ([127, 0, 0, 1], 10000 + batch * 4 + index).into();
            fixture
                .owner
                .spawn_dynamic(|launch| {
                    super::super::spawn_outgoing(launch, &running, target, || {
                        move || {
                            done.fetch_add(1, Ordering::AcqRel);
                        }
                    })
                })
                .unwrap();
        }
        reclaimed &= observe(|| dynamic_count(&fixture.owner) == 0);
    }
    let registry = fixture.owner.registry.lock().unwrap();
    let fixed_only = registry.workers.len() == 2
        && registry
            .workers
            .iter()
            .all(|worker| matches!(worker.capture, Capture::Fixed) && worker.handle.is_some());
    drop(registry);
    let observed = (
        executed.load(Ordering::Acquire),
        active.load(Ordering::Acquire),
        running.lock().unwrap().len(),
    );
    let cleanup = fixture.finish();
    assert!(lazy && reclaimed && fixed_only);
    assert_eq!(observed, (64, 0, 0));
    assert_eq!(cleanup, (true, true, true));
}

#[test]
fn retired_tls_keeps_its_handle_without_holding_later_retirements() {
    let mut fixture = Fixture::new();
    let gate = fixture.gate();
    let done = Arc::new(AtomicBool::new(false));
    let child_done = done.clone();
    let (entered, ready) = mpsc::channel();
    incoming(&fixture.owner, move || {
        EXIT.with(|exit| {
            *exit.borrow_mut() = Some(TlsExit {
                entered,
                gate,
                done: child_done,
            })
        });
    })
    .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let pending = matches!(fixture.owner.reclaim(), Progress::Pending);
    let held = fixture
        .owner
        .registry
        .lock()
        .unwrap()
        .workers
        .iter()
        .any(|worker| worker.retired && worker.handle.is_some());
    for _ in 0..16 {
        incoming(&fixture.owner, || {}).unwrap();
    }
    let later_reaped = observe(|| dynamic_count(&fixture.owner) == 1);
    let tls_still_live = !done.load(Ordering::Acquire);
    fixture.gates[0].open();
    let drained = observe(|| dynamic_count(&fixture.owner) == 0);
    let native_done = done.load(Ordering::Acquire);
    let cleanup = fixture.finish();
    assert!(pending && held && later_reaped && tls_still_live && drained && native_done);
    assert_eq!(cleanup, (true, true, true));
}

#[test]
fn provisional_identity_survives_terminal_taking_the_pending_handle() {
    let mut fixture = Fixture::new();
    let gate = fixture.gate();
    let (entered, ready) = mpsc::channel();
    *fixture.owner.before_capture.lock().unwrap() = Some(Box::new(move || {
        let _ = entered.send(());
        gate.wait();
    }));
    let body = Arc::new(AtomicBool::new(false));
    let ran = body.clone();
    incoming(&fixture.owner, move || ran.store(true, Ordering::Release)).unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let registered = fixture
        .owner
        .registry
        .lock()
        .unwrap()
        .workers
        .iter()
        .any(|worker| matches!(worker.capture, Capture::Pending) && worker.handle.is_some());
    let pending = matches!(fixture.owner.reclaim(), Progress::Pending);
    let owner = fixture.owner.clone();
    fixture
        .callers
        .push(thread::spawn(move || assert!(owner.join().is_ok())));
    let taken = observe(|| {
        fixture
            .owner
            .registry
            .lock()
            .unwrap()
            .workers
            .iter()
            .any(|worker| matches!(worker.capture, Capture::Pending) && worker.handle.is_none())
    });
    let body_not_started = !body.load(Ordering::Acquire);
    fixture.gates[0].open();
    let joined = observe(|| dynamic_count(&fixture.owner) == 0);
    let stayed_cancelled = !body.load(Ordering::Acquire);
    let fault = fixture.owner.stopped.load(Ordering::Acquire) & FAULT;
    let cleanup = fixture.finish();
    assert!(registered && pending && taken && body_not_started && joined && stayed_cancelled);
    assert_eq!(fault, 0);
    assert_eq!(cleanup, (true, true, true));
}

#[test]
fn capture_and_probe_failures_fence_without_consuming_original_handles() {
    for failure in 0..3 {
        let mut fixture = Fixture::new();
        match failure {
            0 => {
                *fixture.owner.capture_error.lock().unwrap() =
                    Some(io::Error::other("capture fixture"))
            }
            1 => {
                *fixture.owner.probe_failure.lock().unwrap() =
                    Some(ProbeFailure::Unknown(io::Error::other("probe fixture")))
            }
            _ => *fixture.owner.probe_failure.lock().unwrap() = Some(ProbeFailure::WrongOwner),
        }
        let body = Arc::new(AtomicBool::new(false));
        let ran = body.clone();
        let first = incoming(&fixture.owner, move || ran.store(true, Ordering::Release));
        let fenced = observe(|| {
            let registry = fixture.owner.registry.lock().unwrap();
            fixture.owner.stopped.load(Ordering::Acquire) & FAULT != 0
                && registry.permanent
                && registry
                    .workers
                    .iter()
                    .any(|worker| matches!(worker.capture, Capture::Ready(_)))
        });
        let registry = fixture.owner.registry.lock().unwrap();
        let retained = registry.workers.len() == 1
            && registry.workers[0].handle.is_some()
            && matches!(registry.workers[0].capture, Capture::Ready(_));
        let permanent = registry.permanent;
        drop(registry);
        let attempted = AtomicBool::new(false);
        let rejected = fixture
            .owner
            .spawn_dynamic(|launch| {
                attempted.store(true, Ordering::Release);
                launch.spawn("nazo-cluster-forbidden-test", || {}).map(Some)
            })
            .is_err();
        let ran = body.load(Ordering::Acquire);
        let cleanup = fixture.finish();
        assert!(first.is_ok() && fenced && retained && permanent && rejected);
        assert!(!attempted.load(Ordering::Acquire));
        assert_eq!(ran, failure != 0);
        assert_eq!(cleanup, (true, false, true));
    }
}

#[test]
fn external_fault_latch_survives_the_actual_startup_reset_interleaving() {
    let mut fixture = Fixture::new();
    let gate = fixture.gate();
    let (entered, ready) = mpsc::channel();
    *fixture.owner.before_reset.lock().unwrap() = Some(Box::new(move || {
        let _ = entered.send(());
        gate.wait();
    }));
    let (wake, _reader) = crate::admission::wake_pair().unwrap();
    let mut startup = fixture.owner.begin_start(wake).unwrap();
    startup.spawn("nazo-cluster-rollback-test", || {}).unwrap();
    drop(startup);
    let (rollback_done, rollback_result) = mpsc::channel();
    let owner = fixture.owner.clone();
    fixture.callers.push(thread::spawn(move || {
        let _ = rollback_done.send(owner.rollback_start().is_err());
    }));
    // Actual join and the clean-reset decision precede this gate. The fault
    // writer is external to that join and first latches FAULT without registry.
    ready.recv_timeout(WAIT).unwrap();
    let owner = fixture.owner.clone();
    fixture
        .callers
        .push(thread::spawn(move || owner.retire(None, true)));
    let latched_during_reset =
        observe(|| fixture.owner.stopped.load(Ordering::Acquire) & FAULT != 0);
    fixture.gates[0].open();
    let rollback_failed = rollback_result.recv_timeout(WAIT).unwrap();
    let fault_recorded = observe(|| fixture.owner.registry.lock().unwrap().permanent);
    let closed = fixture.owner.check().is_err();
    let (wake, _retry_reader) = crate::admission::wake_pair().unwrap();
    let retry_rejected = fixture.owner.begin_start(wake).is_err();
    let fault_survived = fixture.owner.stopped.load(Ordering::Acquire) & FAULT != 0;
    let cleanup = fixture.finish();
    assert!(
        latched_during_reset
            && rollback_failed
            && fault_recorded
            && closed
            && retry_rejected
            && fault_survived
    );
    assert_eq!(cleanup, (true, false, true));
}

#[test]
fn fixed_manager_panic_closes_ready_before_fault_and_joins_all_managers() {
    let setup = {
        let mut fixture = Fixture::new();
        let (wake, _reader) = crate::admission::wake_pair().unwrap();
        let mut startup = fixture.owner.begin_start(wake).unwrap();
        let (initialized, ready) = mpsc::channel::<io::Result<()>>();
        let owner = fixture.owner.clone();
        startup
            .spawn("nazo-cluster-setup-panic-test", move || {
                let _panic = owner.panic_guard();
                // Same local declaration order as the production accept bootstrap.
                let _initialized = initialized;
                panic!("fixed manager setup fault oracle");
            })
            .unwrap();
        let disconnected = matches!(
            ready.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        // Failed observation still releases publication before actual cleanup.
        drop(startup);
        let rollback_failed = fixture.owner.rollback_start().is_err();
        let cleanup = fixture.finish();
        (disconnected, rollback_failed, cleanup)
    };
    let mut fixture = Fixture::new();
    let panic_gate = fixture.gate();
    let tls_gate = fixture.gate();
    let tls_done = Arc::new(AtomicBool::new(false));
    let done = tls_done.clone();
    let (entered, ready) = mpsc::channel();
    let (wake, _reader) = crate::admission::wake_pair().unwrap();
    let mut startup = fixture.owner.begin_start(wake).unwrap();
    let owner = fixture.owner.clone();
    startup
        .spawn("nazo-cluster-fixed-panic-test", move || {
            let _panic = owner.panic_guard();
            panic_gate.wait();
            panic!("fixed manager fault oracle");
        })
        .unwrap();
    let owner = fixture.owner.clone();
    startup
        .spawn("nazo-cluster-fixed-tls-test", move || {
            let _panic = owner.panic_guard();
            EXIT.with(|exit| {
                *exit.borrow_mut() = Some(TlsExit {
                    entered,
                    gate: tls_gate,
                    done,
                })
            });
        })
        .unwrap();
    drop(startup);
    ready.recv_timeout(WAIT).unwrap();
    fixture.gates[0].open();
    let fenced = observe(|| {
        fixture.owner.stopped.load(Ordering::Acquire) & FAULT != 0
            && fixture.owner.registry.lock().unwrap().permanent
    });
    let attempted = AtomicBool::new(false);
    let rejected = fixture
        .owner
        .spawn_dynamic(|launch| {
            attempted.store(true, Ordering::Release);
            launch
                .spawn("nazo-cluster-after-manager-panic", || {})
                .map(Some)
        })
        .is_err();
    let registry = fixture.owner.registry.lock().unwrap();
    let fixed_retained = registry.workers.len() == 2
        && registry
            .workers
            .iter()
            .all(|worker| matches!(worker.capture, Capture::Fixed) && worker.handle.is_some());
    drop(registry);
    let owner = fixture.owner.clone();
    fixture
        .callers
        .push(thread::spawn(move || assert!(owner.join().is_err())));
    let awaiting_tls = observe(|| {
        fixture
            .owner
            .registry
            .lock()
            .unwrap()
            .workers
            .get(1)
            .is_some_and(|worker| worker.handle.is_none())
    });
    let live_before_cleanup = !tls_done.load(Ordering::Acquire);
    let cleanup = fixture.finish();
    assert_eq!(setup, (true, true, (true, false, true)));
    assert!(fenced && rejected && fixed_retained && awaiting_tls && live_before_cleanup);
    assert!(!attempted.load(Ordering::Acquire));
    assert!(tls_done.load(Ordering::Acquire));
    assert_eq!(cleanup, (true, false, true));
}

#[test]
fn late_closed_notification_rechecks_permanent_seal_and_binding_stays_weak() {
    let binding = {
        let mut fixture = Fixture::new();
        let same = fixture.owner.bind_service(&fixture.shared).is_ok();
        let other = Arc::new(crate::session::Waiters::default());
        let different = fixture.owner.bind_service(&other).is_err();
        let lazy = !fixture.owner.registry.lock().unwrap().registered
            && Arc::strong_count(&fixture.shared) == 1;
        fixture.shared.reaper.request_stop();
        let rejected = incoming(&fixture.owner, || {}).is_err();
        let empty = dynamic_count(&fixture.owner) == 0;
        let no_fault = fixture.owner.stopped.load(Ordering::Acquire) & FAULT == 0;
        (
            same,
            different,
            lazy,
            rejected,
            empty,
            no_fault,
            fixture.finish(),
        )
    };
    let temporary = {
        let mut fixture = Fixture::new();
        fixture.owner.cancel(false);
        let failed = fixture
            .owner
            .notification_failed(io::Error::new(
                io::ErrorKind::NotConnected,
                "closed fixture",
            ))
            .is_err();
        let flags = fixture.owner.stopped.load(Ordering::Acquire);
        (failed, flags, fixture.finish())
    };
    let mut fixture = Fixture::new();
    let notify_gate = fixture.gate();
    let body_gate = fixture.gate();
    let (entered, ready) = mpsc::channel();
    *fixture.owner.before_notify.lock().unwrap() = Some(Box::new(move || {
        let _ = entered.send(());
        notify_gate.wait();
    }));
    let owner = fixture.owner.clone();
    let (spawn_done, spawn_result) = mpsc::channel();
    fixture.callers.push(thread::spawn(move || {
        let result = incoming(&owner, move || body_gate.wait());
        let _ = spawn_done.send(result.is_ok());
    }));
    // Publication has completed and notify has observed an open module. Stop
    // wins before the actual shared notify call; its closed error is expected.
    ready.recv_timeout(WAIT).unwrap();
    fixture.owner.request_stop();
    fixture.shared.reaper.request_stop();
    fixture.gates[0].open();
    let accepted_late_close = spawn_result.recv_timeout(WAIT).unwrap();
    let no_fault = fixture.owner.stopped.load(Ordering::Acquire) & FAULT == 0;
    let cleanup = fixture.finish();
    assert_eq!(
        binding,
        (true, true, true, true, true, true, (true, true, true))
    );
    assert_eq!(temporary, (true, STOP | FAULT, (true, false, true)));
    assert!(accepted_late_close && no_fault);
    assert_eq!(cleanup, (true, true, true));
}

#[test]
fn cold_join_panic_payload_waits_for_all_terminal_native_joins() {
    struct Payload {
        owner: Arc<Owner>,
        tls_done: Arc<AtomicBool>,
        dropped: Arc<AtomicBool>,
        ordered: Arc<AtomicBool>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let ordered = self.tls_done.load(Ordering::Acquire) && self.owner.join().is_err();
            self.ordered.store(ordered, Ordering::Release);
            self.dropped.store(true, Ordering::Release);
        }
    }
    let mut fixture = Fixture::new();
    let tls_gate = fixture.gate();
    let tls_done = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let ordered = Arc::new(AtomicBool::new(false));
    let payload = Payload {
        owner: fixture.owner.clone(),
        tls_done: tls_done.clone(),
        dropped: dropped.clone(),
        ordered: ordered.clone(),
    };
    let (captured, witness) = mpsc::channel();
    // A real captured thread/handle supplies the defensive join-Err branch.
    // This lower-level fixture omits the production panic guard deliberately;
    // it never supplies a fabricated Exited permission.
    fixture
        .owner
        .spawn(|| {
            super::super::spawn_worker("nazo-cluster-cold-panic-test", move || {
                captured.send(ExitWitness::capture().unwrap()).unwrap();
                panic_any(payload);
            })
            .map(Some)
        })
        .unwrap();
    let witness = witness.recv_timeout(WAIT).unwrap();
    {
        let mut registry = fixture.owner.registry.lock().unwrap();
        registry.workers[0].capture = Capture::Ready(Ok(witness));
        registry.workers[0].retired = true;
    }
    let done = tls_done.clone();
    let (entered, ready) = mpsc::channel();
    fixture
        .owner
        .spawn(|| {
            super::super::spawn_worker("nazo-cluster-cold-tail-test", move || {
                EXIT.with(|exit| {
                    *exit.borrow_mut() = Some(TlsExit {
                        entered,
                        gate: tls_gate,
                        done,
                    })
                });
            })
            .map(Some)
        })
        .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let joined_panic = observe(|| {
        fixture.owner.reclaim();
        fixture
            .owner
            .registry
            .lock()
            .unwrap()
            .workers
            .first()
            .is_some_and(|worker| worker.handle.is_none() && worker.panic.is_some())
    });
    let retained = !dropped.load(Ordering::Acquire);
    let owner = fixture.owner.clone();
    fixture
        .callers
        .push(thread::spawn(move || assert!(owner.join().is_err())));
    let waiting_for_tls = observe(|| {
        fixture
            .owner
            .registry
            .lock()
            .unwrap()
            .workers
            .get(1)
            .is_some_and(|worker| worker.handle.is_none())
    });
    let before_cleanup = !tls_done.load(Ordering::Acquire) && !dropped.load(Ordering::Acquire);
    let cleanup = fixture.finish();
    assert!(joined_panic && retained && waiting_for_tls && before_cleanup);
    assert!(dropped.load(Ordering::Acquire) && ordered.load(Ordering::Acquire));
    assert_eq!(cleanup, (true, false, true));
}
