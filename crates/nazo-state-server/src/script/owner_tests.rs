//! Deterministic scheduling of the real worker and reactor. Nothing here is
//! compiled into a non-test product; the probe never writes production state.
use super::*;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);
const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
const EVAL: &[u8] = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n";

thread_local! {
    static ACTIVE: RefCell<Option<Arc<Probe>>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Observation {
    Claim {
        attempt: usize,
        busy: bool,
    },
    WorkerBefore {
        task: usize,
        slot: usize,
    },
    Published {
        slot: usize,
        busy: bool,
    },
    Dispatched {
        slot: usize,
        pending: usize,
    },
    Taken {
        pending: usize,
        slots: Vec<usize>,
    },
    Consumed {
        slot: usize,
        pending: usize,
    },
    Drained {
        pending: usize,
        occupied: Vec<usize>,
        free: Vec<usize>,
    },
    GateFailed {
        gate: &'static str,
        reason: String,
    },
}

pub(crate) struct Probe {
    events: mpsc::Sender<Observation>,
    claims: AtomicUsize,
    tasks: AtomicUsize,
    first_worker: Mutex<mpsc::Receiver<()>>,
    second_claim: Mutex<mpsc::Receiver<()>>,
    second_dispatch: Mutex<mpsc::Receiver<()>>,
    failed: AtomicBool,
    worker_exited: mpsc::Sender<()>,
}

struct Registration;
impl Drop for Registration {
    fn drop(&mut self) {
        ACTIVE.with(|active| drop(active.borrow_mut().take()));
    }
}
fn register(probe: Arc<Probe>) -> Registration {
    ACTIVE.with(|active| assert!(active.borrow_mut().replace(probe).is_none()));
    Registration
}
pub(crate) fn active() -> Option<Arc<Probe>> {
    ACTIVE.with(|active| active.borrow().clone())
}
pub(crate) fn before_claim(busy: bool) {
    if let Some(probe) = active() {
        let attempt = probe.claims.fetch_add(1, Ordering::Relaxed) + 1;
        probe.record(Observation::Claim { attempt, busy });
        if attempt == 2 {
            probe.gate("second-claim", &probe.second_claim);
        }
    }
}

pub(crate) struct WorkerLifetime<'a>(&'a Probe);
impl Drop for WorkerLifetime<'_> {
    fn drop(&mut self) {
        let _ = self.0.worker_exited.send(());
    }
}
impl Probe {
    fn record(&self, event: Observation) {
        let _ = self.events.send(event);
    }
    fn gate(&self, name: &'static str, receiver: &Mutex<mpsc::Receiver<()>>) {
        // This private gate is outside every production queue/admission lock.
        // Dropping the fixture's sender releases it even during test unwinding.
        if let Err(error) = receiver
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recv_timeout(WAIT)
        {
            self.failed.store(true, Ordering::Release);
            self.record(Observation::GateFailed {
                gate: name,
                reason: error.to_string(),
            });
        }
    }
    pub(crate) fn worker_lifetime(&self) -> WorkerLifetime<'_> {
        WorkerLifetime(self)
    }
    pub(crate) fn worker_before(&self, slot: usize) {
        let task = self.tasks.fetch_add(1, Ordering::Relaxed) + 1;
        self.record(Observation::WorkerBefore { task, slot });
        if task == 1 {
            self.gate("first-worker", &self.first_worker);
        }
    }
    pub(crate) fn published(&self, slot: usize, busy: bool) {
        self.record(Observation::Published { slot, busy });
    }
    pub(crate) fn dispatched(&self, slot: usize, pending: usize) {
        self.record(Observation::Dispatched { slot, pending });
        if pending == 2 {
            self.gate("second-dispatch", &self.second_dispatch);
        }
    }
    pub(crate) fn taken(&self, pending: usize, completed: &[Finished]) {
        if !completed.is_empty() {
            self.record(Observation::Taken {
                pending,
                slots: completed.iter().map(|done| done.slot).collect(),
            });
        }
    }
    pub(crate) fn consumed(&self, slot: usize, pending: usize) {
        self.record(Observation::Consumed { slot, pending });
    }
    pub(crate) fn drained(
        &self,
        pending: usize,
        occupied: impl Iterator<Item = usize>,
        free: &[usize],
    ) {
        self.record(Observation::Drained {
            pending,
            occupied: occupied.collect(),
            free: free.to_vec(),
        });
    }
}

struct SignalOnDrop(mpsc::Sender<()>);
impl Drop for SignalOnDrop {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}
struct Fixture {
    db: Arc<crate::Memory>,
    waiters: Option<Arc<Waiters>>,
    listener: TcpListener,
    sender: Option<mpsc::Sender<(TcpStream, Permit)>>,
    wake: Option<crate::admission::WakeStream>,
    reactor: Option<JoinHandle<io::Result<()>>>,
    reactor_done: mpsc::Receiver<()>,
    worker_done: mpsc::Receiver<()>,
    worker_installed: bool,
    gates: [Option<mpsc::Sender<()>>; 3],
    events: mpsc::Receiver<Observation>,
    trace: Vec<Observation>,
    probe: Arc<Probe>,
    closed: bool,
}
impl Fixture {
    fn new() -> Self {
        let (events, receiver) = mpsc::channel();
        let (first, first_worker) = mpsc::channel();
        let (second, second_claim) = mpsc::channel();
        let (drain, second_dispatch) = mpsc::channel();
        let (worker_exited, worker_done) = mpsc::channel();
        let (exited, reactor_done) = mpsc::channel();
        let probe = Arc::new(Probe {
            events,
            claims: AtomicUsize::new(0),
            tasks: AtomicUsize::new(0),
            first_worker: Mutex::new(first_worker),
            second_claim: Mutex::new(second_claim),
            second_dispatch: Mutex::new(second_dispatch),
            failed: AtomicBool::new(false),
            worker_exited,
        });
        let (sender, receiver_source) = mpsc::channel();
        let (wake, source) = crate::admission::wake_pair().unwrap();
        wake.set_write_timeout(Some(WAIT)).unwrap();
        source.set_nonblocking(true).unwrap();
        let mut fixture = Self {
            db: Arc::new(crate::Memory::default()),
            waiters: Some(Arc::new(Waiters::default())),
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
            sender: Some(sender),
            wake: Some(wake),
            reactor: None,
            reactor_done,
            worker_done,
            worker_installed: false,
            gates: [Some(first), Some(second), Some(drain)],
            events: receiver,
            trace: Vec::new(),
            probe,
            closed: false,
        };
        {
            let _registration = register(fixture.probe.clone());
            install(fixture.db.clone(), fixture.waiters.as_ref().unwrap()).unwrap();
            fixture.worker_installed = true;
        }
        let backend = fixture.db.clone();
        let shared = fixture.waiters.as_ref().unwrap().clone();
        let probe = fixture.probe.clone();
        let (initialized, ready) = mpsc::channel();
        fixture.reactor = Some(
            std::thread::Builder::new()
                .name("completion-owner-oracle".into())
                .spawn(move || {
                    let _exited = SignalOnDrop(exited);
                    let _registration = register(probe);
                    crate::reactor::run(
                        crate::admission::Source::Assigned(source, receiver_source),
                        &*backend,
                        &shared.channels,
                        &shared,
                        2,
                        false,
                        || initialized.send(()).map_err(io::Error::other),
                    )
                })
                .unwrap(),
        );
        ready.recv_timeout(WAIT).unwrap();
        fixture
    }
    fn admit(&mut self) -> TcpStream {
        let reader = TcpStream::connect(self.listener.local_addr().unwrap()).unwrap();
        reader.set_read_timeout(Some(WAIT)).unwrap();
        reader.set_write_timeout(Some(WAIT)).unwrap();
        let socket = self.listener.accept().unwrap().0;
        let permit = Permit::acquire(self.waiters.as_ref().unwrap()).unwrap();
        self.sender
            .as_ref()
            .unwrap()
            .send((socket, permit))
            .unwrap();
        self.wake.as_mut().unwrap().write_all(&[1]).unwrap();
        reader
    }
    fn wait(&mut self, label: &str, condition: impl Fn(&[Observation]) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !condition(&self.trace) {
            let event = self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| panic!("{label}: {error}; trace={:?}", self.trace));
            self.trace.push(event);
            assert!(
                self.trace.len() <= 32,
                "unexpected extra observations: {:?}",
                self.trace
            );
            assert!(
                !self.probe.failed.load(Ordering::Acquire),
                "gate failure: {:?}",
                self.trace
            );
        }
    }
    fn release(&mut self, gate: usize) {
        self.gates[gate].take().unwrap().send(()).unwrap();
    }
    fn shutdown(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        // Cancellation comes first: no failed assertion can strand a worker or
        // owner on a test gate while teardown waits for the other participant.
        self.gates.iter_mut().for_each(|sender| {
            drop(sender.take());
        });
        drop(self.sender.take());
        drop(self.wake.take());
        let mut failures = Vec::new();
        if let Some(reactor) = self.reactor.take() {
            match self.reactor_done.recv_timeout(WAIT) {
                Ok(()) => match reactor.join() {
                    Ok(Ok(())) => {}
                    result => failures.push(format!("reactor result: {result:?}")),
                },
                Err(error) => failures.push(format!("reactor exit: {error}")),
            }
        }
        let weak = self.waiters.take().map(|waiters| Arc::downgrade(&waiters));
        if self.worker_installed
            && let Err(error) = self.worker_done.recv_timeout(WAIT)
        {
            failures.push(format!("worker exit: {error}"));
        }
        // The exit signal is sent by a scope guard before closure captures are
        // dropped. Observe their real release too; do not infer it from signal.
        let deadline = Instant::now() + WAIT;
        while failures.is_empty()
            && (Arc::strong_count(&self.db) != 1
                || weak.as_ref().is_some_and(|w| w.strong_count() != 0))
        {
            if Instant::now() >= deadline {
                failures.push("worker/reactor retained runtime owners".to_owned());
                break;
            }
            std::thread::yield_now();
        }
        self.trace.extend(self.events.try_iter());
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!("{}; trace={:?}", failures.join("; "), self.trace))
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            eprintln!("completion owner fixture cleanup: {error}");
        } else if std::thread::panicking() {
            eprintln!("completion owner fixture trace: {:?}", self.trace);
        }
    }
}
fn request(reader: &mut TcpStream, wire: &[u8], expected: &[u8]) {
    reader.write_all(wire).unwrap();
    let mut actual = vec![0; expected.len()];
    reader.read_exact(&mut actual).unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn pending_count_drains_two_real_completions_after_owner_gap() {
    let mut fixture = Fixture::new();
    let mut first = fixture.admit();
    let mut second = fixture.admit();
    request(&mut first, PING, b"+PONG\r\n");
    request(&mut second, PING, b"+PONG\r\n");
    first.write_all(EVAL).unwrap();
    fixture.wait("first real dispatch and blocked worker", |trace| {
        trace
            .iter()
            .any(|e| matches!(e, Observation::Dispatched { pending: 1, .. }))
            && trace
                .iter()
                .any(|e| matches!(e, Observation::WorkerBefore { task: 1, .. }))
    });
    let first_slot = fixture
        .trace
        .iter()
        .find_map(|e| match e {
            Observation::Dispatched { slot, pending: 1 } => Some(*slot),
            _ => None,
        })
        .unwrap();
    second.write_all(EVAL).unwrap();
    fixture.wait("second complete request reached actual claim", |trace| {
        trace.iter().any(|e| {
            matches!(
                e,
                Observation::Claim {
                    attempt: 2,
                    busy: true
                }
            )
        })
    });
    fixture.release(0);
    fixture.wait("first completion published and claim released", |trace| {
        trace.iter().any(
            |e| matches!(e, Observation::Published { slot, busy: false } if *slot == first_slot),
        )
    });
    fixture.release(1);
    fixture.wait("second real dispatch and completion published", |trace| {
        trace
            .iter()
            .any(|e| matches!(e, Observation::Dispatched { pending: 2, .. }))
            && trace
                .iter()
                .filter(|e| matches!(e, Observation::Published { busy: false, .. }))
                .count()
                == 2
    });
    let second_slot = fixture
        .trace
        .iter()
        .find_map(|e| match e {
            Observation::Dispatched { slot, pending: 2 } => Some(*slot),
            _ => None,
        })
        .unwrap();
    assert_ne!(first_slot, second_slot);
    let claims: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::Claim { attempt, busy } => Some((*attempt, *busy)),
            _ => None,
        })
        .collect();
    assert_eq!(claims, [(1, false), (2, true)]);
    let workers: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::WorkerBefore { task, slot } => Some((*task, *slot)),
            _ => None,
        })
        .collect();
    assert_eq!(workers, [(1, first_slot), (2, second_slot)]);
    let publications: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::Published { slot, busy } => Some((*slot, *busy)),
            _ => None,
        })
        .collect();
    assert_eq!(publications, [(first_slot, false), (second_slot, false)]);
    fixture.release(2);
    fixture.wait("actual two-item batch fully returned", |trace| {
        trace
            .iter()
            .any(|e| matches!(e, Observation::Drained { pending: 0, .. }))
    });
    let taken: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::Taken { pending, slots } => Some((*pending, slots.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(taken, [(2, vec![first_slot, second_slot])]);
    let consumed: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::Consumed { slot, pending } => Some((*slot, *pending)),
            _ => None,
        })
        .collect();
    assert_eq!(consumed, [(first_slot, 1), (second_slot, 0)]);
    let mut expected_slots = vec![first_slot, second_slot];
    expected_slots.sort_unstable();
    let drained: Vec<_> = fixture
        .trace
        .iter()
        .filter_map(|e| match e {
            Observation::Drained {
                pending,
                occupied,
                free,
            } => Some((*pending, occupied.clone(), free.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(drained, [(0, expected_slots, Vec::new())]);
    assert_eq!(fixture.trace.len(), 12, "{:?}", fixture.trace);
    assert!(!fixture.probe.failed.load(Ordering::Acquire));
    for peer in [&mut first, &mut second] {
        let mut reply = [0; 5];
        peer.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b":13\r\n");
        request(peer, PING, b"+PONG\r\n");
    }
    request(
        &mut first,
        b"*3\r\n$3\r\nSET\r\n$5\r\nalive\r\n$3\r\nyes\r\n",
        b"+OK\r\n",
    );
    request(
        &mut second,
        b"*2\r\n$3\r\nGET\r\n$5\r\nalive\r\n",
        b"$3\r\nyes\r\n",
    );
    assert_eq!(
        fixture
            .waiters
            .as_ref()
            .unwrap()
            .clients
            .active
            .load(Ordering::Relaxed),
        2
    );
    for peer in [&mut first, &mut second] {
        request(peer, b"*1\r\n$4\r\nQUIT\r\n", b"+OK\r\n");
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }
    let deadline = Instant::now() + WAIT;
    while fixture
        .waiters
        .as_ref()
        .unwrap()
        .clients
        .active
        .load(Ordering::Relaxed)
        != 0
    {
        assert!(
            Instant::now() < deadline,
            "admission permits were not returned"
        );
        std::thread::yield_now();
    }
    fixture.shutdown().unwrap();
    assert!(!fixture.probe.failed.load(Ordering::Acquire));
    assert_eq!(fixture.trace.len(), 12, "{:?}", fixture.trace);
    println!(
        "completion-owner-observation {}",
        serde_json::to_string(&fixture.trace).unwrap()
    );
}
