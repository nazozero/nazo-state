use super::tests::{admit_to_reactor, connection, request};
use super::*;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

thread_local! {
    static FAIL_NEXT_START: RefCell<Option<StartFailure>> = const { RefCell::new(None) };
}

#[cfg(target_os = "linux")]
thread_local! {
    static FAIL_NEXT_CAPTURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NEXT_AFFINITY_PROBE: RefCell<Option<Arc<AffinityProbe>>> = const { RefCell::new(None) };
    static ACTIVE_AFFINITY_PROBE: RefCell<Option<Arc<AffinityProbe>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "linux")]
#[derive(Default)]
pub(super) struct AffinityProbe {
    installed: AtomicUsize,
    attempted_sets: AtomicUsize,
}

#[cfg(target_os = "linux")]
pub(super) struct AffinityProbeGuard;

#[cfg(target_os = "linux")]
impl Drop for AffinityProbeGuard {
    fn drop(&mut self) {
        ACTIVE_AFFINITY_PROBE.with(|active| drop(active.borrow_mut().take()));
    }
}

#[cfg(target_os = "linux")]
pub(super) fn take_capture_failure() -> bool {
    FAIL_NEXT_CAPTURE.with(|next| next.replace(false))
}

#[cfg(target_os = "linux")]
pub(super) fn take_affinity_probe() -> Option<Arc<AffinityProbe>> {
    NEXT_AFFINITY_PROBE.with(|next| next.borrow_mut().take())
}

#[cfg(target_os = "linux")]
pub(super) fn install_affinity_probe(probe: Option<Arc<AffinityProbe>>) -> AffinityProbeGuard {
    if let Some(probe) = &probe {
        probe.installed.fetch_add(1, Ordering::Release);
    }
    ACTIVE_AFFINITY_PROBE.with(|active| assert!(active.replace(probe).is_none()));
    AffinityProbeGuard
}

#[cfg(target_os = "linux")]
pub(super) fn before_affinity_set() -> io::Result<()> {
    ACTIVE_AFFINITY_PROBE.with(|active| {
        if let Some(probe) = active.borrow().as_ref() {
            probe.attempted_sets.fetch_add(1, Ordering::Release);
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        } else {
            Ok(())
        }
    })
}

pub(super) struct StartFailure {
    exited: mpsc::Sender<(std::thread::ThreadId, bool)>,
}

impl Drop for StartFailure {
    fn drop(&mut self) {
        let current = std::thread::current();
        let _ = self
            .exited
            .send((current.id(), current.name() == Some("nazo-lua")));
    }
}

pub(super) fn take_start_failure() -> Option<StartFailure> {
    FAIL_NEXT_START.with(|next| next.borrow_mut().take())
}

#[derive(Default)]
struct Counts {
    entered: AtomicUsize,
    exited: AtomicUsize,
}

struct Source {
    store: crate::Memory,
    counts: Arc<Counts>,
}

struct ViewLifetime<'a>(&'a Counts);

impl Drop for ViewLifetime<'_> {
    fn drop(&mut self) {
        self.0.exited.fetch_add(1, Ordering::Release);
    }
}

impl EngineSource for Source {
    type View<'a>
        = crate::Memory
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let lifetime = (std::thread::current().name() == Some("nazo-lua")).then(|| {
            self.counts.entered.fetch_add(1, Ordering::Release);
            ViewLifetime(&self.counts)
        });
        let result = run(&self.store);
        drop(lifetime);
        result
    }
}

struct Reactor {
    sender: mpsc::Sender<(std::net::TcpStream, Permit)>,
    wake: crate::admission::WakeStream,
    thread: std::thread::JoinHandle<io::Result<()>>,
    tid: std::thread::ThreadId,
}

impl Reactor {
    fn start(source: &Arc<Source>, waiters: &Arc<Waiters>, failure: Option<StartFailure>) -> Self {
        Self::start_configured(source, waiters, move || {
            FAIL_NEXT_START.with(|next| assert!(next.replace(failure).is_none()));
        })
    }

    fn start_configured(
        source: &Arc<Source>,
        waiters: &Arc<Waiters>,
        configure: impl FnOnce() + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (wake, incoming) = crate::admission::wake_pair().unwrap();
        incoming.set_nonblocking(true).unwrap();
        let (initialized, ready) = mpsc::channel();
        let backend = source.clone();
        let shared = waiters.clone();
        let thread = std::thread::Builder::new()
            .name("startup-oracle-reactor".into())
            .spawn(move || {
                configure();
                backend.with_engine(|db| {
                    crate::reactor::run(
                        crate::admission::Source::Assigned(incoming, receiver),
                        db,
                        &shared.channels,
                        &shared,
                        2,
                        false,
                        || {
                            initialized
                                .send(std::thread::current().id())
                                .map_err(io::Error::other)
                        },
                    )
                })
            })
            .unwrap();
        let tid = ready.recv_timeout(Duration::from_secs(3)).unwrap();
        Self {
            sender,
            wake,
            thread,
            tid,
        }
    }

    fn stop(self) {
        drop(self.sender);
        drop(self.wake);
        self.thread.join().unwrap().unwrap();
    }
}

const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
const SET: &[u8] = b"*3\r\n$3\r\nSET\r\n$5\r\nalive\r\n$3\r\nyes\r\n";
const GET: &[u8] = b"*2\r\n$3\r\nGET\r\n$5\r\nalive\r\n";
const EVAL: &[u8] = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n";

#[test]
fn unused_worker_source_serves_ordinary_requests_and_drops_without_entering_a_view() {
    let counts = Arc::<Counts>::default();
    let source = Arc::new(Source {
        store: crate::Memory::default(),
        counts: counts.clone(),
    });
    let weak_source = Arc::downgrade(&source);
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    assert!(waiters.scripts.executor.configured());
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    let mut reactor = Reactor::start(&source, &waiters, None);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    for _ in 0..4 {
        request(&mut ordinary, SET, b"+OK\r\n");
        request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    }
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
    drop(ordinary);
    reactor.stop();
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(waiters);
    assert!(weak_waiters.upgrade().is_none());
    assert_eq!(Arc::strong_count(&source), 1);
    drop(source);
    assert!(weak_source.upgrade().is_none());
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
}

#[test]
fn first_start_failure_reaps_the_worker_and_allows_the_same_reactor_to_retry() {
    let counts = Arc::<Counts>::default();
    let source = Arc::new(Source {
        store: crate::Memory::default(),
        counts: counts.clone(),
    });
    let weak_source = Arc::downgrade(&source);
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    let (exited, failed_worker) = mpsc::channel();
    let mut reactor = Reactor::start(&source, &waiters, Some(StartFailure { exited }));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut ordinary, SET, b"+OK\r\n");
    let mut failed = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    failed.write_all(&[PING, PING, EVAL].concat()).unwrap();
    let mut prefix = [0; 14];
    failed.read_exact(&mut prefix).unwrap();
    assert_eq!(&prefix, b"+PONG\r\n+PONG\r\n");
    assert_eq!(failed.read(&mut [0]).unwrap(), 0);
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    let (failed_tid, named_worker) = failed_worker.try_recv().unwrap();
    assert!(named_worker);
    assert_ne!(failed_tid, reactor.tid);
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);

    let mut replacement = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut replacement, EVAL, b":13\r\n");
    request(&mut replacement, EVAL, b":13\r\n");
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
    drop(replacement);
    drop(failed);
    drop(ordinary);
    reactor.stop();
    // The reactor can exit before the worker drops its last Completions Arc.
    // Clearing busy precedes that Task tail, so wait for the permits as well.
    let deadline = Instant::now() + Duration::from_secs(3);
    while waiters.scripts.executor.busy.load(Ordering::Acquire)
        || waiters.clients.active.load(Ordering::Acquire) != 0
    {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(waiters);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&source) != 1 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.exited.load(Ordering::Acquire), 1);
    drop(source);
    assert!(weak_source.upgrade().is_none());
}

#[test]
fn terminal_shutdown_rejects_a_cold_handoff_without_entering_the_source() {
    let counts = Arc::<Counts>::default();
    let source = Arc::new(Source {
        store: crate::Memory::default(),
        counts: counts.clone(),
    });
    let weak_source = Arc::downgrade(&source);
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    crate::shutdown::bind(&source, &waiters).unwrap();
    let permit = Permit::acquire(&waiters).unwrap();
    let (peer, mut reader) = connection();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();

    let wire = b"*3\r\n$8\r\nSHUTDOWN\r\n$6\r\nNOSAVE\r\n$3\r\nNOW\r\n";
    let mut decoder = crate::resp::Decoder::default();
    assert!(matches!(
        decoder.parse(wire).unwrap(),
        Some(crate::resp::Frame::Command(n)) if n == wire.len()
    ));
    let mut out = Vec::new();
    let shutdown = waiters
        .shutdown
        .command(&waiters, decoder.command(wire), &mut out)
        .unwrap()
        .expect("shutdown lifecycle was bound");
    let deadline = Instant::now() + Duration::from_secs(3);
    while !waiters.shutdown.stopped() {
        match shutdown.poll(&mut out) {
            Ok(false) => (),
            Err(error) if error.kind() == io::ErrorKind::NotConnected => (),
            other => panic!("unexpected shutdown result: {other:?}; reply={out:?}"),
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(out.is_empty());
    let executor = &waiters.scripts.executor;
    assert!(executor.claim());
    let error = executor
        .dispatch(
            &waiters.clients,
            peer,
            Some(permit),
            2,
            completed.clone(),
            wake,
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    assert!(!executor.busy.load(Ordering::Acquire));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert!(completed.take().is_empty());
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    drop(delivery);
    drop(waiters);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&source) != 1 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
    drop(source);
    assert!(weak_source.upgrade().is_none());
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn capture_failure_keeps_runtime_bind_kv_lua_and_source_release_available() {
    let counts = Arc::<Counts>::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let probe = Arc::<AffinityProbe>::default();
    NEXT_AFFINITY_PROBE.with(|next| assert!(next.replace(Some(probe.clone())).is_none()));
    FAIL_NEXT_CAPTURE.with(|next| assert!(!next.replace(true)));
    // Inject only the initial observation failure. The actual runtime binding,
    // eager fallback thread, reactor, protocol and teardown remain real.
    let (source, waiters) = crate::runtime::bind(
        Source {
            store: crate::Memory::default(),
            counts: counts.clone(),
        },
        listener.local_addr().unwrap(),
        nazo_state::pubsub::PubSub::default(),
    )
    .unwrap();
    assert!(!FAIL_NEXT_CAPTURE.with(|next| next.get()));
    assert_eq!(probe.installed.load(Ordering::Acquire), 1);
    assert_eq!(probe.attempted_sets.load(Ordering::Acquire), 0);
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
    let weak_source = Arc::downgrade(&source);
    let weak_waiters = Arc::downgrade(&waiters);
    let mut reactor = Reactor::start(&source, &waiters, None);
    let mut ordinary = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut ordinary, SET, b"+OK\r\n");
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    let mut scripted = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut scripted, EVAL, b":13\r\n");
    request(&mut scripted, EVAL, b":13\r\n");
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    drop(scripted);
    drop(ordinary);
    reactor.stop();
    // The reactor can exit before the worker drops its last Completions Arc.
    // Clearing busy precedes that Task tail, so wait for the permits as well.
    let deadline = Instant::now() + Duration::from_secs(3);
    while waiters.scripts.executor.busy.load(Ordering::Acquire)
        || waiters.clients.active.load(Ordering::Acquire) != 0
    {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(waiters);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&source) != 1 || Arc::strong_count(&probe) != 1 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
    assert_eq!(counts.exited.load(Ordering::Acquire), 1);
    drop(source);
    assert!(weak_source.upgrade().is_none());
    assert_eq!(probe.attempted_sets.load(Ordering::Acquire), 0);
    eprintln!("lua affinity fallback oracle: injected capture failure; bind/KV/Lua/drop succeeded");
}

#[cfg(target_os = "linux")]
#[test]
fn already_inherited_mask_serves_first_lua_without_an_affinity_set_attempt() {
    let counts = Arc::<Counts>::default();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let (source, waiters) = crate::runtime::bind(
        Source {
            store: crate::Memory::default(),
            counts: counts.clone(),
        },
        listener.local_addr().unwrap(),
        nazo_state::pubsub::PubSub::default(),
    )
    .unwrap();
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    let weak_source = Arc::downgrade(&source);
    let weak_waiters = Arc::downgrade(&waiters);
    let probe = Arc::<AffinityProbe>::default();
    let worker_probe = probe.clone();
    // This new reactor inherits the binding thread's real mask, without any
    // pinning. Any attempted set by its eventual Lua worker would be rejected.
    let mut reactor = Reactor::start_configured(&source, &waiters, move || {
        NEXT_AFFINITY_PROBE.with(|next| assert!(next.replace(Some(worker_probe)).is_none()));
    });
    let mut ordinary = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut ordinary, SET, b"+OK\r\n");
    let mut scripted = admit_to_reactor(&listener, &reactor.sender, &mut reactor.wake, &waiters);
    request(&mut scripted, EVAL, b":13\r\n");
    request(&mut scripted, EVAL, b":13\r\n");
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    assert_eq!(probe.installed.load(Ordering::Acquire), 1);
    assert_eq!(probe.attempted_sets.load(Ordering::Acquire), 0);
    drop(scripted);
    drop(ordinary);
    reactor.stop();
    // The reactor can exit before the worker drops its last Completions Arc.
    // Clearing busy precedes that Task tail, so wait for the permits as well.
    let deadline = Instant::now() + Duration::from_secs(3);
    while waiters.scripts.executor.busy.load(Ordering::Acquire)
        || waiters.clients.active.load(Ordering::Acquire) != 0
    {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(waiters);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&source) != 1 || Arc::strong_count(&probe) != 1 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
    assert_eq!(counts.exited.load(Ordering::Acquire), 1);
    drop(source);
    assert!(weak_source.upgrade().is_none());
    assert_eq!(probe.attempted_sets.load(Ordering::Acquire), 0);
    assert_eq!(Arc::strong_count(&probe), 1);
    eprintln!(
        "lua affinity same-mask oracle: real first/warm Lua; injected set denial; attempts=0"
    );
}
