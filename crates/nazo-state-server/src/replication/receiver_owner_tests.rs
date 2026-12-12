//! Inherited terminal ownership controls, adapted to the private reaping owner.
//! Local fixtures reclaim manually; the inherited transport fixture also owns
//! and joins its shared cold reaper.
use super::*;
use crate::engine::Memory;
use std::{
    cell::RefCell,
    collections::VecDeque,
    net::TcpListener,
    sync::{Condvar, Weak, mpsc},
};

const GUARD: Duration = Duration::from_secs(10);
type Work = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn release(&self) {
        *self.open.lock().unwrap_or_else(|p| p.into_inner()) = true;
        self.changed.notify_all();
    }

    fn wait(&self) -> bool {
        let deadline = Instant::now() + GUARD;
        let mut open = self.open.lock().unwrap_or_else(|p| p.into_inner());
        while !*open {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            open = self
                .changed
                .wait_timeout(open, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
        true
    }
}

#[derive(Default)]
struct Exit {
    entered: Gate,
    release: Gate,
    finished: Gate,
    timed_out: AtomicBool,
}

struct AtExit {
    exit: Arc<Exit>,
    action: Option<Work>,
}

impl Drop for AtExit {
    fn drop(&mut self) {
        self.exit.entered.release();
        if !self.exit.release.wait() {
            self.exit.timed_out.store(true, Ordering::Release);
        }
        if let Some(action) = self.action.take() {
            action();
        }
        self.exit.finished.release();
    }
}

thread_local! {
    static EXIT: RefCell<Option<AtExit>> = const { RefCell::new(None) };
}

fn install_exit(exit: Arc<Exit>, action: Option<Work>) {
    EXIT.with(|slot| *slot.borrow_mut() = Some(AtExit { exit, action }));
}

fn until(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + GUARD;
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

fn target(index: u16) -> SocketAddr {
    ([127, 0, 0, 1], 11000 + index).into()
}

struct Owner {
    follower: Arc<Follower>,
    plans: Arc<Mutex<VecDeque<io::Result<Work>>>>,
    exits: Vec<Arc<Exit>>,
    body_gates: Vec<Arc<Gate>>,
    service: Option<Arc<Waiters>>,
    joiners: Vec<JoinHandle<()>>,
}

impl Owner {
    fn bound(follower: Arc<Follower>) -> Self {
        Self {
            follower,
            plans: Arc::default(),
            exits: Vec::new(),
            body_gates: Vec::new(),
            service: None,
            joiners: Vec::new(),
        }
    }

    fn new() -> Self {
        let owner = Self::bound(Arc::new(Follower::default()));
        let plans = owner.plans.clone();
        assert!(
            owner
                .follower
                .start
                .set(Box::new(move |_, _, receiver| {
                    receiver.use_manual_reaping();
                    let work = plans
                        .lock()
                        .unwrap()
                        .pop_front()
                        .expect("an explicit worker plan")?;
                    thread::Builder::new().spawn(receiver.wrap(work))
                }))
                .is_ok()
        );
        owner
    }

    fn enqueue(&mut self, work: impl FnOnce() + Send + 'static, action: Option<Work>) -> Arc<Exit> {
        let exit = Arc::new(Exit::default());
        self.exits.push(exit.clone());
        let witness = exit.clone();
        self.plans.lock().unwrap().push_back(Ok(Box::new(move || {
            install_exit(witness, action);
            work();
        })));
        exit
    }

    fn join_in_thread(&mut self) -> mpsc::Receiver<io::Result<()>> {
        let follower = self.follower.clone();
        let (send, receive) = mpsc::channel();
        self.joiners.push(thread::spawn(move || {
            let _ = send.send(follower.join_receivers());
        }));
        receive
    }

    fn finish(&mut self) -> io::Result<()> {
        // Release every controlled destructor before any cleanup join, also
        // when a fixture assertion or a guarded channel receive fails.
        for gate in &self.body_gates {
            gate.release();
        }
        for exit in &self.exits {
            exit.release.release();
        }
        self.follower.request_stop();
        let reaper = self.service.as_ref().map_or(Ok(()), |shared| {
            shared.reaper.request_stop();
            shared.reaper.join()
        });
        let result = self.follower.join_receivers();
        let mut joiner_panicked = false;
        for joiner in self.joiners.drain(..) {
            joiner_panicked |= joiner.join().is_err();
        }
        if joiner_panicked {
            return Err(io::Error::other("test terminal caller panicked"));
        }
        reaper.and(result)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[test]
fn all_generations_and_concurrent_terminal_callers_wait_for_tls() {
    let mut owner = Owner::new();
    for index in 0..3 {
        let exit = owner.enqueue(|| {}, None);
        if index != 0 {
            exit.release.release();
        }
        owner.follower.configure(Some(target(index))).unwrap();
        assert!(exit.entered.wait());
        if index != 0 {
            assert!(exit.finished.wait());
        }
    }
    // The intentionally blocked oldest TLS does not keep successor threads
    // alive. Their completed handles do remain in this HOLD registry.
    let retained = owner
        .follower
        .receivers
        .get()
        .unwrap()
        .state
        .lock()
        .unwrap()
        .receivers
        .len();
    let one = owner.join_in_thread();
    let two = owner.join_in_thread();
    let mut joining = false;
    let mut apply_free = false;
    let mut state_free = false;
    // A second terminal caller can still be in its short cancellation prefix
    // after the first takes the handle. Observe both working locks together
    // while TLS remains blocked, within the same guard as the join observation.
    let locks_free_while_joining = until(|| {
        joining |= owner
            .follower
            .receivers
            .get()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .receivers
            .first()
            .is_some_and(|receiver| receiver.handle.is_none());
        if !joining {
            return false;
        }
        apply_free = false;
        state_free = false;
        let Ok(apply) = owner.follower.apply.try_lock() else {
            return false;
        };
        apply_free = true;
        let Ok(state) = owner.follower.state.try_lock() else {
            return false;
        };
        state_free = true;
        drop(state);
        drop(apply);
        true
    });
    let late_same_target = owner.follower.configure(Some(target(2))).is_err();
    let late_promotion = owner.follower.configure(None).is_err();
    let one_waited = matches!(one.try_recv(), Err(mpsc::TryRecvError::Empty));
    let two_waited = matches!(two.try_recv(), Err(mpsc::TryRecvError::Empty));
    eprintln!(
        "receiver terminal observation: joining={joining}, apply_free={apply_free}, \
         state_free={state_free}, one_waited={one_waited}, two_waited={two_waited}, \
         locks_free_while_joining={locks_free_while_joining}"
    );
    let cleanup = owner.finish();
    let one = one.recv_timeout(GUARD);
    let two = two.recv_timeout(GUARD);
    cleanup.unwrap();
    one.unwrap().unwrap();
    two.unwrap().unwrap();
    assert_eq!(retained, 3);
    assert!(
        joining && apply_free && state_free && one_waited && two_waited && locks_free_while_joining,
        "joining={joining}, apply_free={apply_free}, state_free={state_free}, \
         one_waited={one_waited}, two_waited={two_waited}, \
         locks_free_while_joining={locks_free_while_joining}"
    );
    assert!(late_same_target && late_promotion);
    assert!(
        owner
            .follower
            .receivers
            .get()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .receivers
            .is_empty()
    );
    assert!(
        owner
            .exits
            .iter()
            .all(|exit| { exit.finished.wait() && !exit.timed_out.load(Ordering::Acquire) })
    );
    owner.follower.join_receivers().unwrap();
}

struct ReenterOnDrop {
    follower: Weak<Follower>,
    last_exited: Arc<AtomicBool>,
    observed: mpsc::Sender<(bool, io::ErrorKind)>,
}

impl Drop for ReenterOnDrop {
    fn drop(&mut self) {
        let result = self
            .follower
            .upgrade()
            .expect("external owner retained")
            .join_receivers();
        let kind = result.err().map_or(io::ErrorKind::NotFound, |e| e.kind());
        let _ = self
            .observed
            .send((self.last_exited.load(Ordering::Acquire), kind));
    }
}

#[test]
fn panic_still_joins_later_receivers_and_drops_payload_outside_terminal_gate() {
    let mut owner = Owner::new();
    let last_exited = Arc::new(AtomicBool::new(false));
    let (send, receive) = mpsc::channel();
    let payload = ReenterOnDrop {
        follower: Arc::downgrade(&owner.follower),
        last_exited: last_exited.clone(),
        observed: send,
    };
    let release_panic = Arc::new(Gate::default());
    owner.body_gates.push(release_panic.clone());
    let gate = release_panic.clone();
    let first = owner.enqueue(
        move || {
            assert!(gate.wait());
            std::panic::panic_any(payload);
        },
        None,
    );
    first.release.release();
    owner.follower.configure(Some(target(0))).unwrap();
    let last = owner.enqueue(
        || {},
        Some(Box::new(move || last_exited.store(true, Ordering::Release))),
    );
    owner.follower.configure(Some(target(1))).unwrap();
    assert!(last.entered.wait());
    // Both generations are admitted before the worker panic seals new starts.
    release_panic.release();
    assert!(first.finished.wait());
    let joined = owner.join_in_thread();
    let waiting_for_last = until(|| {
        let state = owner
            .follower
            .receivers
            .get()
            .unwrap()
            .state
            .lock()
            .unwrap();
        state.receivers[0].panic.is_some() && state.receivers[1].handle.is_none()
    });
    let payload_deferred = matches!(receive.try_recv(), Err(mpsc::TryRecvError::Empty));
    let caller_waited = matches!(joined.try_recv(), Err(mpsc::TryRecvError::Empty));
    let cleanup = owner.finish();
    let joined = joined.recv_timeout(GUARD);
    let observed = receive.recv_timeout(GUARD);
    assert_eq!(cleanup.unwrap_err().kind(), io::ErrorKind::Other);
    assert_eq!(joined.unwrap().unwrap_err().kind(), io::ErrorKind::Other);
    assert_eq!(observed.unwrap(), (true, io::ErrorKind::Other));
    assert!(waiting_for_last && payload_deferred && caller_waited);
    assert!(!last.timed_out.load(Ordering::Acquire));
    assert!(
        owner
            .follower
            .receivers
            .get()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .receivers
            .is_empty()
    );
    assert_eq!(
        owner.follower.join_receivers().unwrap_err().kind(),
        io::ErrorKind::Other
    );
}

#[test]
fn receiver_body_and_tls_cannot_self_join_but_other_owners_can_join() {
    let mut owner = Owner::new();
    let other = Arc::new(Follower::default());
    let body_owner = owner.follower.clone();
    let tls_owner = owner.follower.clone();
    let (body_send, body_receive) = mpsc::channel();
    let (tls_send, tls_receive) = mpsc::channel();
    let exit = owner.enqueue(
        move || {
            let _ = body_send.send(body_owner.join_receivers().map_err(|e| e.kind()));
        },
        Some(Box::new(move || {
            let own = tls_owner.join_receivers().map_err(|e| e.kind());
            let other = other.join_receivers().is_ok();
            let _ = tls_send.send((own, other));
        })),
    );
    owner.follower.configure(Some(target(0))).unwrap();
    assert!(exit.entered.wait());
    let joined = owner.join_in_thread();
    let terminal_active = until(|| {
        owner
            .follower
            .receivers
            .get()
            .unwrap()
            .terminal
            .try_lock()
            .is_err()
    });
    owner.finish().unwrap();
    joined.recv_timeout(GUARD).unwrap().unwrap();
    assert!(terminal_active);
    assert_eq!(
        body_receive.recv_timeout(GUARD).unwrap(),
        Err(io::ErrorKind::WouldBlock)
    );
    assert_eq!(
        tls_receive.recv_timeout(GUARD).unwrap(),
        (Err(io::ErrorKind::WouldBlock), true)
    );
    assert!(!exit.timed_out.load(Ordering::Acquire));
}

#[test]
fn failed_spawn_preserves_previous_receiver_owner_and_role_rollback() {
    let mut owner = Owner::new();
    let roles = Arc::new(Mutex::new(Vec::new()));
    let record_roles = roles.clone();
    assert!(
        owner
            .follower
            .set_role
            .set(Box::new(move |replica| {
                record_roles.lock().unwrap().push(replica);
            }))
            .is_ok()
    );
    let exit = owner.enqueue(|| {}, None);
    owner.follower.configure(Some(target(0))).unwrap();
    assert!(exit.entered.wait());
    owner
        .plans
        .lock()
        .unwrap()
        .push_back(Err(io::Error::other("controlled spawn failure")));
    let rejected = owner.follower.configure(Some(target(1)));
    let retained = owner
        .follower
        .receivers
        .get()
        .unwrap()
        .state
        .lock()
        .unwrap()
        .receivers
        .len();
    let upstream = owner.follower.role_view().upstream;
    let active = owner.follower.active();
    owner.finish().unwrap();
    assert_eq!(
        rejected.unwrap_err().to_string(),
        "controlled spawn failure"
    );
    assert_eq!(retained, 1);
    assert_eq!(upstream, None);
    assert!(!active);
    assert_eq!(*roles.lock().unwrap(), vec![true, true, false]);
    assert!(!exit.timed_out.load(Ordering::Acquire));
}

#[test]
fn poisoned_work_and_terminal_locks_still_revoke_and_join_without_unpoisoning() {
    let mut owner = Owner::new();
    let exit = owner.enqueue(|| {}, None);
    owner.follower.configure(Some(target(0))).unwrap();
    assert!(exit.entered.wait());
    {
        let mut state = owner.follower.state.lock().unwrap();
        state.replid = "a".repeat(40);
        state.offset = 73;
        state.db = 2;
    }
    let poison = owner.follower.clone();
    assert!(
        thread::spawn(move || {
            let _apply = poison.apply.lock().unwrap();
            let _state = poison.state.lock().unwrap();
            let _terminal = poison.receivers.get().unwrap().terminal.lock().unwrap();
            panic!("controlled owner lock poison");
        })
        .join()
        .is_err()
    );
    let cleanup = owner.finish();
    assert_eq!(cleanup.unwrap_err().kind(), io::ErrorKind::Other);
    assert!(owner.follower.apply.is_poisoned());
    assert!(owner.follower.state.is_poisoned());
    assert!(
        owner
            .follower
            .receivers
            .get()
            .unwrap()
            .terminal
            .is_poisoned()
    );
    let state = owner
        .follower
        .state
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    assert!(state.closed);
    assert!(
        owner
            .follower
            .receivers
            .get()
            .unwrap()
            .state
            .lock()
            .unwrap()
            .receivers
            .is_empty()
    );
    assert_eq!(state.upstream, Some(target(0)));
    assert_eq!(state.replid, "a".repeat(40));
    assert_eq!((state.offset, state.db), (73, 2));
    drop(state);
    assert!(!exit.timed_out.load(Ordering::Acquire));
    assert_eq!(
        owner.follower.join_receivers().unwrap_err().kind(),
        io::ErrorKind::Other
    );
}

#[test]
fn worker_poison_before_spawn_publication_does_not_lose_its_handle() {
    let mut owner = Owner::bound(Arc::new(Follower::default()));
    let weak = Arc::downgrade(&owner.follower);
    let entered = Arc::new(Gate::default());
    let start_entered = entered.clone();
    assert!(
        owner
            .follower
            .start
            .set(Box::new(move |_, _, receiver| {
                receiver.use_manual_reaping();
                let follower = weak.upgrade().ok_or(io::ErrorKind::NotConnected)?;
                let ready = start_entered.clone();
                let handle = thread::Builder::new().spawn(move || {
                    let _state = follower.state.lock().unwrap();
                    ready.release();
                    panic!("worker poisoned metadata before handle publication");
                })?;
                // Return the successful handle even if a failure guard expires.
                let _ = start_entered.wait();
                Ok(handle)
            }))
            .is_ok()
    );
    let configured = owner.follower.configure(Some(target(0)));
    let retained = owner
        .follower
        .receivers
        .get()
        .unwrap()
        .state
        .lock()
        .unwrap()
        .receivers
        .len();
    let cleanup = owner.finish();
    configured.unwrap();
    assert!(entered.wait());
    assert_eq!(retained, 1);
    assert_eq!(cleanup.unwrap_err().kind(), io::ErrorKind::Other);
    assert!(owner.follower.state.is_poisoned());
}

struct Source {
    store: Memory,
    exit: Arc<Exit>,
    dropped: Arc<Gate>,
}

impl EngineSource for Source {
    type View<'a>
        = Memory
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        if thread::current().name() == Some("nazo-replica") {
            install_exit(self.exit.clone(), None);
        }
        run(&self.store)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.dropped.release();
    }
}

#[test]
fn real_handshake_stop_releases_source_before_join_finishes_tls() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let shared = Arc::new(Waiters::default());
    let mut owner = Owner::bound(shared.follower.clone());
    owner.service = Some(shared.clone());
    let exit = Arc::new(Exit::default());
    owner.exits.push(exit.clone());
    let dropped = Arc::new(Gate::default());
    let source = Arc::new(Source {
        store: Memory::new(1),
        exit: exit.clone(),
        dropped: dropped.clone(),
    });
    let weak = Arc::downgrade(&source);
    initialize(&source, &shared, 0).unwrap();
    owner.follower.configure(Some(address)).unwrap();
    let mut accepted = None;
    assert!(until(|| {
        match listener.accept() {
            Ok((socket, _)) => accepted = Some(socket),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("controlled listener: {error}"),
        }
        accepted.is_some()
    }));
    let mut peer = accepted.unwrap();
    peer.set_read_timeout(Some(GUARD)).unwrap();
    let mut ping = [0; 14];
    peer.read_exact(&mut ping).unwrap();
    drop(source);
    owner.follower.request_stop();
    let joined = owner.join_in_thread();
    let tls_entered = exit.entered.wait();
    let source_dropped = dropped.wait();
    let source_released = weak.upgrade().is_none();
    let join_waited = matches!(joined.try_recv(), Err(mpsc::TryRecvError::Empty));
    let mut eof = [0; 1];
    let peer_closed = peer.read(&mut eof);
    let cleanup = owner.finish();
    cleanup.unwrap();
    joined.recv_timeout(GUARD).unwrap().unwrap();
    assert_eq!(&ping, b"*1\r\n$4\r\nPING\r\n");
    assert!(tls_entered && source_dropped && source_released && join_waited);
    assert_eq!(peer_closed.unwrap(), 0);
    assert!(!exit.timed_out.load(Ordering::Acquire));
    assert!(owner.follower.configure(Some(address)).is_err());
}
