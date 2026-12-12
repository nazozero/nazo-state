//! Real Native/TCP handoffs plus deterministic cold-owner retirement schedules.
use super::*;
use crate::engine::{Engine, Memory, Persisted, PersistedView};
use std::{
    cell::RefCell,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{Barrier, mpsc},
    thread::{self, ThreadId},
    time::{SystemTime, UNIX_EPOCH},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const STILL_RUNNING: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);
impl Gate {
    fn wait_open(&self) -> bool {
        let (open, _) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap(), TIMEOUT, |open| !*open)
            .unwrap();
        *open
    }
    fn wait(&self) {
        assert!(self.wait_open(), "worker checkpoint was not released");
    }
    fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
}
struct Release(Arc<Gate>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.open();
    }
}
fn gate() -> (Arc<Gate>, Release) {
    let gate = Arc::<Gate>::default();
    (gate.clone(), Release(gate))
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "nazo-failover-owner-{}-{nonce}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn source(&self) -> PathBuf {
        self.0.join("native")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct TlsExit {
    entered: mpsc::Sender<()>,
    finished: mpsc::Sender<bool>,
    release: Arc<Gate>,
}
impl Drop for TlsExit {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        let _ = self.finished.send(self.release.wait_open());
    }
}
thread_local! {
    static EXIT: RefCell<Option<TlsExit>> = const { RefCell::new(None) };
}

struct NativeSource {
    inner: Persisted<true>,
    before: Mutex<Option<Arc<Gate>>>,
    after: Mutex<Option<Arc<Gate>>>,
    tls: Mutex<Option<TlsExit>>,
    entered: mpsc::Sender<ThreadId>,
    returned: mpsc::Sender<ThreadId>,
}
impl EngineSource for NativeSource {
    type View<'a>
        = PersistedView<'a, true>
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        if thread::current().name() != Some("nazo-failover") {
            return self.inner.with_engine(run);
        }
        if let Some(exit) = self.tls.lock().unwrap().take() {
            EXIT.with_borrow_mut(|slot| *slot = Some(exit));
        }
        self.entered.send(thread::current().id()).unwrap();
        let before = self.before.lock().unwrap().take();
        if let Some(gate) = before {
            gate.wait();
        }
        let result = self.inner.with_engine(run);
        self.returned.send(thread::current().id()).unwrap();
        let after = self.after.lock().unwrap().take();
        if let Some(gate) = after {
            gate.wait();
        }
        result
    }
}
fn source(
    directory: &Directory,
) -> (
    Arc<NativeSource>,
    mpsc::Receiver<ThreadId>,
    mpsc::Receiver<ThreadId>,
) {
    let (entered, entering) = mpsc::channel();
    let (returned, returning) = mpsc::channel();
    (
        Arc::new(NativeSource {
            inner: Persisted::open(directory.source(), 1, false).unwrap(),
            before: Mutex::default(),
            after: Mutex::default(),
            tls: Mutex::default(),
            entered,
            returned,
        }),
        entering,
        returning,
    )
}
fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "owner did not reach checkpoint");
        thread::yield_now();
    }
}
fn command(shared: &Waiters, words: &[&[u8]]) -> (io::Result<()>, Vec<u8>) {
    let mut bytes = Vec::new();
    let spans = words
        .iter()
        .map(|word| {
            let start = bytes.len();
            bytes.extend_from_slice(word);
            (start, bytes.len())
        })
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    let result = shared
        .failover
        .command(shared, Args::from_spans(&bytes, &spans), &mut out);
    (result, out)
}
fn start(shared: &Waiters) -> Arc<Attempt> {
    let (result, out) = command(shared, &[b"FAILOVER"]);
    result.unwrap();
    assert_eq!(out, resp::OK);
    shared
        .failover
        .active
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .clone()
}
fn abort(shared: &Waiters) {
    let (result, out) = command(shared, &[b"FAILOVER", b"ABORT"]);
    result.unwrap();
    assert_eq!(out, resp::OK);
}

struct Replica {
    socket: BufReader<TcpStream>,
    primary: Arc<crate::replication::primary::Primary>,
    offset: i64,
}
impl Replica {
    fn new(db: &impl EngineSource, shared: &Waiters) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let remote = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        remote.set_read_timeout(Some(TIMEOUT)).unwrap();
        remote.set_write_timeout(Some(TIMEOUT)).unwrap();
        let (local, _) = listener.accept().unwrap();
        db.with_engine(|db| {
            shared.primary.enable(db).unwrap();
            Engine::put(
                db,
                b"handoff-tail",
                &nazo_state::native::encode_string(b"committed"),
                None,
            )
            .unwrap();
            shared
                .primary
                .attach(
                    db,
                    &local,
                    1,
                    Args::from_spans(b"PSYNC?-1", &[(0, 5), (5, 6), (6, 8)]),
                    crate::replication::primary::Options::default(),
                    None,
                    crate::client::Record::new(9001),
                )
                .unwrap();
        });
        let mut socket = BufReader::new(remote);
        let mut line = String::new();
        socket.read_line(&mut line).unwrap();
        assert!(line.starts_with("+FULLRESYNC "));
        let offset = line
            .split_whitespace()
            .nth(2)
            .unwrap()
            .parse::<i64>()
            .unwrap();
        assert!(offset > 0, "the real replica must lag the Native cursor");
        line.clear();
        socket.read_line(&mut line).unwrap();
        let size = line
            .trim()
            .strip_prefix('$')
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(size < 1 << 20);
        let mut snapshot = vec![0; size];
        socket.read_exact(&mut snapshot).unwrap();
        assert!(snapshot.starts_with(b"REDIS"));
        until(|| {
            shared
                .primary
                .failover_replicas()
                .iter()
                .any(|(_, ack)| *ack == Some(0))
        });
        Self {
            socket,
            primary: shared.primary.clone(),
            offset,
        }
    }
    fn getack(&mut self) {
        let mut expected = Vec::new();
        resp::command(&mut expected, &[b"REPLCONF", b"GETACK", b"*"]);
        let mut observed = vec![0; expected.len()];
        self.socket.read_exact(&mut observed).unwrap();
        assert_eq!(
            observed, expected,
            "real waiting handoff did not request ACK"
        );
    }
    fn acknowledge(&mut self, offset: i64) {
        let mut bytes = Vec::new();
        resp::command(
            &mut bytes,
            &[b"REPLCONF", b"ACK", offset.to_string().as_bytes()],
        );
        self.socket.get_mut().write_all(&bytes).unwrap();
        until(|| self.primary.acked(offset) == 1);
    }
}
impl Drop for Replica {
    fn drop(&mut self) {
        let _ = self.socket.get_ref().shutdown(Shutdown::Both);
        let deadline = Instant::now() + TIMEOUT;
        while !self.primary.failover_replicas().is_empty() && Instant::now() < deadline {
            thread::park_timeout(Duration::from_millis(1));
        }
        self.primary.disconnect_replicas();
    }
}

#[test]
fn unused_queries_abort_and_stop_leave_the_owner_uninitialized() {
    let shared = Arc::<Waiters>::default();
    let db = Arc::new(Memory::new(1));
    bind(&db, &shared).unwrap();
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&shared), 1);
    assert!(!shared.failover.active());
    assert_eq!(shared.failover.state(), "no-failover");
    let (result, out) = command(&shared, &[b"FAILOVER", b"ABORT"]);
    result.unwrap();
    assert_eq!(out, b"-ERR No failover in progress.\r\n");
    for _ in 0..3 {
        shared.failover.request_stop();
        shared.failover.join().unwrap();
        assert!(shared.failover.owner.get().is_none());
    }
    let (late, out) = command(&shared, &[b"FAILOVER"]);
    assert_eq!(late.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(out.is_empty());
    assert!(shared.failover.owner.get().is_none());
}

#[test]
fn stop_before_publication_prevents_a_valid_late_command_from_spawning() {
    let directory = Directory::new();
    let (db, entered, _returned) = source(&directory);
    let weak = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    let _replica = Replica::new(&*db, &shared);
    bind(&db, &shared).unwrap();
    let (release, _cleanup) = gate();
    let checkpoint = release.clone();
    let (created, creating) = mpsc::channel();
    *shared.failover.before_publish.lock().unwrap() = Some(Box::new(move || {
        created.send(()).unwrap();
        checkpoint.wait();
    }));
    let caller = {
        let shared = shared.clone();
        thread::spawn(move || command(&shared, &[b"FAILOVER"]))
    };
    creating.recv_timeout(TIMEOUT).unwrap();
    assert!(shared.failover.owner.get().is_some());
    assert_eq!(
        shared.failover.publication.load(Ordering::Acquire),
        OWNER_IDLE
    );
    shared.failover.request_stop();
    shared.failover.join().unwrap();
    drop(db);
    assert!(weak.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    release.open();
    let (result, out) = caller.join().unwrap();
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(out.is_empty() && entered.try_recv().is_err());
    let state = shared.failover.owner.get().unwrap().recover();
    assert!(state.worker.is_none() && state.pending.is_none());
    assert_eq!(shared.failover.generation.load(Ordering::Relaxed), 0);
}

#[test]
fn real_waiting_stop_and_concurrent_join_wait_for_native_lease_and_tls() {
    let directory = Directory::new();
    let (db, entered, returned) = source(&directory);
    let weak = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    let mut replica = Replica::new(&*db, &shared);
    let (body_release, _body_cleanup) = gate();
    *db.after.lock().unwrap() = Some(body_release.clone());
    let (tls_release, _tls_cleanup) = gate();
    let (tls_entered, tls_entering) = mpsc::channel();
    let (tls_finished, tls_finishing) = mpsc::channel();
    *db.tls.lock().unwrap() = Some(TlsExit {
        entered: tls_entered,
        finished: tls_finished,
        release: tls_release.clone(),
    });
    bind(&db, &shared).unwrap();
    let attempt = start(&shared);
    entered.recv_timeout(TIMEOUT).unwrap();
    replica.getack();
    assert_eq!(attempt.phase.load(Ordering::Acquire), WAITING);
    assert_eq!(shared.failover.state(), "waiting-for-sync");
    shared.failover.request_stop();
    returned.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(attempt.phase.load(Ordering::Acquire), CANCELLED);
    assert!(!shared.clients.pause_active());
    assert!(!shared.follower.active());
    drop(db);
    assert!(weak.upgrade().is_some());
    assert!(Persisted::<true>::open(directory.source(), 1, false).is_err());
    let barrier = Arc::new(Barrier::new(3));
    let (done, completions) = mpsc::channel();
    let joiners = (0..2)
        .map(|_| {
            let failover = shared.failover.clone();
            let barrier = barrier.clone();
            let done = done.clone();
            thread::spawn(move || {
                barrier.wait();
                done.send(failover.join()).unwrap();
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    assert!(matches!(
        completions.recv_timeout(STILL_RUNNING),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    body_release.open();
    tls_entering.recv_timeout(TIMEOUT).unwrap();
    assert!(matches!(
        completions.recv_timeout(STILL_RUNNING),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    tls_release.open();
    assert!(tls_finishing.recv_timeout(TIMEOUT).unwrap());
    for _ in 0..2 {
        completions.recv_timeout(TIMEOUT).unwrap().unwrap();
    }
    for joiner in joiners {
        joiner.join().unwrap();
    }
    assert!(weak.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    let (late, _) = command(&shared, &[b"FAILOVER"]);
    assert_eq!(late.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(!shared.failover.active());
}

#[test]
fn real_abort_retries_keep_one_worker_and_one_replaceable_pending_generation() {
    for cancel_pending in [false, true] {
        let directory = Directory::new();
        let (db, entered, returned) = source(&directory);
        let weak = Arc::downgrade(&db);
        let shared = Arc::<Waiters>::default();
        let mut replica = Replica::new(&*db, &shared);
        let (release, _cleanup) = gate();
        *db.after.lock().unwrap() = Some(release.clone());
        bind(&db, &shared).unwrap();
        let first = start(&shared);
        let worker = entered.recv_timeout(TIMEOUT).unwrap();
        replica.getack();
        abort(&shared);
        returned.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(first.phase.load(Ordering::Acquire), CANCELLED);
        let retired = Arc::downgrade(&first);
        drop(first);
        let mut last = start(&shared);
        for _ in 0..8 {
            abort(&shared);
            let replaced = Arc::downgrade(&last);
            drop(last);
            last = start(&shared);
            assert!(
                replaced.upgrade().is_none(),
                "cancelled mailbox entries accumulated"
            );
            let state = shared.failover.owner.get().unwrap().lock();
            assert!(Arc::ptr_eq(state.pending.as_ref().unwrap(), &last));
            assert_eq!(state.worker.as_ref().unwrap().thread.id(), worker);
        }
        assert!(
            entered.try_recv().is_err(),
            "successor overlapped the retired execution"
        );
        if cancel_pending {
            shared.failover.request_stop();
        }
        release.open();
        assert_eq!(entered.recv_timeout(TIMEOUT).unwrap(), worker);
        if !cancel_pending {
            replica.getack();
            assert_eq!(last.phase.load(Ordering::Acquire), WAITING);
            abort(&shared);
        }
        returned.recv_timeout(TIMEOUT).unwrap();
        until(|| Arc::strong_count(&db) == 1 && Arc::strong_count(&shared) == 1);
        assert!(retired.upgrade().is_none());
        assert_eq!(last.phase.load(Ordering::Acquire), CANCELLED);
        assert!(!shared.clients.pause_active());
        assert!(!shared.follower.active());
        drop(db);
        assert!(weak.upgrade().is_none(), "idle worker retained the source");
        shared.failover.join().unwrap();
        drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    }
}

#[test]
fn real_timeout_and_transport_failure_leave_the_worker_reusable() {
    for timeout in [true, false] {
        let directory = Directory::new();
        let (db, entered, returned) = source(&directory);
        let shared = Arc::<Waiters>::default();
        let mut replica = Replica::new(&*db, &shared);
        bind(&db, &shared).unwrap();
        let mut worker = None;
        for _ in 0..3 {
            if !timeout {
                replica.acknowledge(replica.offset);
            }
            let (release, _cleanup) = gate();
            *db.before.lock().unwrap() = Some(release.clone());
            let words: &[&[u8]] = if timeout {
                &[b"FAILOVER", b"TIMEOUT", b"1"]
            } else {
                &[b"FAILOVER"]
            };
            let (result, out) = command(&shared, words);
            result.unwrap();
            assert_eq!(out, resp::OK);
            let current = entered.recv_timeout(TIMEOUT).unwrap();
            assert_eq!(*worker.get_or_insert(current), current);
            let attempt = shared
                .failover
                .active
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .clone();
            release.open();
            replica.getack();
            returned.recv_timeout(TIMEOUT).unwrap();
            assert_eq!(
                attempt.phase.load(Ordering::Acquire),
                if timeout { WAITING } else { SWITCHING }
            );
            replica.offset = shared.primary.offset();
            until(|| Arc::strong_count(&db) == 1 && Arc::strong_count(&shared) == 1);
            assert!(!shared.failover.active());
            assert!(!shared.clients.pause_active());
            assert!(!shared.follower.active());
            assert_eq!(
                shared.failover.publication.load(Ordering::Acquire),
                OWNER_PUBLISHED
            );
        }
        shared.failover.join().unwrap();
    }
}

#[test]
fn another_join_finishes_a_stopper_paused_after_permanent_publication() {
    let directory = Directory::new();
    let (db, entered, _returned) = source(&directory);
    let weak = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    let mut replica = Replica::new(&*db, &shared);
    bind(&db, &shared).unwrap();
    let attempt = start(&shared);
    entered.recv_timeout(TIMEOUT).unwrap();
    replica.getack();
    let (release, _cleanup) = gate();
    let checkpoint = release.clone();
    let (closed, closing) = mpsc::channel();
    *shared.failover.after_close.lock().unwrap() = Some(Box::new(move || {
        closed.send(()).unwrap();
        checkpoint.wait();
    }));
    let stopper = {
        let failover = shared.failover.clone();
        thread::spawn(move || failover.request_stop())
    };
    closing.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        shared.failover.publication.load(Ordering::Acquire),
        OWNER_CLOSED
    );
    assert!(!shared.failover.owner.get().unwrap().lock().closed);
    drop(db);
    shared.failover.join().unwrap();
    assert_eq!(attempt.phase.load(Ordering::Acquire), CANCELLED);
    assert!(weak.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    release.open();
    stopper.join().unwrap();
    shared.failover.join().unwrap();
}

#[test]
fn self_join_preserves_another_callers_actual_join_responsibility() {
    let shared = Arc::<Waiters>::default();
    let db = Memory::new(1);
    let _replica = Replica::new(&db, &shared);
    let weak = Arc::downgrade(&shared.failover);
    let (release, _cleanup) = gate();
    let checkpoint = release.clone();
    let (entered, entering) = mpsc::channel();
    let (self_result, self_completion) = mpsc::channel();
    assert!(
        shared
            .failover
            .execute
            .set(Arc::new(move |_| {
                let failover = weak.upgrade().unwrap();
                entered.send(()).unwrap();
                checkpoint.wait();
                self_result.send(failover.join()).unwrap();
            }))
            .is_ok()
    );
    let _attempt = start(&shared);
    entering.recv_timeout(TIMEOUT).unwrap();
    let (joined, joining) = mpsc::channel();
    let joiner = {
        let failover = shared.failover.clone();
        thread::spawn(move || joined.send(failover.join()).unwrap())
    };
    until(|| shared.failover.owner.get().unwrap().recover().joining);
    release.open();
    assert_eq!(
        self_completion
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "failover worker cannot join itself"
    );
    joining.recv_timeout(TIMEOUT).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(
        shared
            .failover
            .owner
            .get()
            .unwrap()
            .recover()
            .worker
            .is_none()
    );
    shared.failover.join().unwrap();
}

#[test]
fn poisoned_owner_retains_the_handle_native_lease_and_sticky_join_failure() {
    let directory = Directory::new();
    let (db, _, _) = source(&directory);
    let backend = Arc::downgrade(&db);
    let held = backend.clone();
    let shared = Arc::<Waiters>::default();
    let _replica = Replica::new(&*db, &shared);
    let weak = Arc::downgrade(&shared.failover);
    let (release, _cleanup) = gate();
    let checkpoint = release.clone();
    let (entered, entering) = mpsc::channel();
    assert!(
        shared
            .failover
            .execute
            .set(Arc::new(move |_| {
                let _source = held.upgrade().unwrap();
                let failover = weak.upgrade().unwrap();
                let _state = failover.owner.get().unwrap().state.lock().unwrap();
                entered.send(()).unwrap();
                checkpoint.wait();
                panic!("poison failover cold owner");
            }))
            .is_ok()
    );
    let _attempt = start(&shared);
    entering.recv_timeout(TIMEOUT).unwrap();
    drop(db);
    assert!(Persisted::<true>::open(directory.source(), 1, false).is_err());
    release.open();
    assert!(shared.failover.join().is_err());
    assert!(shared.failover.owner.get().unwrap().state.is_poisoned());
    assert!(
        shared
            .failover
            .owner
            .get()
            .unwrap()
            .recover()
            .worker
            .is_none()
    );
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    shared.failover.request_stop();
    assert!(shared.failover.join().is_err());
}

#[test]
fn panic_payload_destructor_observes_joined_native_and_published_failure() {
    struct Payload {
        entered: mpsc::Sender<()>,
        release: Arc<Gate>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            self.release.wait();
            panic!("controlled failover panic payload destructor");
        }
    }
    let directory = Directory::new();
    let (db, _entered, _returned) = source(&directory);
    let backend = Arc::downgrade(&db);
    let held = backend.clone();
    let shared = Arc::<Waiters>::default();
    let _replica = Replica::new(&*db, &shared);
    let (release, _cleanup) = gate();
    let checkpoint = release.clone();
    let (entered, entering) = mpsc::channel();
    let (owned, owning) = mpsc::channel();
    assert!(
        shared
            .failover
            .execute
            .set(Arc::new(move |_| {
                let _source = held.upgrade().unwrap();
                owned.send(()).unwrap();
                std::panic::panic_any(Payload {
                    entered: entered.clone(),
                    release: checkpoint.clone(),
                });
            }))
            .is_ok()
    );
    let _attempt = start(&shared);
    owning.recv_timeout(TIMEOUT).unwrap();
    drop(db);
    let (done, finished) = mpsc::channel();
    let failover = shared.failover.clone();
    let joiner = thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| failover.join()));
        let _ = done.send(result.is_err());
    });
    entering.recv_timeout(TIMEOUT).unwrap();
    {
        let state = shared.failover.owner.get().unwrap().recover();
        assert!(!state.joining && state.worker.is_none() && state.join_failed);
    }
    assert!(shared.failover.active.lock().unwrap().is_none());
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    // The first caller is still inside the user payload destructor. The actual
    // worker has exited, so another caller must already receive its sticky Err.
    assert!(shared.failover.join().is_err());
    release.open();
    assert!(finished.recv_timeout(TIMEOUT).unwrap());
    joiner.join().unwrap();
    assert!(shared.failover.join().is_err());
}
