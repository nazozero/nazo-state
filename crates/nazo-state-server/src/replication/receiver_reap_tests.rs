//! Local ordinary-thread/TLS/state controls. No sockets, protocol initialization,
//! remote targets, or platform-probe implementation tests.
use super::super::Follower;
use super::*;
use std::{
    cell::RefCell,
    sync::{Condvar, mpsc},
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);
impl Gate {
    fn open(&self) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = true;
        self.1.notify_all();
    }
    fn wait(&self) -> bool {
        *self
            .1
            .wait_timeout_while(
                self.0.lock().unwrap_or_else(|error| error.into_inner()),
                LIMIT,
                |open| !*open,
            )
            .unwrap_or_else(|error| error.into_inner())
            .0
    }
}

fn until(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + LIMIT;
    loop {
        if ready() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::yield_now();
    }
}

struct Exit {
    entered: Arc<Gate>,
    release: Arc<Gate>,
    finished: Arc<AtomicBool>,
    timed_out: Arc<AtomicBool>,
}
impl Drop for Exit {
    fn drop(&mut self) {
        self.entered.open();
        if !self.release.wait() {
            self.timed_out.store(true, Ordering::Release);
        }
        self.finished.store(true, Ordering::Release);
    }
}
thread_local! {
    static EXIT: RefCell<Option<Exit>> = const { RefCell::new(None) };
}

struct Fixture {
    owner: Arc<ReceiverOwner>,
    gates: Vec<Arc<Gate>>,
    callers: Vec<JoinHandle<()>>,
}
impl Fixture {
    fn new() -> Self {
        let owner = Arc::new(ReceiverOwner::default());
        owner.use_manual_reaping();
        Self {
            owner,
            gates: Vec::new(),
            callers: Vec::new(),
        }
    }
    fn gate(&mut self) -> Arc<Gate> {
        let gate = Arc::new(Gate::default());
        self.gates.push(gate.clone());
        gate
    }
    fn start(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.owner
            .start(|owner| thread::Builder::new().spawn(owner.wrap(work)))
    }
    fn finish(&mut self) -> io::Result<()> {
        for gate in &self.gates {
            gate.open();
        }
        self.owner.request_stop();
        let result = self.owner.join();
        let mut caller_panicked = false;
        for caller in self.callers.drain(..) {
            caller_panicked |= caller.join().is_err();
        }
        if caller_panicked {
            Err(io::Error::other("local owner caller panicked"))
        } else {
            result
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

struct SourceDrop(Arc<AtomicBool>);
impl Drop for SourceDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn retirement_waits_for_native_tls_then_reclaims_without_terminal_stop() {
    let mut fixture = Fixture::new();
    let entered = fixture.gate();
    let release = fixture.gate();
    let exited = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let source_dropped = Arc::new(AtomicBool::new(false));
    let source = SourceDrop(source_dropped.clone());
    let exit = Exit {
        entered: entered.clone(),
        release: release.clone(),
        finished: exited.clone(),
        timed_out: timed_out.clone(),
    };
    fixture
        .start(move || {
            let _source = source;
            EXIT.with(|slot| *slot.borrow_mut() = Some(exit));
        })
        .unwrap();
    let entered_tls = entered.wait();
    let pending = fixture.owner.reap_ready();
    let retained = {
        let state = fixture.owner.state();
        state.receivers.len() == 1
            && state.receivers[0].handle.is_some()
            && state.receivers[0].retired
            && state.receivers[0]
                .capture
                .as_ref()
                .is_some_and(Result::is_ok)
    };
    let source_before_reap = source_dropped.load(Ordering::Acquire);
    let native_not_done = !exited.load(Ordering::Acquire);
    release.open();
    let reaped = until(|| {
        fixture.owner.reap_ready();
        fixture.owner.state().receivers.is_empty()
    });
    let still_open = fixture.owner.check_start().is_ok();
    fixture.finish().unwrap();
    assert!(entered_tls && pending && retained && source_before_reap && native_not_done);
    assert!(reaped && still_open && exited.load(Ordering::Acquire));
    assert!(!timed_out.load(Ordering::Acquire));
}

#[test]
fn normal_removal_preserves_reserved_capacity_and_accepts_later_generations() {
    let mut fixture = Fixture::new();
    for _ in 0..3 {
        fixture.start(|| {}).unwrap();
    }
    fixture.owner.reserve().unwrap();
    let capacity = fixture.owner.state().receivers.capacity();
    let first_reaped = until(|| {
        fixture.owner.reap_ready();
        fixture.owner.state().receivers.is_empty()
    });
    let retained_capacity = fixture.owner.state().receivers.capacity();
    fixture.start(|| {}).unwrap();
    let next_reaped = until(|| {
        fixture.owner.reap_ready();
        fixture.owner.state().receivers.is_empty()
    });
    fixture.finish().unwrap();
    assert!(first_reaped && next_reaped);
    assert!(retained_capacity >= capacity && capacity >= 4);
}

#[test]
fn normal_and_terminal_use_one_consumer_and_keep_identity_through_join() {
    let mut fixture = Fixture::new();
    fixture.start(|| {}).unwrap();
    let entered = fixture.gate();
    let release = fixture.gate();
    let timed_out = Arc::new(AtomicBool::new(false));
    let join_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let entered_hook = entered.clone();
    let release_hook = release.clone();
    let failed_hook = timed_out.clone();
    let calls_hook = join_calls.clone();
    *fixture.owner.before_join.lock().unwrap() = Some(Box::new(move || {
        calls_hook.fetch_add(1, Ordering::AcqRel);
        entered_hook.open();
        if !release_hook.wait() {
            failed_hook.store(true, Ordering::Release);
        }
    }));
    let normal = fixture.owner.clone();
    fixture.callers.push(thread::spawn(move || {
        let _ = until(|| {
            normal.reap_ready();
            normal.is_sealed() || normal.state().receivers.is_empty()
        });
    }));
    let native_permission_reached = entered.wait();
    let identity_retained = {
        let state = fixture.owner.state();
        state.receivers.len() == 1 && state.receivers[0].handle.is_none()
    };
    let terminal = fixture.owner.clone();
    let (send, receive) = mpsc::channel();
    fixture.callers.push(thread::spawn(move || {
        let _ = send.send(terminal.join());
    }));
    let terminal_admitted = until(|| fixture.owner.stopped.load(Ordering::Acquire));
    let terminal_waited = matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty));
    release.open();
    let terminal_result = receive.recv_timeout(LIMIT);
    let cleanup = fixture.finish();
    terminal_result.unwrap().unwrap();
    cleanup.unwrap();
    assert!(native_permission_reached && identity_retained && terminal_admitted && terminal_waited);
    assert_eq!(join_calls.load(Ordering::Acquire), 1);
    assert!(fixture.owner.state().receivers.is_empty());
    assert!(!timed_out.load(Ordering::Acquire));
}

#[test]
fn capture_failure_or_panic_blocks_body_and_some_but_keeps_none_cleanup() {
    for panic_capture in [false, true] {
        let follower = Arc::new(Follower::default());
        let body_ran = Arc::new(AtomicBool::new(false));
        let body = body_ran.clone();
        assert!(
            follower
                .start
                .set(Box::new(move |_, _, owner| {
                    owner.use_manual_reaping();
                    let body = body.clone();
                    thread::Builder::new().spawn(owner.wrap_with_capture(
                        move || {
                            body.store(true, Ordering::Release);
                        },
                        move || {
                            if panic_capture {
                                panic!("controlled capture panic");
                            }
                            Err(io::Error::other("controlled capture failure"))
                        },
                    ))
                }))
                .is_ok()
        );
        // Pure state marker: the start fixture above runs no transport.
        let marker = ([0, 0, 0, 0], 0).into();
        let provisional = follower.configure(Some(marker));
        let owner = follower.receivers.get().unwrap();
        let fault_observed = until(|| owner.faulted.load(Ordering::Acquire));
        let new_generation = follower.configure(Some(marker));
        let cleanup_role = follower.configure(None);
        let retained = owner.state().receivers.len();
        let pending = owner.reap_ready();
        follower.request_stop();
        let joined = follower.join_receivers();
        provisional.unwrap();
        assert!(fault_observed && new_generation.is_err() && cleanup_role.is_ok());
        assert_eq!(retained, 1);
        assert!(!pending && !body_ran.load(Ordering::Acquire));
        assert_eq!(follower.role_view().upstream(), None);
        assert!(joined.is_err());
    }
}

#[test]
fn unknown_and_wrong_owner_keep_handles_and_permanently_fence_growth() {
    for wrong_owner in [false, true] {
        let mut fixture = Fixture::new();
        fixture.start(|| {}).unwrap();
        let retired = until(|| fixture.owner.state().receivers[0].retired);
        let pending = fixture.owner.reap_with(|_, _| {
            if wrong_owner {
                ExitProbe::WrongOwner
            } else {
                ExitProbe::Unknown(io::Error::other("controlled unknown probe"))
            }
        });
        let retained = fixture.owner.state().receivers[0].handle.is_some();
        let spawn_called = AtomicBool::new(false);
        let refused = fixture.owner.start(|_| {
            spawn_called.store(true, Ordering::Release);
            thread::Builder::new().spawn(|| {})
        });
        let cleanup = fixture.finish();
        assert!(retired && !pending && retained && refused.is_err());
        assert!(!spawn_called.load(Ordering::Acquire));
        assert!(cleanup.is_err());
        assert!(fixture.owner.check_start().is_err());
    }
}

struct Payload {
    dropped: Arc<AtomicBool>,
    last_exited: Arc<AtomicBool>,
    observed_last: Arc<AtomicBool>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.observed_last
            .store(self.last_exited.load(Ordering::Acquire), Ordering::Release);
        self.dropped.store(true, Ordering::Release);
    }
}

#[test]
fn normal_join_panic_retains_payload_until_all_terminal_native_joins() {
    let mut fixture = Fixture::new();
    let release_panic = fixture.gate();
    let entered_tls = fixture.gate();
    let release_tls = fixture.gate();
    let last_exited = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let observed_last = Arc::new(AtomicBool::new(false));
    let payload = Payload {
        dropped: dropped.clone(),
        last_exited: last_exited.clone(),
        observed_last: observed_last.clone(),
    };
    let gate = release_panic.clone();
    // Model a failure after retirement publication. The thread, witness and
    // native permission are real; no probe is replaced with a fake Exited.
    fixture
        .owner
        .start(|owner| {
            thread::Builder::new().spawn(move || {
                let id = thread::current().id();
                owner.publish_capture(id, ExitWitness::capture());
                let _ = gate.wait();
                owner
                    .state()
                    .receivers
                    .iter_mut()
                    .find(|entry| entry.id == id)
                    .unwrap()
                    .retired = true;
                std::panic::panic_any(payload);
            })
        })
        .unwrap();
    let exit = Exit {
        entered: entered_tls.clone(),
        release: release_tls.clone(),
        finished: last_exited.clone(),
        timed_out: timed_out.clone(),
    };
    fixture
        .start(move || EXIT.with(|slot| *slot.borrow_mut() = Some(exit)))
        .unwrap();
    let tls_held = entered_tls.wait();
    release_panic.open();
    let faulted = until(|| {
        fixture.owner.reap_ready();
        fixture.owner.faulted.load(Ordering::Acquire)
    });
    let payload_retained = fixture
        .owner
        .state()
        .receivers
        .iter()
        .any(|entry| entry.panic.is_some());
    let not_dropped_cold = !dropped.load(Ordering::Acquire);
    let remaining_taken = fixture.gate();
    let taken = remaining_taken.clone();
    *fixture.owner.before_join.lock().unwrap() = Some(Box::new(move || taken.open()));
    let terminal = fixture.owner.clone();
    let (send, receive) = mpsc::channel();
    fixture.callers.push(thread::spawn(move || {
        let _ = send.send(terminal.join());
    }));
    // Observe the terminal owner consuming the remaining actual handle while
    // that worker is still held in TLS. Cleanup must not establish this order.
    let terminal_took_remaining = remaining_taken.wait();
    let payload_deferred_in_terminal = !dropped.load(Ordering::Acquire);
    let remaining_tls_still_held = !last_exited.load(Ordering::Acquire);
    let terminal_waited = matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty));
    release_tls.open();
    let cleanup = fixture.finish();
    let terminal_result = receive.recv_timeout(LIMIT);
    assert!(tls_held && faulted && payload_retained && not_dropped_cold);
    assert!(
        terminal_took_remaining
            && payload_deferred_in_terminal
            && remaining_tls_still_held
            && terminal_waited
    );
    assert!(cleanup.is_err());
    assert!(terminal_result.unwrap().is_err());
    assert!(dropped.load(Ordering::Acquire) && observed_last.load(Ordering::Acquire));
    assert!(!timed_out.load(Ordering::Acquire));
}

#[test]
fn late_notification_after_seal_is_not_a_new_fault() {
    let mut fixture = Fixture::new();
    fixture.start(|| {}).unwrap();
    fixture.owner.request_stop();
    fixture
        .owner
        .notification_failed(io::ErrorKind::NotConnected.into());
    fixture.finish().unwrap();
    assert!(!fixture.owner.faulted.load(Ordering::Acquire));
}

#[test]
fn every_dynamic_start_checks_the_shared_reaper_health() {
    struct ServiceOwner {
        shared: Arc<Waiters>,
        owner: Arc<ReceiverOwner>,
    }
    impl Drop for ServiceOwner {
        fn drop(&mut self) {
            self.owner.request_stop();
            self.shared.reaper.request_stop();
            let _ = self.shared.reaper.join();
            let _ = self.owner.join();
        }
    }
    let shared = Arc::new(Waiters::default());
    let owner = Arc::new(ReceiverOwner::default());
    let _cleanup = ServiceOwner {
        shared: shared.clone(),
        owner: owner.clone(),
    };
    owner
        .start(|owner| {
            owner.prepare(&shared)?;
            thread::Builder::new().spawn(owner.wrap(|| {}))
        })
        .unwrap();
    // Establish actual normal reclamation before stopping the helper, so the
    // second attempt cannot be rejected merely by a racing retirement fault.
    let first_reaped = until(|| owner.state().receivers.is_empty());
    let healthy_before_stop = !owner.faulted.load(Ordering::Acquire);
    // Deliberately stop the shared local helper, with no network activity.
    shared.reaper.request_stop();
    let reaper = shared.reaper.join();
    let checked = AtomicBool::new(false);
    let called = AtomicBool::new(false);
    let rejected = owner.start(|owner| {
        checked.store(true, Ordering::Release);
        owner.prepare(&shared)?;
        called.store(true, Ordering::Release);
        thread::Builder::new().spawn(owner.wrap(|| {}))
    });
    owner.request_stop();
    let joined = owner.join();
    reaper.unwrap();
    joined.unwrap();
    assert!(first_reaped && healthy_before_stop && checked.load(Ordering::Acquire));
    assert!(rejected.is_err() && !called.load(Ordering::Acquire));
    assert!(owner.state().receivers.is_empty());
}

#[test]
fn unused_follower_never_allocates_a_receiver_owner() {
    let follower = Follower::default();
    follower.configure(None).unwrap();
    follower.request_stop();
    follower.join_receivers().unwrap();
    assert!(follower.receivers.get().is_none());
}
