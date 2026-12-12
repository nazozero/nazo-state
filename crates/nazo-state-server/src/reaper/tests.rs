use super::*;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

const GUARD: Duration = Duration::from_secs(5);

struct Action(Box<dyn Fn() -> Progress + Send + Sync>);
impl Reclaim for Action {
    fn reclaim(&self) -> Progress {
        self.0()
    }
}
fn owner(run: impl Fn() -> Progress + Send + Sync + 'static) -> Arc<dyn Reclaim> {
    Arc::new(Action(Box::new(run)))
}
fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + GUARD;
    while !condition() {
        assert!(Instant::now() < end, "cold reaper checkpoint timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);
impl Gate {
    fn wait(&self) {
        let guard = self.0.lock().unwrap_or_else(|error| error.into_inner());
        // TLS cleanup must not panic if its test is already unwinding.
        drop(self.1.wait_timeout_while(guard, GUARD, |open| !*open));
    }
    fn open(&self) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = true;
        self.1.notify_all();
    }
}

struct Tls {
    gate: Arc<Gate>,
    entered: mpsc::Sender<()>,
    _lease: Arc<()>,
}
impl Drop for Tls {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        self.gate.wait();
    }
}
thread_local! {
    static TLS: RefCell<Option<Tls>> = const { RefCell::new(None) };
}

#[test]
fn unused_registration_and_failed_activation_start_no_worker() {
    let unused = Reaper::default();
    assert!(unused.inner.get().is_none());
    assert!(unused.notify(Slot::Receiver).is_err());
    unused.request_stop();
    unused.join().unwrap();
    assert!(unused.inner.get().is_none());
    assert!(unused.activate().is_err());

    let reaper = Reaper::default();
    let module = owner(|| Progress::Idle);
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    assert!(reaper.inner.get().unwrap().recover().worker.is_none());
    let error = reaper
        .activate_with(|_| Err(io::Error::other("fixture OS spawn failure")))
        .unwrap_err();
    assert_eq!(error.to_string(), "fixture OS spawn failure");
    assert!(reaper.inner.get().unwrap().recover().worker.is_none());
    assert!(reaper.notify(Slot::Receiver).is_err());
    reaper.join().unwrap();
    assert!(
        reaper
            .register(Slot::Cluster, Arc::downgrade(&module))
            .is_err()
    );
}

#[test]
fn two_fixed_slots_receive_idle_notifications_on_one_unlocked_worker() {
    let reaper = Arc::new(Reaper::default());
    let (send, receive) = mpsc::channel();
    let make = |slot: usize| {
        let shared = Arc::downgrade(&reaper);
        let send = send.clone();
        owner(move || {
            let reaper = shared.upgrade().unwrap();
            assert!(reaper.inner.get().unwrap().state.try_lock().is_ok());
            send.send((slot, std::thread::current().id())).unwrap();
            Progress::Idle
        })
    };
    let receiver = make(0);
    let cluster = make(1);
    reaper
        .register(Slot::Receiver, Arc::downgrade(&receiver))
        .unwrap();
    reaper
        .register(Slot::Cluster, Arc::downgrade(&cluster))
        .unwrap();
    let other = owner(|| Progress::Idle);
    assert_eq!(
        reaper
            .register(Slot::Receiver, Arc::downgrade(&other))
            .unwrap_err()
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    reaper.activate().unwrap();
    let thread = reaper
        .inner
        .get()
        .unwrap()
        .recover()
        .worker
        .as_ref()
        .unwrap()
        .thread
        .id();
    reaper.activate().unwrap();
    for (slot, expected) in [(Slot::Receiver, 0), (Slot::Cluster, 1), (Slot::Receiver, 0)] {
        reaper.notify(slot).unwrap();
        assert_eq!(receive.recv_timeout(GUARD).unwrap(), (expected, thread));
    }
    until(|| Arc::strong_count(&receiver) == 1 && Arc::strong_count(&cluster) == 1);
    reaper.join().unwrap();
}

#[test]
fn pending_rechecks_without_any_service_poll_or_further_notification() {
    let reaper = Reaper::default();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let (send, receive) = mpsc::channel();
    let module = owner(move || {
        let count = count.fetch_add(1, Ordering::SeqCst) + 1;
        send.send(count).unwrap();
        if count == 1 {
            Progress::Pending
        } else {
            Progress::Idle
        }
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    assert_eq!(receive.recv_timeout(GUARD).unwrap(), 1);
    assert_eq!(receive.recv_timeout(GUARD).unwrap(), 2);
    until(|| Arc::strong_count(&module) == 1);
    let inner = reaper.inner.get().unwrap();
    assert!(inner.recover().entries[0].retry.is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    reaper.join().unwrap();
}

#[test]
fn notifications_during_a_callback_survive_its_idle_result_and_coalesce() {
    let reaper = Reaper::default();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let held = Arc::<Gate>::default();
    let gate = held.clone();
    let (send, receive) = mpsc::channel();
    let module = owner(move || {
        let count = count.fetch_add(1, Ordering::SeqCst) + 1;
        send.send(count).unwrap();
        if count == 1 {
            gate.wait();
        }
        Progress::Idle
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    assert_eq!(receive.recv_timeout(GUARD).unwrap(), 1);
    for _ in 0..32 {
        reaper.notify(Slot::Receiver).unwrap();
    }
    held.open();
    assert_eq!(receive.recv_timeout(GUARD).unwrap(), 2);
    until(|| Arc::strong_count(&module) == 1);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let state = reaper.inner.get().unwrap().recover();
    assert!(!state.entries[0].dirty && state.entries[0].retry.is_none());
    drop(state);
    reaper.join().unwrap();
}

#[test]
fn a_pending_weak_owner_is_released_before_the_worker_sleeps() {
    let reaper = Reaper::default();
    let (send, receive) = mpsc::channel();
    let module = owner(move || {
        send.send(()).unwrap();
        Progress::Pending
    });
    let weak = Arc::downgrade(&module);
    reaper.register(Slot::Cluster, weak.clone()).unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Cluster).unwrap();
    receive.recv_timeout(GUARD).unwrap();
    drop(module);
    until(|| weak.upgrade().is_none());
    until(|| {
        reaper.inner.get().unwrap().recover().entries[1]
            .owner
            .is_none()
    });
    let replacement = owner(|| Progress::Idle);
    reaper
        .register(Slot::Cluster, Arc::downgrade(&replacement))
        .unwrap();
    reaper.join().unwrap();
}

#[test]
fn concurrent_terminal_joins_wait_for_the_real_tls_lease() {
    let reaper = Arc::new(Reaper::default());
    let lease = Arc::new(());
    let weak = Arc::downgrade(&lease);
    let lease = Mutex::new(Some(lease));
    let held = Arc::<Gate>::default();
    let gate = held.clone();
    let (enter, entered) = mpsc::channel();
    let (done, callback) = mpsc::channel();
    let module = owner(move || {
        TLS.with(|slot| {
            *slot.borrow_mut() = Some(Tls {
                gate: gate.clone(),
                entered: enter.clone(),
                _lease: lease.lock().unwrap().take().unwrap(),
            })
        });
        done.send(()).unwrap();
        Progress::Idle
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    callback.recv_timeout(GUARD).unwrap();
    let (send, receive) = mpsc::channel();
    let mut joiners = Vec::new();
    for index in 0..2 {
        let reaper = reaper.clone();
        let send = send.clone();
        joiners.push(std::thread::spawn(move || {
            send.send((index, reaper.join().is_ok())).unwrap()
        }));
        if index == 0 {
            entered.recv_timeout(GUARD).unwrap();
        }
    }
    until(|| reaper.inner.get().unwrap().recover().join_waiters == 1);
    assert!(receive.try_recv().is_err());
    assert!(weak.upgrade().is_some());
    held.open();
    for _ in 0..2 {
        assert!(receive.recv_timeout(GUARD).unwrap().1);
    }
    for joiner in joiners {
        joiner.join().unwrap();
    }
    assert!(weak.upgrade().is_none());
    assert!(reaper.inner.get().unwrap().recover().worker.is_none());
    assert!(reaper.notify(Slot::Receiver).is_err());
    assert!(reaper.activate().is_err());
}

#[test]
fn self_join_is_rejected_while_another_caller_owns_the_handle() {
    let reaper = Arc::new(Reaper::default());
    let shared = Arc::downgrade(&reaper);
    let held = Arc::<Gate>::default();
    let gate = held.clone();
    let (ready, entered) = mpsc::channel();
    let (send, receive) = mpsc::channel();
    let module = owner(move || {
        ready.send(()).unwrap();
        gate.wait();
        send.send(shared.upgrade().unwrap().join().unwrap_err().to_string())
            .unwrap();
        Progress::Idle
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    entered.recv_timeout(GUARD).unwrap();
    let joining = reaper.clone();
    let joiner = std::thread::spawn(move || joining.join());
    until(|| reaper.inner.get().unwrap().recover().joining);
    held.open();
    assert_eq!(
        receive.recv_timeout(GUARD).unwrap(),
        "cold reaper cannot join itself"
    );
    joiner.join().unwrap().unwrap();
}

#[test]
fn callback_panic_closes_scheduling_and_retains_payload_until_terminal_join() {
    struct Payload(Arc<AtomicBool>);
    impl Drop for Payload {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let reaper = Reaper::default();
    let dropped = Arc::new(AtomicBool::new(false));
    let payload = dropped.clone();
    let module = owner(move || std::panic::panic_any(Payload(payload.clone())));
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    until(|| reaper.inner.get().unwrap().recover().closed);
    assert!(reaper.inner.get().unwrap().recover().worker.is_some());
    assert!(!dropped.load(Ordering::Acquire));
    assert!(reaper.notify(Slot::Receiver).is_err());
    assert!(reaper.activate().is_err());
    assert!(
        reaper
            .register(Slot::Cluster, Arc::downgrade(&module))
            .is_err()
    );
    assert!(reaper.join().is_err());
    assert!(dropped.load(Ordering::Acquire));
    assert!(reaper.join().is_err());
}

#[test]
fn stop_racing_os_spawn_retains_the_unpublished_handle_until_real_tls_join() {
    let reaper = Arc::new(Reaper::default());
    let activating = reaper.clone();
    let (spawned, spawn) = mpsc::channel();
    let (publish, publishing) = mpsc::channel();
    let held = Arc::<Gate>::default();
    let gate = held.clone();
    let (enter, entered) = mpsc::channel();
    let lease = Arc::new(());
    let weak = Arc::downgrade(&lease);
    let activator = std::thread::spawn(move || {
        activating.activate_with(|inner| {
            let handle = std::thread::spawn(move || {
                TLS.with(|slot| {
                    *slot.borrow_mut() = Some(Tls {
                        gate,
                        entered: enter,
                        _lease: lease,
                    })
                });
                run(inner);
            });
            spawned.send(()).unwrap();
            publishing.recv_timeout(GUARD).unwrap();
            Ok(handle)
        })
    });
    spawn.recv_timeout(GUARD).unwrap();
    let joining = reaper.clone();
    let (done, finished) = mpsc::channel();
    let joiner = std::thread::spawn(move || done.send(joining.join()).unwrap());
    until(|| reaper.closed.load(Ordering::Acquire));
    assert!(finished.try_recv().is_err());
    publish.send(()).unwrap();
    assert_eq!(
        activator.join().unwrap().unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    entered.recv_timeout(GUARD).unwrap();
    assert!(finished.try_recv().is_err());
    assert!(weak.upgrade().is_some());
    held.open();
    finished.recv_timeout(GUARD).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(weak.upgrade().is_none());
    assert!(reaper.inner.get().unwrap().recover().worker.is_none());
}

#[test]
fn tls_destructor_rejects_self_join_while_an_external_join_owns_the_handle() {
    struct JoiningTls {
        owner: Weak<Reaper>,
        gate: Arc<Gate>,
        entered: mpsc::Sender<()>,
        result: mpsc::Sender<io::Result<()>>,
    }
    impl Drop for JoiningTls {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            self.gate.wait();
            let result = self
                .owner
                .upgrade()
                .ok_or_else(|| io::Error::other("TLS reaper owner was released"))
                .and_then(|owner| owner.join());
            let _ = self.result.send(result);
        }
    }
    thread_local! {
        static JOINING_TLS: RefCell<Option<JoiningTls>> = const { RefCell::new(None) };
    }
    let reaper = Arc::new(Reaper::default());
    let shared = Arc::downgrade(&reaper);
    let held = Arc::<Gate>::default();
    let gate = held.clone();
    let (enter, entered) = mpsc::channel();
    let (answer, answered) = mpsc::channel();
    let (ready, callback) = mpsc::channel();
    let module = owner(move || {
        JOINING_TLS.with(|slot| {
            *slot.borrow_mut() = Some(JoiningTls {
                owner: shared.clone(),
                gate: gate.clone(),
                entered: enter.clone(),
                result: answer.clone(),
            })
        });
        ready.send(()).unwrap();
        Progress::Idle
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    callback.recv_timeout(GUARD).unwrap();
    let joining = reaper.clone();
    let joiner = std::thread::spawn(move || joining.join());
    entered.recv_timeout(GUARD).unwrap();
    until(|| {
        let state = reaper.inner.get().unwrap().recover();
        state.joining && state.worker.as_ref().unwrap().handle.is_none()
    });
    held.open();
    assert_eq!(
        answered
            .recv_timeout(GUARD)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "cold reaper cannot join itself"
    );
    joiner.join().unwrap().unwrap();
    reaper.join().unwrap();
}

#[test]
fn payload_drop_reenters_published_failure_and_panics_without_stranding_joiners() {
    struct Payload {
        owner: Weak<Reaper>,
        observed: mpsc::Sender<io::Result<()>>,
        gate: Arc<Gate>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let result = self
                .owner
                .upgrade()
                .ok_or_else(|| io::Error::other("payload reaper owner was released"))
                .and_then(|owner| owner.join());
            let _ = self.observed.send(result);
            self.gate.wait();
            panic!("expected payload destructor panic after terminal publication");
        }
    }
    let reaper = Arc::new(Reaper::default());
    let shared = Arc::downgrade(&reaper);
    let tls = Arc::<Gate>::default();
    let tls_gate = tls.clone();
    let (enter, entered) = mpsc::channel();
    let payload = Arc::<Gate>::default();
    let payload_gate = payload.clone();
    let (observe, observed) = mpsc::channel();
    let module = owner(move || {
        TLS.with(|slot| {
            *slot.borrow_mut() = Some(Tls {
                gate: tls_gate.clone(),
                entered: enter.clone(),
                _lease: Arc::new(()),
            })
        });
        std::panic::panic_any(Payload {
            owner: shared.clone(),
            observed: observe.clone(),
            gate: payload_gate.clone(),
        });
    });
    reaper
        .register(Slot::Receiver, Arc::downgrade(&module))
        .unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    entered.recv_timeout(GUARD).unwrap();
    let joining = reaper.clone();
    let primary =
        std::thread::spawn(move || catch_unwind(AssertUnwindSafe(|| joining.join())).is_err());
    until(|| reaper.inner.get().unwrap().recover().joining);
    let joining = reaper.clone();
    let (done, finished) = mpsc::channel();
    let secondary = std::thread::spawn(move || done.send(joining.join()).unwrap());
    until(|| reaper.inner.get().unwrap().recover().join_waiters == 1);
    assert!(observed.try_recv().is_err());
    tls.open();
    assert_eq!(
        observed
            .recv_timeout(GUARD)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "cold reaper worker panicked"
    );
    assert_eq!(
        finished
            .recv_timeout(GUARD)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "cold reaper worker panicked"
    );
    assert!(!primary.is_finished());
    payload.open();
    assert!(primary.join().unwrap());
    secondary.join().unwrap();
    assert!(reaper.join().is_err());
    assert!(!reaper.inner.get().unwrap().recover().joining);
}

#[test]
fn last_owner_and_original_payload_drop_only_after_terminal_join_publication() {
    type Observation = (&'static str, std::thread::ThreadId, bool);
    fn observe(who: &'static str, reaper: &Weak<Reaper>, out: &mpsc::Sender<Observation>) {
        let published = reaper.upgrade().is_some_and(|reaper| {
            reaper
                .inner
                .get()
                .unwrap()
                .state
                .try_lock()
                .is_ok_and(|state| state.worker.is_none() && !state.joining && state.join_failed)
        });
        let _ = out.send((who, std::thread::current().id(), published));
    }
    struct Payload {
        reaper: Weak<Reaper>,
        out: mpsc::Sender<Observation>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            observe("payload", &self.reaper, &self.out);
        }
    }
    struct LastOwner {
        reaper: Weak<Reaper>,
        entered: mpsc::Sender<()>,
        gate: Arc<Gate>,
        out: mpsc::Sender<Observation>,
    }
    impl Reclaim for LastOwner {
        fn reclaim(&self) -> Progress {
            self.entered.send(()).unwrap();
            self.gate.wait();
            std::panic::panic_any(Payload {
                reaper: self.reaper.clone(),
                out: self.out.clone(),
            });
        }
    }
    impl Drop for LastOwner {
        fn drop(&mut self) {
            observe("owner", &self.reaper, &self.out);
            panic!("expected last owner destructor panic after terminal publication");
        }
    }
    let reaper = Arc::new(Reaper::default());
    let held = Arc::<Gate>::default();
    let (enter, entered) = mpsc::channel();
    let (out, observed) = mpsc::channel();
    let module: Arc<dyn Reclaim> = Arc::new(LastOwner {
        reaper: Arc::downgrade(&reaper),
        entered: enter,
        gate: held.clone(),
        out,
    });
    let weak = Arc::downgrade(&module);
    reaper.register(Slot::Receiver, weak.clone()).unwrap();
    reaper.activate().unwrap();
    reaper.notify(Slot::Receiver).unwrap();
    entered.recv_timeout(GUARD).unwrap();
    drop(module);
    assert_eq!(weak.strong_count(), 1);
    held.open();
    until(|| {
        reaper
            .inner
            .get()
            .unwrap()
            .recover()
            .worker
            .as_ref()
            .unwrap()
            .handle
            .as_ref()
            .unwrap()
            .is_finished()
    });
    assert!(
        observed.try_recv().is_err(),
        "a destructor ran on the worker"
    );
    assert!(weak.upgrade().is_some());
    let terminal = std::thread::current().id();
    assert!(catch_unwind(AssertUnwindSafe(|| reaper.join())).is_err());
    assert_eq!(
        observed.recv_timeout(GUARD).unwrap(),
        ("owner", terminal, true)
    );
    assert_eq!(
        observed.recv_timeout(GUARD).unwrap(),
        ("payload", terminal, true)
    );
    assert!(weak.upgrade().is_none());
    assert!(reaper.join().is_err());
}
