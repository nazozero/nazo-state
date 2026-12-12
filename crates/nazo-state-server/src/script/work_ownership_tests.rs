//! Common controls for an accepted task whose actual Source never enters recv.
//! Source failure is explicitly permitted only after a successful try_send.
use super::*;
use crate::engine::Persisted;
use std::{
    cell::RefCell,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::Weak,
    time::Duration,
};

const GUARD: Duration = Duration::from_secs(10);
const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
const EVAL: &[u8] = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n";

thread_local! {
    // A one-shot observation of the real Ok arm, never a substitute for send.
    static ACCEPTED: RefCell<Option<mpsc::Sender<usize>>> = const { RefCell::new(None) };
}

pub(super) fn accepted(slot: usize) {
    ACCEPTED.with(|observer| {
        if let Some(observer) = observer.borrow_mut().take() {
            let _ = observer.send(slot);
        }
    });
}

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Source {
    _native: Persisted<false>,
    entered: mpsc::Sender<ThreadId>,
    fail: Mutex<mpsc::Receiver<()>>,
    intentional: Arc<AtomicBool>,
    dropped: mpsc::Sender<ThreadId>,
}
impl EngineSource for Source {
    type View<'a> = <Persisted<false> as EngineSource>::View<'a>;

    fn with_engine<'a, R>(&'a self, _run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let _ = self.entered.send(thread::current().id());
        self.fail
            .lock()
            .unwrap()
            .recv_timeout(GUARD)
            .expect("accepted-task Source gate was not explicitly released");
        // A timeout/disconnection cannot set this flag or satisfy the oracle.
        self.intentional.store(true, Ordering::Release);
        panic!("intentional Source failure after accepting a real Lua task");
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.dropped.send(thread::current().id());
    }
}

struct Fixture {
    waiters: Arc<Waiters>,
    fail: Option<mpsc::Sender<()>>,
    entered: mpsc::Receiver<ThreadId>,
    dropped: mpsc::Receiver<ThreadId>,
    intentional: Arc<AtomicBool>,
    source: Option<Arc<Source>>,
    weak_source: Weak<Source>,
    directory: Directory,
}
impl Fixture {
    fn new() -> Self {
        let directory = Directory(
            std::env::temp_dir().join(format!("nazo-a-lua-task-{}", crate::identity::new())),
        );
        std::fs::create_dir_all(&directory.0).unwrap();
        let (entered, entry) = mpsc::channel();
        let (fail, failure) = mpsc::channel();
        let (dropped, drop_notice) = mpsc::channel();
        let intentional = Arc::new(AtomicBool::new(false));
        let source = Arc::new(Source {
            _native: Persisted::open(directory.0.clone(), 2, false).unwrap(),
            entered,
            fail: Mutex::new(failure),
            intentional: intentional.clone(),
            dropped,
        });
        let fixture = Self {
            waiters: Arc::new(Waiters::default()),
            fail: Some(fail),
            entered: entry,
            dropped: drop_notice,
            intentional,
            weak_source: Arc::downgrade(&source),
            source: Some(source),
            directory,
        };
        configure_source(fixture.source.as_ref().unwrap(), &fixture.waiters).unwrap();
        fixture
    }

    fn dispatch(
        &self,
        connection: Connection,
        permit: Option<Permit>,
        slot: usize,
        completed: Arc<Completions>,
        wake: Arc<Wake>,
    ) -> io::Result<()> {
        let source = self.source.as_ref().unwrap();
        let start = || ensure(source, &self.waiters);
        self.waiters.scripts.executor.dispatch(
            &self.waiters.clients,
            connection,
            permit,
            slot,
            completed,
            wake,
            &start,
        )
    }

    fn accepted_source(&mut self) -> ThreadId {
        // Both arms retain their typed source until the real send succeeds.
        // Remove the fixture lease before observing or joining the worker.
        drop(self.source.take());
        self.worker()
    }

    fn worker(&self) -> ThreadId {
        let entered = self.entered.recv_timeout(GUARD).unwrap();
        let state = self.waiters.scripts.executor.lifecycle.lock().unwrap();
        let Worker::Running(worker) = &state.worker else {
            panic!("real Lua handle was not registered");
        };
        assert_eq!(worker.thread().id(), entered);
        entered
    }

    fn fail(&mut self) {
        self.fail.take().unwrap().send(()).unwrap();
    }

    fn join_failure(&self, worker: ThreadId) {
        let executor = &self.waiters.scripts.executor;
        executor.request_stop().unwrap();
        assert!(executor.join().is_err());
        assert!(self.intentional.load(Ordering::Acquire));
        assert_eq!(self.dropped.recv_timeout(GUARD).unwrap(), worker);
        assert!(self.weak_source.upgrade().is_none());
        assert!(matches!(
            executor.lifecycle.lock().unwrap().worker,
            Worker::Joined { failed: true }
        ));
    }

    fn reopen_once(&self) {
        let _reopened = Persisted::<false>::open(self.directory.0.clone(), 2, false)
            .expect("Native must reopen on the first attempt after actual Lua join");
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Release the gate before a possibly blocking Stop send, also on an
        // assertion unwind. The explicit intentional flag still distinguishes it.
        drop(self.fail.take());
        drop(self.source.take());
        let _ = self.waiters.scripts.executor.request_stop();
        let _ = self.waiters.scripts.executor.join();
    }
}

fn configure_source(source: &Arc<Source>, waiters: &Arc<Waiters>) -> io::Result<()> {
    configure(source, waiters)?;
    let executor = &waiters.scripts.executor;
    assert!(
        matches!(executor.lifecycle.lock().unwrap().worker, Worker::Absent),
        "first-dispatch Source control requires an unstarted worker"
    );
    assert!(executor.sender.get().is_none());
    eprintln!("LUA_TYPED_SOURCE_CONFIGURATION worker_absent=true sender_absent=true");
    Ok(())
}

pub(super) fn dispatch_existing(
    executor: &Executor,
    clients: &crate::client::Registry,
    connection: Connection,
    permit: Option<Permit>,
    slot: usize,
    completed: Arc<Completions>,
    wake: Arc<Wake>,
) -> io::Result<()> {
    executor.dispatch(
        clients,
        connection,
        permit,
        slot,
        completed,
        wake,
        &unavailable_start,
    )
}

fn run_reactor(
    source: crate::admission::Source,
    db: &crate::Memory,
    waiters: &Arc<Waiters>,
    startup: Arc<Source>,
    initialized: mpsc::Sender<()>,
) -> io::Result<()> {
    // The main fixture retains the source through the actual send. This
    // temporary callback lease is consumed by the real first ensure, so it
    // cannot survive as an unrelated Native owner after the accepted task.
    let startup = std::cell::Cell::new(Some(startup));
    let start = || {
        let source = startup
            .take()
            .ok_or_else(|| io::Error::other("first Source startup was already attempted"))?;
        ensure(&source, waiters)
    };
    crate::reactor::run(
        source,
        db,
        &waiters.channels,
        waiters,
        2,
        false,
        &start,
        || initialized.send(()).map_err(io::Error::other),
    )
}

#[test]
fn accepted_task_source_panic_returns_socket_permit_claim_and_one_completion() {
    let mut fixture = Fixture::new();
    let waiters = fixture.waiters.clone();
    let executor = &waiters.scripts.executor;
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (connection, mut peer) = super::tests::connection();
    assert!(executor.claim());
    fixture
        .dispatch(
            connection,
            Some(Permit::acquire(&waiters).unwrap()),
            7,
            completed.clone(),
            wake,
        )
        .expect("the actual Task must be accepted before Source can panic");
    let worker = fixture.accepted_source();
    assert!(executor.busy.load(Ordering::Acquire));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    assert!(completed.take().is_empty());
    fixture.fail();
    fixture.join_failure(worker);
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    eprintln!(
        "LUA_TASK_OWNER_PHASE case=accepted-source accepted=true source_panic=true real_join=true socket_released=true permit_released=true"
    );
    assert!(
        !executor.busy.load(Ordering::Acquire),
        "LUA_TASK_OWNER_COUNTEREXAMPLE accepted-source-claim-not-returned"
    );
    assert_eq!(completed.take().len(), 1);
    assert!(completed.take().is_empty());
    assert!(delivery.take_ready().unwrap().contains(&7));
    fixture.reopen_once();
}

struct Reactor {
    sender: Option<mpsc::Sender<(TcpStream, Permit)>>,
    wake: Option<crate::admission::WakeStream>,
    worker: Option<JoinHandle<io::Result<()>>>,
}
impl Reactor {
    fn admit(&mut self, listener: &TcpListener, waiters: &Waiters) -> TcpStream {
        super::tests::admit_to_reactor(
            listener,
            self.sender.as_ref().unwrap(),
            self.wake.as_mut().unwrap(),
            waiters,
        )
    }

    fn close(&mut self) -> io::Result<()> {
        drop(self.sender.take());
        drop(self.wake.take());
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| io::Error::other("test reactor panicked"))??;
        }
        Ok(())
    }
}
impl Drop for Reactor {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn client_id(peer: &mut TcpStream) -> i64 {
    peer.write_all(b"*2\r\n$6\r\nCLIENT\r\n$2\r\nID\r\n")
        .unwrap();
    let mut reply = Vec::new();
    while !reply.ends_with(b"\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        reply.push(byte[0]);
        assert!(reply.len() <= 32, "unexpected CLIENT ID response");
    }
    assert_eq!(reply[0], b':');
    std::str::from_utf8(&reply[1..reply.len() - 2])
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn accepted_task_source_panic_recycles_exact_reactor_slot_and_keeps_other_peers() {
    let mut fixture = Fixture::new();
    let waiters = fixture.waiters.clone();
    let db = Arc::new(crate::Memory::default());
    let (sender, receiver) = mpsc::channel();
    let (wake, source) = crate::admission::wake_pair().unwrap();
    source.set_nonblocking(true).unwrap();
    let (initialized, ready) = mpsc::channel();
    let (accepted, accepted_task) = mpsc::channel();
    let shared = waiters.clone();
    let startup = fixture.source.as_ref().unwrap().clone();
    let worker = thread::spawn(move || {
        ACCEPTED.with(|observer| *observer.borrow_mut() = Some(accepted));
        run_reactor(
            crate::admission::Source::Assigned(source, receiver),
            &*db,
            &shared,
            startup,
            initialized,
        )
    });
    let mut reactor = Reactor {
        sender: Some(sender),
        wake: Some(wake),
        worker: Some(worker),
    };
    ready.recv_timeout(GUARD).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = reactor.admit(&listener, &waiters);
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    let mut failed = reactor.admit(&listener, &waiters);
    let failed_id = client_id(&mut failed);
    let failed_slot = waiters
        .clients
        .notification_slot_for_test(failed_id)
        .unwrap();
    failed.write_all(EVAL).unwrap();
    assert_eq!(accepted_task.recv_timeout(GUARD).unwrap(), failed_slot);
    let lua = fixture.accepted_source();
    fixture.fail();
    fixture.join_failure(lua);
    assert_eq!(failed.read(&mut [0]).unwrap(), 0);
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    eprintln!(
        "LUA_TASK_OWNER_PHASE case=reactor-source accepted=true source_panic=true real_join=true socket_released=true permit_released=true other_peer=true"
    );
    assert!(
        !waiters.scripts.executor.busy.load(Ordering::Acquire),
        "LUA_TASK_OWNER_COUNTEREXAMPLE reactor-source-claim-not-returned"
    );
    let mut replacement = reactor.admit(&listener, &waiters);
    let replacement_id = client_id(&mut replacement);
    assert_eq!(
        waiters.clients.notification_slot_for_test(replacement_id),
        Some(failed_slot),
        "growing the reactor table must not masquerade as slot reclamation"
    );
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    reactor.close().unwrap();
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    fixture.reopen_once();
}

#[cfg(feature = "replication")]
#[test]
fn abandoned_receiver_returns_task_through_poison_without_clearing_poison() {
    let waiters = Waiters::default();
    let executor = &waiters.scripts.executor;
    let (sender, receiver) = mpsc::sync_channel(1);
    assert!(executor.sender.set(sender).is_ok());
    let (wake, mut notification) = Wake::pair_for_test().unwrap();
    let completed = Arc::<Completions>::default();
    let (connection, mut peer) = super::tests::connection();
    assert!(executor.claim());
    dispatch_existing(
        executor,
        &waiters.clients,
        connection,
        Some(Permit::acquire(&waiters).unwrap()),
        11,
        completed.clone(),
        wake.clone(),
    )
    .unwrap();
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = completed.0.lock().unwrap();
            panic!("intentional completion bookkeeping poison");
        })
        .is_err()
    );
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = wake.slots_lock_for_test().lock().unwrap();
            panic!("intentional wake bookkeeping poison");
        })
        .is_err()
    );
    // This Drop is outside an unwind. A regression fails this bounded control
    // without relying on a second panic during Source unwinding.
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(receiver))).is_ok());
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    eprintln!(
        "LUA_TASK_OWNER_PHASE case=abandoned-receiver accepted=true receiver_dropped=true socket_released=true permit_released=true"
    );
    assert!(
        !executor.busy.load(Ordering::Acquire),
        "LUA_TASK_OWNER_COUNTEREXAMPLE abandoned-receiver-claim-not-returned"
    );
    assert!(completed.0.is_poisoned());
    assert!(wake.slots_lock_for_test().is_poisoned());
    assert!(std::panic::catch_unwind(|| completed.take()).is_err());
    let mut completions = completed.0.lock().unwrap_or_else(|p| p.into_inner());
    assert_eq!(completions.len(), 1);
    completions.clear();
    drop(completions);
    let ready = wake
        .slots_lock_for_test()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    assert!(ready.contains(&11));
    drop(ready);
    assert_eq!(notification.read(&mut [0]).unwrap(), 1);
}

struct CurrentJoinWait {
    slot: Arc<std::sync::atomic::AtomicUsize>,
    ready_taken: bool,
    parked: mpsc::Sender<()>,
}

thread_local! {
    static CURRENT_JOIN_WAIT: RefCell<Option<CurrentJoinWait>> = const { RefCell::new(None) };
}

pub(crate) fn current_join_ready_slot(slot: usize) {
    CURRENT_JOIN_WAIT.with(|observer| {
        if let Some(observer) = observer.borrow_mut().as_mut()
            && observer.slot.load(Ordering::Acquire) == slot
        {
            observer.ready_taken = true;
        }
    });
}

pub(crate) fn current_join_worker_wait_pending() {
    CURRENT_JOIN_WAIT.with(|observer| {
        let mut observer = observer.borrow_mut();
        if observer
            .as_ref()
            .is_some_and(|observer| observer.ready_taken)
        {
            let observer = observer.take().unwrap();
            let _ = observer.parked.send(());
        }
    });
}

// Current-head join control: slot-only cancellation must also resume a peer
// that was already waiting for this worker, not only a later ordinary PING.
#[test]
fn source_cancellation_wakes_an_already_waiting_lua_peer() {
    let mut fixture = Fixture::new();
    let waiters = fixture.waiters.clone();
    let db = Arc::new(crate::Memory::default());
    let (sender, receiver) = mpsc::channel();
    let (wake, source) = crate::admission::wake_pair().unwrap();
    source.set_nonblocking(true).unwrap();
    let (initialized, ready) = mpsc::channel();
    let (accepted, accepted_task) = mpsc::channel();
    let (parked, initial_wake_consumed) = mpsc::channel();
    let observed_slot = Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX));
    let reactor_slot = observed_slot.clone();
    let shared = waiters.clone();
    let startup = fixture.source.as_ref().unwrap().clone();
    let worker = thread::spawn(move || {
        CURRENT_JOIN_WAIT.with(|observer| {
            assert!(
                observer
                    .replace(Some(CurrentJoinWait {
                        slot: reactor_slot,
                        ready_taken: false,
                        parked,
                    }))
                    .is_none()
            );
        });
        ACCEPTED.with(|observer| *observer.borrow_mut() = Some(accepted));
        run_reactor(
            crate::admission::Source::Assigned(source, receiver),
            &*db,
            &shared,
            startup,
            initialized,
        )
    });
    let mut reactor = Reactor {
        sender: Some(sender),
        wake: Some(wake),
        worker: Some(worker),
    };
    // Declare after Reactor: assertion unwinding closes this gate before any
    // reactor/native join. The normal path explicitly sends the failure event.
    let source_release = fixture.fail.take().unwrap();
    ready.recv_timeout(GUARD).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = reactor.admit(&listener, &waiters);
    let mut failed = reactor.admit(&listener, &waiters);
    let mut waiting = reactor.admit(&listener, &waiters);
    let waiting_id = client_id(&mut waiting);
    observed_slot.store(
        waiters
            .clients
            .notification_slot_for_test(waiting_id)
            .unwrap(),
        Ordering::Release,
    );
    failed.write_all(EVAL).unwrap();
    accepted_task.recv_timeout(GUARD).unwrap();
    let lua = fixture.accepted_source();
    waiting.write_all(EVAL).unwrap();
    // First consume this peer's registration self-wake and observe the real
    // Worker wait remain blocked. A pending initial wake cannot mask a missing
    // cancellation wake after Source failure.
    initial_wake_consumed
        .recv_timeout(GUARD)
        .expect("infrastructure watchdog: initial worker self-wake was not consumed");
    assert_eq!(waiters.clients.waiting_for_test(waiting_id), Some(true));
    assert_eq!(waiters.clients.active.load(Ordering::Acquire), 3);
    assert!(waiters.scripts.executor.busy.load(Ordering::Acquire));
    source_release.send(()).unwrap();
    drop(source_release);
    fixture.join_failure(lua);
    assert_eq!(failed.read(&mut [0]).unwrap(), 0);
    // Completion consumption must wake this already registered waiter. Its
    // later dispatch observes the disconnected worker and retires only itself.
    assert_eq!(waiting.read(&mut [0]).unwrap(), 0);
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    assert_eq!(waiters.clients.active.load(Ordering::Acquire), 1);
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
    assert!(matches!(
        fixture.entered.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    reactor.close().unwrap();
    assert_eq!(waiters.clients.active.load(Ordering::Acquire), 0);
    fixture.reopen_once();
    eprintln!(
        "LUA_CURRENT_SOURCE_CANCEL accepted=true queued_peer_waiting=true initial_wake_consumed=true both_sockets_closed=true ordinary_peer=true real_join=true first_native_reopen=true"
    );
}
