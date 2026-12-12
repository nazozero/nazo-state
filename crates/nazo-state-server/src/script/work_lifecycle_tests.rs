//! Cold owner tests use the real eager worker, channel, command and source.
use super::*;
use std::{
    cell::RefCell,
    io::Read,
    sync::Weak,
    time::{Duration, Instant},
};

const GUARD: Duration = Duration::from_secs(15);

thread_local! {
    // Observe the real concurrent-join wait, without changing its outcome.
    static JOIN_WAIT: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
}

pub(super) fn before_join_wait() {
    JOIN_WAIT.with(|slot| {
        if let Some(ready) = slot.borrow_mut().take() {
            let _ = ready.send(());
        }
    });
}

struct Source {
    memory: crate::Memory,
    entered: mpsc::Sender<ThreadId>,
    start: Mutex<Option<mpsc::Receiver<()>>>,
    before_drop: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    dropped: mpsc::Sender<ThreadId>,
}

impl EngineSource for Source {
    type View<'a> = crate::Memory;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let _ = self.entered.send(thread::current().id());
        if let Some(start) = self.start.lock().unwrap().take() {
            start.recv_timeout(GUARD).unwrap();
        }
        run(&self.memory)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Some(probe) = self.before_drop.get_mut().unwrap() {
            probe();
        }
        let _ = self.dropped.send(thread::current().id());
    }
}

fn source() -> (
    Arc<Source>,
    Weak<Source>,
    mpsc::Receiver<ThreadId>,
    mpsc::Receiver<ThreadId>,
) {
    let (entered, ready) = mpsc::channel();
    let (dropped, gone) = mpsc::channel();
    let db = Arc::new(Source {
        memory: crate::Memory::default(),
        entered,
        start: Mutex::new(None),
        before_drop: Mutex::new(None),
        dropped,
    });
    let weak = Arc::downgrade(&db);
    (db, weak, ready, gone)
}

#[test]
fn idle_stop_joins_source_while_waiters_and_sender_remain_live() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    let executor = &waiters.scripts.executor;
    assert!(weak.upgrade().is_some());
    assert!(executor.configured());
    assert_eq!(
        executor.join().unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    for _ in 0..2 {
        executor.request_stop().unwrap();
        executor.join().unwrap();
    }
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
    assert!(executor.configured()); // The explicit Stop, not sender Drop, exited.
    assert_eq!(Arc::strong_count(&waiters), 1);
    eprintln!(
        "LUA_OWNER_LAYOUT executor={} lifecycle={} task={} message={}",
        std::mem::size_of::<Executor>(),
        std::mem::size_of::<Lifecycle>(),
        std::mem::size_of::<Task>(),
        std::mem::size_of::<Message>(),
    );
}

#[test]
fn terminal_before_install_and_duplicate_install_never_spawn_an_extra_owner() {
    let waiters = Arc::new(Waiters::default());
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    let (db, weak, ready, gone) = source();
    assert_eq!(
        install(db, &waiters).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    assert!(weak.upgrade().is_none());
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), thread::current().id());
    assert!(matches!(
        ready.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    assert!(!waiters.scripts.executor.configured());

    let waiters = Arc::new(Waiters::default());
    let (first, first_weak, first_ready, first_gone) = source();
    install(first, &waiters).unwrap();
    let first_worker = first_ready.recv_timeout(GUARD).unwrap();
    let (second, second_weak, second_ready, second_gone) = source();
    assert_eq!(
        install(second, &waiters).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert!(second_weak.upgrade().is_none());
    assert_eq!(
        second_gone.recv_timeout(GUARD).unwrap(),
        thread::current().id()
    );
    assert!(matches!(
        second_ready.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    assert_eq!(first_gone.recv_timeout(GUARD).unwrap(), first_worker);
    assert!(first_weak.upgrade().is_none());
}

#[test]
fn failure_during_source_entry_still_leaves_a_joinable_worker() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    let (start, receive) = mpsc::channel();
    *db.start.lock().unwrap() = Some(receive);
    // A real spawned owner enters its source, then panics before recv. This
    // exercises handle publication even when the worker never reaches its loop.
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    // The typed installer borrows its source through worker readiness. Let
    // that temporary caller ownership retire before provoking entry failure,
    // so this control can attribute the final destructor to the worker.
    assert_eq!(weak.strong_count(), 1);
    drop(start);
    for _ in 0..2 {
        waiters.scripts.executor.request_stop().unwrap();
        assert!(waiters.scripts.executor.join().is_err());
    }
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
    assert!(waiters.scripts.executor.configured());
    assert_eq!(Arc::strong_count(&waiters), 1);
}

#[test]
fn late_dispatch_after_queued_stop_or_join_never_creates_a_fake_completion() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    let (start, receive) = mpsc::channel();
    *db.start.lock().unwrap() = Some(receive);
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    let executor = &waiters.scripts.executor;
    executor.request_stop().unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    for joined in [false, true] {
        if joined {
            start.send(()).unwrap();
            executor.join().unwrap();
        }
        // Before release, Stop fills the sole slot. After join, reception is
        // disconnected. Neither error path may manufacture a completed task.
        let (connection, mut peer) = super::tests::connection();
        assert!(executor.claim());
        assert!(
            executor
                .dispatch(
                    &waiters.clients,
                    connection,
                    Some(Permit::acquire(&waiters).unwrap()),
                    12,
                    completed.clone(),
                    wake.clone(),
                    &unavailable_start,
                )
                .is_err()
        );
        assert!(!executor.busy.load(Ordering::Acquire));
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        assert!(completed.take().is_empty());
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
}

#[test]
fn stop_behind_a_queued_task_preserves_its_real_completion_and_permit() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    let (start, receive) = mpsc::channel();
    *db.start.lock().unwrap() = Some(receive);
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (connection, mut peer) = super::tests::connection();
    let executor = &waiters.scripts.executor;
    assert!(executor.claim());
    executor
        .dispatch(
            &waiters.clients,
            connection,
            Some(Permit::acquire(&waiters).unwrap()),
            7,
            completed.clone(),
            wake,
            &unavailable_start,
        )
        .unwrap();
    let owner = waiters.clone();
    let stopper = thread::spawn(move || owner.scripts.executor.request_stop());
    let mut state = executor.lifecycle.lock().unwrap();
    while state.stop == Stop::Open {
        let result = executor.changed.wait_timeout(state, GUARD).unwrap();
        state = result.0;
        assert!(!result.1.timed_out(), "Stop was not requested");
    }
    assert!(state.stop == Stop::Sending); // The only slot still owns Run(Task).
    drop(state);
    assert!(completed.take().is_empty());
    start.send(()).unwrap();
    stopper.join().unwrap().unwrap();
    executor.join().unwrap();
    let mut finished = completed.take();
    assert_eq!(finished.len(), 1);
    let finished = finished.pop().unwrap().into_finished();
    assert_eq!(finished.slot, 7);
    assert!(matches!(finished.result, Ok(true)));
    assert!(!finished.connection.script_worker);
    assert!(!finished.connection.script_offload);
    assert!(delivery.take_ready().unwrap().contains(&7));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    drop(finished);
    let mut reply = Vec::new();
    peer.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b":13\r\n");
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert!(!executor.busy.load(Ordering::Acquire));
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
}

#[test]
fn concurrent_join_waits_for_thread_exit_and_self_join_keeps_the_handle_owned() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    let (dropping, at_drop) = mpsc::channel();
    let (finish, release) = mpsc::channel();
    let release = Mutex::new(release);
    let owner = Arc::downgrade(&waiters);
    *db.before_drop.lock().unwrap() = Some(Box::new(move || {
        let result = owner.upgrade().unwrap().scripts.executor.join();
        let _ = dropping.send(result.map_err(|error| error.kind()));
        let _ = release.lock().unwrap().recv_timeout(GUARD);
    }));
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    waiters.scripts.executor.request_stop().unwrap();
    assert_eq!(
        at_drop.recv_timeout(GUARD).unwrap(),
        Err(io::ErrorKind::WouldBlock)
    );
    let first_owner = waiters.clone();
    let first = thread::spawn(move || first_owner.scripts.executor.join());
    let executor = &waiters.scripts.executor;
    let mut state = executor.lifecycle.lock().unwrap();
    while !matches!(state.worker, Worker::Joining(_)) {
        let result = executor.changed.wait_timeout(state, GUARD).unwrap();
        state = result.0;
        assert!(
            !result.1.timed_out(),
            "First joiner did not take responsibility"
        );
    }
    drop(state);
    let (waiting, observed_wait) = mpsc::channel();
    let (done, completed) = mpsc::channel();
    let second_owner = waiters.clone();
    let second = thread::spawn(move || {
        JOIN_WAIT.with(|slot| *slot.borrow_mut() = Some(waiting));
        let result = second_owner.scripts.executor.join();
        done.send(result).unwrap();
    });
    observed_wait.recv_timeout(GUARD).unwrap();
    assert!(matches!(
        completed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    finish.send(()).unwrap();
    first.join().unwrap().unwrap();
    completed.recv_timeout(GUARD).unwrap().unwrap();
    second.join().unwrap();
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
    assert_eq!(Arc::strong_count(&waiters), 1);
}

#[test]
fn kill_then_stop_joins_a_busy_lua_owner_with_its_original_completion() {
    let waiters = Arc::new(Waiters::default());
    waiters.config.lua_time_limit.store(1, Ordering::Relaxed);
    let (db, weak, ready, gone) = source();
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (mut connection, mut peer) = super::tests::connection();
    let mut wire = Vec::new();
    crate::resp::command(&mut wire, &[b"EVAL", b"while true do end", b"0"]);
    connection.rx = wire;
    let executor = &waiters.scripts.executor;
    assert!(executor.claim());
    executor
        .dispatch(
            &waiters.clients,
            connection,
            Some(Permit::acquire(&waiters).unwrap()),
            9,
            completed.clone(),
            wake,
            &unavailable_start,
        )
        .unwrap();
    let deadline = Instant::now() + GUARD;
    while waiters.clients.script_busy_message().is_none() {
        if Instant::now() >= deadline {
            waiters.scripts.shutdown();
            executor.request_stop().unwrap();
            executor.join().unwrap();
            panic!("real Lua execution did not enter BUSY");
        }
        thread::yield_now();
    }
    waiters.scripts.shutdown();
    executor.request_stop().unwrap();
    executor.join().unwrap();
    let mut finished = completed.take();
    assert_eq!(finished.len(), 1);
    let finished = finished.pop().unwrap().into_finished();
    assert_eq!(finished.slot, 9);
    assert!(finished.result.is_ok());
    assert!(!executor.busy.load(Ordering::Acquire));
    assert!(delivery.take_ready().unwrap().contains(&9));
    drop(finished);
    let mut reply = Vec::new();
    peer.read_to_end(&mut reply).unwrap();
    assert!(reply.starts_with(b"-"));
    assert!(reply.windows(6).any(|word| word == b"killed"));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
}

#[test]
fn terminal_kill_covers_queued_and_claimed_infinite_scripts() {
    for (queued, function) in [(true, false), (false, false), (true, true), (false, true)] {
        let waiters = Arc::new(Waiters::default());
        waiters.config.lua_time_limit.store(1, Ordering::Relaxed);
        let (db, weak, ready, gone) = source();
        if function {
            // Warm the real library VM before the terminal boundary. Its next
            // invocation must not reset the previous completed phase to zero.
            let (mut setup, mut peer) = super::tests::connection();
            setup.rx.clear();
            crate::resp::command(
                &mut setup.rx,
                &[
                    b"FUNCTION",
                    b"LOAD",
                    b"#!lua name=terminal\nredis.register_function('terminal',function(keys,args) if args[1] then while true do end end; return 13 end)",
                ],
            );
            crate::resp::command(&mut setup.rx, &[b"FCALL", b"terminal", b"0"]);
            let mut delivery = Delivery::new(&waiters.channels, &waiters);
            assert!(
                setup
                    .step_with_session(&db.memory, 0, false, &mut delivery, 2)
                    .unwrap()
            );
            let expected = b"$8\r\nterminal\r\n:13\r\n";
            let mut reply = vec![0; expected.len()];
            peer.read_exact(&mut reply).unwrap();
            assert_eq!(reply, expected);
        }
        let (start, receive) = mpsc::channel();
        *db.start.lock().unwrap() = Some(receive);
        install(db, &waiters).unwrap();
        let worker = ready.recv_timeout(GUARD).unwrap();
        let mut delivery = Delivery::new(&waiters.channels, &waiters);
        let wake = delivery.notifier().unwrap();
        let completed = Arc::<Completions>::default();
        let (mut connection, mut peer) = super::tests::connection();
        connection.rx.clear();
        if function {
            crate::resp::command(&mut connection.rx, &[b"FCALL", b"terminal", b"0", b"loop"]);
        } else {
            crate::resp::command(&mut connection.rx, &[b"EVAL", b"while true do end", b"0"]);
        }
        let executor = &waiters.scripts.executor;
        assert!(executor.claim());
        let mut connection = Some(connection);
        let mut dispatch = || {
            executor
                .dispatch(
                    &waiters.clients,
                    connection.take().unwrap(),
                    Some(Permit::acquire(&waiters).unwrap()),
                    17,
                    completed.clone(),
                    wake.clone(),
                    &unavailable_start,
                )
                .unwrap();
        };
        if queued {
            dispatch();
        }
        // No VM is running yet. The ordinary one-time scan misses both the
        // queued task and an earlier claim which has not dispatched its task.
        waiters.scripts.shutdown_terminal();
        waiters.scripts.shutdown_terminal();
        if !queued {
            dispatch();
        }
        assert!(completed.take().is_empty());
        start.send(()).unwrap();
        let finished = await_script_completion(&waiters, &completed);
        executor.request_stop().unwrap();
        executor.join().unwrap();
        assert_eq!(finished.slot, 17);
        assert!(finished.result.is_ok());
        assert!(!executor.busy.load(Ordering::Acquire));
        assert!(delivery.take_ready().unwrap().contains(&17));
        drop(finished);
        let mut reply = Vec::new();
        peer.read_to_end(&mut reply).unwrap();
        assert!(
            reply.starts_with(b"-"),
            "missing real command error: {reply:?}"
        );
        assert!(reply.windows(6).any(|word| word == b"killed"));
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
        assert!(weak.upgrade().is_none());
    }
}

fn await_script_completion(waiters: &Waiters, completed: &Completions) -> Finished {
    let deadline = Instant::now() + GUARD;
    loop {
        let mut finished = completed.take();
        if !finished.is_empty() {
            assert_eq!(finished.len(), 1);
            return finished.pop().unwrap().into_finished();
        }
        if Instant::now() >= deadline {
            // A regression must fail rather than strand an infinite VM in the
            // test process. This fallback is after the assertion deadline and
            // can never satisfy the successful terminal-cancellation oracle.
            waiters.scripts.shutdown();
            let _ = waiters.scripts.executor.request_stop();
            let _ = waiters.scripts.executor.join();
            panic!("terminal cancellation missed the late real Lua invocation");
        }
        thread::yield_now();
    }
}

#[test]
fn ordinary_shutdown_scan_keeps_late_execution_available() {
    let waiters = Arc::new(Waiters::default());
    let (db, weak, ready, gone) = source();
    let (start, receive) = mpsc::channel();
    *db.start.lock().unwrap() = Some(receive);
    install(db, &waiters).unwrap();
    let worker = ready.recv_timeout(GUARD).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let completed = Arc::<Completions>::default();
    let (connection, mut peer) = super::tests::connection();
    let executor = &waiters.scripts.executor;
    assert!(executor.claim());
    executor
        .dispatch(
            &waiters.clients,
            connection,
            Some(Permit::acquire(&waiters).unwrap()),
            18,
            completed.clone(),
            delivery.notifier().unwrap(),
            &unavailable_start,
        )
        .unwrap();
    waiters.scripts.shutdown();
    start.send(()).unwrap();
    let finished = await_script_completion(&waiters, &completed);
    executor.request_stop().unwrap();
    executor.join().unwrap();
    assert!(finished.result.is_ok());
    drop(finished);
    let mut reply = Vec::new();
    peer.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b":13\r\n");
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert_eq!(gone.recv_timeout(GUARD).unwrap(), worker);
    assert!(weak.upgrade().is_none());
}

#[test]
fn terminal_kill_recovers_poison_without_reopening_business_paths() {
    let scripts = super::super::Scripts::default();
    let running = Arc::<super::super::Running>::default();
    scripts
        .active
        .lock()
        .unwrap()
        .running
        .push((false, Arc::downgrade(&running)));
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _active = scripts.active.lock().unwrap();
        panic!("poison script activity before terminal cleanup");
    }));
    assert!(poisoned.is_err());
    scripts.shutdown_terminal();
    scripts.shutdown_terminal();
    assert!(running.check().is_err());
    assert!(scripts.active.is_poisoned());
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scripts.shutdown())).is_err());
}
