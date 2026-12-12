//! Common behavior and requested-layout oracles for both binding implementations.
use super::*;
use std::{
    marker::PhantomData,
    mem::{align_of, size_of},
    rc::Rc,
    sync::{Barrier, atomic::AtomicUsize},
};

#[path = "follower_binding_alloc.rs"]
mod allocation;

// The source is Send + Sync, but its borrowed view deliberately is neither.
// Persisted sources likewise lend a view rather than transferring it to a new
// thread. Binding must enter with_engine on the receiver thread exactly once.
pub(super) struct Source<const ATOMIC: bool> {
    store: Arc<Memory>,
    before: Option<Box<dyn Fn(bool) + Send + Sync>>,
    after: Option<Box<dyn Fn(bool) + Send + Sync>>,
    borrows: AtomicUsize,
    drops: Option<Arc<AtomicUsize>>,
    dropped: Option<Sender<()>>,
}

impl<const ATOMIC: bool> Source<ATOMIC> {
    pub(super) fn new(store: Arc<Memory>) -> Self {
        Self {
            store,
            before: None,
            after: None,
            borrows: AtomicUsize::new(0),
            drops: None,
            dropped: None,
        }
    }

    pub(super) fn before_role(mut self, run: impl Fn(bool) + Send + Sync + 'static) -> Self {
        self.before = Some(Box::new(run));
        self
    }

    pub(super) fn after_role(mut self, run: impl Fn(bool) + Send + Sync + 'static) -> Self {
        self.after = Some(Box::new(run));
        self
    }

    fn count_drop(mut self, drops: &Arc<AtomicUsize>) -> Self {
        self.drops = Some(drops.clone());
        self
    }

    fn signal_drop(mut self, dropped: Sender<()>) -> Self {
        self.dropped = Some(dropped);
        self
    }
}

impl<const ATOMIC: bool> Drop for Source<ATOMIC> {
    fn drop(&mut self) {
        if let Some(drops) = &self.drops {
            drops.fetch_add(1, Ordering::SeqCst);
        }
        if let Some(dropped) = &self.dropped {
            let _ = dropped.send(());
        }
    }
}

pub(super) struct View<'a, const ATOMIC: bool> {
    source: &'a Source<ATOMIC>,
    not_send: PhantomData<Rc<()>>,
}

impl<const ATOMIC: bool> EngineSource for Source<ATOMIC> {
    type View<'a>
        = View<'a, ATOMIC>
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        self.borrows.fetch_add(1, Ordering::SeqCst);
        run(&View {
            source: self,
            not_send: PhantomData,
        })
    }
}

impl<const ATOMIC: bool> Engine for View<'_, ATOMIC> {
    const ATOMIC_COMMANDS: bool = ATOMIC;

    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Engine::memory_view(&*self.source.store)
    }

    fn set_replica_mode(&self, replica: bool) {
        if let Some(before) = &self.source.before {
            before(replica);
        }
        Engine::set_replica_mode(&*self.source.store, replica);
        if let Some(after) = &self.source.after {
            after(replica);
        }
    }

    fn set_active_expiry(&self, enabled: bool) {
        Engine::set_active_expiry(&*self.source.store, enabled);
    }

    fn set_expiry_pause(&self, until: u64) {
        Engine::set_expiry_pause(&*self.source.store, until);
    }

    fn lazy_expiry_enabled(&self) -> bool {
        Engine::lazy_expiry_enabled(&*self.source.store)
    }

    fn replace_snapshot_with_publish(
        &self,
        entries: Vec<nazo_state::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        Engine::replace_snapshot_with_publish(&*self.source.store, entries, published)
    }

    fn observe_keys(&self, observer: &Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        Engine::observe_keys(&*self.source.store, observer)
    }

    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        Engine::command_scope(&*self.source.store, run)
    }

    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        Engine::visit_live_rows(&*self.source.store, visit)
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&*self.source.store, key, read)
    }

    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Engine::entry(&*self.source.store, key, read)
    }

    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&*self.source.store, key, edit)
    }

    fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        Engine::put(&*self.source.store, key, value, deadline)
    }

    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&*self.source.store, key)
    }

    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&*self.source.store, entries)
    }

    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&*self.source.store, keys)
    }

    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&*self.source.store, key, deadline)
    }

    fn expire_if(
        &self,
        key: &[u8],
        deadline: Option<Instant>,
        condition: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&*self.source.store, key, deadline, condition)
    }

    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&*self.source.store)
    }

    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&*self.source.store, keys, read)
    }
}

type Roles = Arc<Mutex<Vec<(u16, bool)>>>;

fn observed_source(id: u16, roles: &Roles) -> Arc<Source<true>> {
    let roles = roles.clone();
    Arc::new(
        Source::new(Arc::new(Memory::new(1))).after_role(move |replica| {
            roles.lock().unwrap().push((id, replica));
        }),
    )
}

fn target() -> SocketAddr {
    ([127, 0, 0, 1], 1).into()
}

fn duplicate(error: io::Error) {
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(error.to_string(), "replication role already configured");
}

fn inactive(follower: &Follower) {
    assert_eq!(follower.role_view().upstream(), None);
    assert!(!follower.active());
    assert!(!follower.connected());
}

#[test]
fn duplicate_initialization_preserves_original_backend_and_port() {
    let roles = Roles::default();
    let original = observed_source(6101, &roles);
    let other = observed_source(6102, &roles);
    let shared = Arc::new(Waiters::default());
    initialize(&original, &shared, 6101).unwrap();
    duplicate(initialize(&other, &shared, 6102).unwrap_err());
    let (started, attempt) =
        with_transport_override(true, || shared.follower.configure(Some(target())));
    let view = shared.follower.role_view();
    let stopped = shared.follower.configure(None);
    started.unwrap();
    stopped.unwrap();
    assert_eq!(view.upstream(), Some(target()));
    assert_eq!(
        attempt,
        Some(StartAttempt {
            epoch: 1,
            address: target(),
            port: 6101
        })
    );
    assert_eq!(*roles.lock().unwrap(), [(6101, true), (6101, false)]);
    assert_eq!(other.borrows.load(Ordering::SeqCst), 0);
    inactive(&shared.follower);
}

#[test]
fn concurrent_initialization_publishes_one_consistent_binding() {
    let roles = Roles::default();
    let sources = [observed_source(6201, &roles), observed_source(6202, &roles)];
    let shared = Arc::new(Waiters::default());
    let ready = Arc::new(Barrier::new(3));
    let workers = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let source = source.clone();
            let shared = shared.clone();
            let ready = ready.clone();
            thread::spawn(move || {
                ready.wait();
                (index, initialize(&source, &shared, 6201 + index as u16))
            })
        })
        .collect::<Vec<_>>();
    ready.wait();
    let results = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect::<Vec<_>>();
    let winners = results
        .iter()
        .filter(|(_, result)| result.is_ok())
        .map(|(index, _)| *index)
        .collect::<Vec<_>>();
    assert_eq!(winners.len(), 1);
    for (_, result) in results {
        if let Err(error) = result {
            duplicate(error);
        }
    }
    let winner = winners[0];
    let port = 6201 + winner as u16;
    let (started, attempt) =
        with_transport_override(true, || shared.follower.configure(Some(target())));
    let stopped = shared.follower.configure(None);
    started.unwrap();
    stopped.unwrap();
    assert_eq!(
        attempt,
        Some(StartAttempt {
            epoch: 1,
            address: target(),
            port
        })
    );
    assert_eq!(*roles.lock().unwrap(), [(port, true), (port, false)]);
    assert_eq!(sources[1 - winner].borrows.load(Ordering::SeqCst), 0);
    inactive(&shared.follower);
}

#[test]
fn non_atomic_source_does_not_publish_replication_binding() {
    let source = Arc::new(Source::<false>::new(Arc::new(Memory::new(1))));
    let shared = Arc::new(Waiters::default());
    initialize(&source, &shared, 6301).unwrap();
    initialize(&source, &shared, 6302).unwrap();
    assert_eq!(Arc::weak_count(&source), 0);
    assert_eq!(Arc::weak_count(&shared), 0);
    assert_eq!(source.borrows.load(Ordering::SeqCst), 0);
    assert_eq!(
        shared
            .follower
            .configure(Some(target()))
            .unwrap_err()
            .to_string(),
        "replication transport unavailable"
    );
    inactive(&shared.follower);

    let roles = Roles::default();
    let atomic = observed_source(6303, &roles);
    initialize(&atomic, &shared, 6303).unwrap();
    // The ATOMIC_COMMANDS guard precedes duplicate-binding rejection.
    initialize(&source, &shared, 6304).unwrap();
    let (started, attempt) =
        with_transport_override(true, || shared.follower.configure(Some(target())));
    let stopped = shared.follower.configure(None);
    started.unwrap();
    stopped.unwrap();
    assert_eq!(attempt.unwrap().port, 6303);
    assert_eq!(*roles.lock().unwrap(), [(6303, true), (6303, false)]);
    assert_eq!(Arc::weak_count(&source), 0);
}

#[test]
fn dropped_backend_is_role_noop_and_start_not_connected() {
    let drops = Arc::new(AtomicUsize::new(0));
    let source = Arc::new(Source::<true>::new(Arc::new(Memory::new(1))).count_drop(&drops));
    let weak = Arc::downgrade(&source);
    let shared = Arc::new(Waiters::default());
    initialize(&source, &shared, 6401).unwrap();
    drop(source);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(weak.upgrade().is_none());
    #[cfg(feature = "cluster")]
    shared.follower.check_target(Some(target())).unwrap();
    let (started, attempt) =
        with_transport_override(true, || shared.follower.configure(Some(target())));
    shared.follower.configure(None).unwrap();
    assert_eq!(started.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(attempt.is_none());
    assert_eq!(shared.follower.state.lock().unwrap().epoch, 1);
    inactive(&shared.follower);
    let replacement = Arc::new(Source::<true>::new(Arc::new(Memory::new(1))));
    duplicate(initialize(&replacement, &shared, 6402).unwrap_err());
}

#[test]
fn dropped_waiters_rolls_back_role_without_retaining_runtime() {
    let roles = Roles::default();
    let source = observed_source(6501, &roles);
    let shared = Arc::new(Waiters::default());
    let weak = Arc::downgrade(&shared);
    let follower = shared.follower.clone();
    initialize(&source, &shared, 6501).unwrap();
    drop(shared);
    assert!(weak.upgrade().is_none());
    #[cfg(feature = "cluster")]
    follower.check_target(Some(target())).unwrap();
    let (started, attempt) = with_transport_override(true, || follower.configure(Some(target())));
    follower.configure(None).unwrap();
    assert_eq!(started.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(attempt.is_none());
    assert_eq!(*roles.lock().unwrap(), [(6501, true), (6501, false)]);
    assert_eq!(Arc::strong_count(&source), 1);
    inactive(&follower);
}

#[test]
fn backend_dropped_after_role_is_not_retained_for_start() {
    let drops = Arc::new(AtomicUsize::new(0));
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Mutex::new(released);
    let source = Arc::new(
        Source::<true>::new(Arc::new(Memory::new(1)))
            .count_drop(&drops)
            .before_role(move |replica| {
                if replica {
                    entered.send(()).unwrap();
                    released
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap();
                }
            }),
    );
    let weak = Arc::downgrade(&source);
    let shared = Arc::new(Waiters::default());
    initialize(&source, &shared, 6601).unwrap();
    let follower = shared.follower.clone();
    let worker =
        thread::spawn(move || with_transport_override(true, || follower.configure(Some(target()))));
    let entry = entering.recv_timeout(Duration::from_secs(3));
    drop(source);
    let released = release.send(());
    let (started, attempt) = worker.join().unwrap();
    shared.follower.configure(None).unwrap();
    entry.unwrap();
    released.unwrap();
    assert_eq!(started.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert!(
        attempt.is_none(),
        "start reused the role callback's temporary Arc"
    );
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    inactive(&shared.follower);
}

#[test]
fn transport_start_failure_rolls_back_role_and_published_state() {
    let roles = Roles::default();
    let source = observed_source(6701, &roles);
    let shared = Arc::new(Waiters::default());
    initialize(&source, &shared, 6701).unwrap();
    let (started, attempt) =
        with_transport_override(false, || shared.follower.configure(Some(target())));
    shared.follower.configure(None).unwrap();
    assert_eq!(
        started.unwrap_err().to_string(),
        "injected replica transport start rejection"
    );
    assert_eq!(
        attempt,
        Some(StartAttempt {
            epoch: 1,
            address: target(),
            port: 6701
        })
    );
    assert_eq!(*roles.lock().unwrap(), [(6701, true), (6701, false)]);
    assert_eq!(shared.follower.state.lock().unwrap().epoch, 1);
    assert_eq!(Arc::strong_count(&source), 1);
    assert_eq!(Arc::strong_count(&shared), 1);
    inactive(&shared.follower);

    // Preserve the existing failure cursor as well as plain configure's role
    // rollback: a failed FAILOVER start does not erase its requested resume.
    let id = "3".repeat(40);
    let (started, attempt) = with_transport_override(false, || {
        shared.follower.configure_failover(target(), id.clone(), 73)
    });
    shared.follower.configure(None).unwrap();
    assert_eq!(
        started.unwrap_err().to_string(),
        "injected replica transport start rejection"
    );
    assert_eq!(attempt.unwrap().epoch, 2);
    let state = shared.follower.state.lock().unwrap();
    assert_eq!(state.epoch, 2);
    assert_eq!(state.replid, id);
    assert_eq!(state.offset, 73);
    assert!(state.failover);
    assert!(!state.failover_refused);
    drop(state);
    assert_eq!(
        *roles.lock().unwrap(),
        [(6701, true), (6701, false), (6701, true), (6701, false)]
    );
    inactive(&shared.follower);
}

fn accept_before(listener: &TcpListener, deadline: Instant) -> TcpStream {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                return stream;
            }
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(1));
            }
            Err(error) => panic!("receiver connection missing: {error}"),
        }
    }
}

#[test]
fn receiver_epoch_shutdown_releases_backend_and_waiters() {
    let snapshot_store = Memory::new(1);
    let value = nazo_state::native::encode_string(b"committed");
    Engine::put(&snapshot_store, b"incoming", &value, None).unwrap();
    let snapshot = Engine::command_scope(&snapshot_store, |read| {
        Ok((Vec::new(), crate::rdb::snapshot(read)?))
    })
    .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let (ready, receiving) = mpsc::channel();
    let (finish, finished) = mpsc::channel();
    let peer = thread::spawn(move || {
        let id = "2".repeat(40);
        for attempt in 0..2 {
            let mut reader = BufReader::new(accept_before(
                &listener,
                Instant::now() + Duration::from_secs(5),
            ));
            assert_eq!(request(&mut reader), [b"PING".to_vec()]);
            reader.get_mut().write_all(b"+OK\r\n").unwrap();
            assert_eq!(
                request(&mut reader),
                [
                    b"REPLCONF".to_vec(),
                    b"listening-port".to_vec(),
                    b"6801".to_vec()
                ]
            );
            reader.get_mut().write_all(b"+OK\r\n").unwrap();
            assert_eq!(
                request(&mut reader),
                [b"REPLCONF".to_vec(), b"capa".to_vec(), b"psync2".to_vec()]
            );
            reader.get_mut().write_all(b"+OK\r\n").unwrap();
            let psync = request(&mut reader);
            if attempt == 0 {
                assert_eq!(psync, [b"PSYNC".to_vec(), b"?".to_vec(), b"-1".to_vec()]);
                write!(
                    reader.get_mut(),
                    "+FULLRESYNC {id} 0\r\n${}\r\n",
                    snapshot.len()
                )
                .unwrap();
                reader.get_mut().write_all(&snapshot).unwrap();
            } else {
                assert_eq!(
                    psync,
                    [b"PSYNC".to_vec(), id.as_bytes().to_vec(), b"1".to_vec()]
                );
                reader.get_mut().write_all(b"+CONTINUE\r\n").unwrap();
            }
            assert_eq!(
                request(&mut reader),
                [b"REPLCONF".to_vec(), b"ACK".to_vec(), b"0".to_vec()]
            );
            if attempt == 1 {
                ready.send(()).unwrap();
                finished.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            // Closing the first connection forces a real second receive within
            // the same outer with_engine borrow and the same receiver epoch.
        }
    });
    let drops = Arc::new(AtomicUsize::new(0));
    let (dropped, released) = mpsc::channel();
    let source = Arc::new(
        Source::<true>::new(Arc::new(Memory::new(1)))
            .count_drop(&drops)
            .signal_drop(dropped),
    );
    let shared = Arc::new(Waiters::default());
    let follower = shared.follower.clone();
    let weak_source = Arc::downgrade(&source);
    let weak_shared = Arc::downgrade(&shared);
    initialize(&source, &shared, 6801).unwrap();
    let started = follower.configure(Some(address));
    let ready = receiving.recv_timeout(Duration::from_secs(5));
    let borrows = source.borrows.load(Ordering::SeqCst);
    let installed = Engine::get(&*source.store, b"incoming", |row| row.map(<[u8]>::to_vec));
    let connected = follower.connected();
    drop(source);
    drop(shared);
    let worker_owns_backend = weak_source.upgrade().is_some();
    let worker_owns_waiters = weak_shared.upgrade().is_some();
    // Existing ordinary SHUTDOWN does not revoke the receiver epoch. This
    // oracle explicitly cancels it, and makes no stronger shutdown claim.
    let stopped = follower.configure(None);
    let finished = finish.send(());
    let peer = peer.join();
    let released = released.recv_timeout(Duration::from_secs(5));
    let until = Instant::now() + Duration::from_secs(5);
    while weak_shared.upgrade().is_some() && Instant::now() < until {
        thread::yield_now();
    }
    started.unwrap();
    ready.unwrap();
    stopped.unwrap();
    finished.unwrap();
    peer.unwrap();
    released.unwrap();
    assert!(connected);
    assert_eq!(installed.unwrap().as_deref(), Some(value.as_ref()));
    assert_eq!(
        borrows, 2,
        "role borrow plus one borrow around both receives"
    );
    assert!(worker_owns_backend && worker_owns_waiters);
    assert!(weak_source.upgrade().is_none());
    assert!(weak_shared.upgrade().is_none());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    inactive(&follower);
}

#[test]
fn binding_layout_and_allocation_receipts() {
    let cold_drops = Arc::new(AtomicUsize::new(0));
    // Include every fixture allocation and release in this first measurement.
    // No prewarming or observer Weak is retained across the measured region.
    let (cold_result, cold) = allocation::measure(|| {
        let source =
            Arc::new(Source::<true>::new(Arc::new(Memory::new(1))).count_drop(&cold_drops));
        let shared = Arc::new(Waiters::default());
        let result = initialize(&source, &shared, 6901);
        drop(source);
        drop(shared);
        result
    });
    cold_result.unwrap();

    let drops = Arc::new(AtomicUsize::new(0));
    let source = Arc::new(Source::<true>::new(Arc::new(Memory::new(1))).count_drop(&drops));
    let shared = Arc::new(Waiters::default());
    let follower = shared.follower.clone();
    let (initialized, initialization) = allocation::measure(|| initialize(&source, &shared, 6902));
    initialized.unwrap();
    // Observe the binding's weak counts before creating measurement probes.
    let backend_strong = Arc::strong_count(&source);
    let backend_weak = Arc::weak_count(&source);
    let waiters_strong = Arc::strong_count(&shared);
    let waiters_weak = Arc::weak_count(&shared);
    let weak_source = Arc::downgrade(&source);
    let weak_shared = Arc::downgrade(&shared);
    let weak_follower = Arc::downgrade(&follower);
    drop(source);
    let backend_unavailable = weak_source.upgrade().is_none();
    let backend_drops = drops.load(Ordering::SeqCst);
    drop(shared);
    let waiters_unavailable = weak_shared.upgrade().is_none();
    drop(follower);
    let follower_unavailable = weak_follower.upgrade().is_none();
    let receipt = serde_json::json!({
        "schema": "pr158-follower-binding-metrics-v1",
        "follower_bytes": size_of::<Follower>(),
        "follower_align": align_of::<Follower>(),
        "allocation_scope": "current-thread requested layouts, not RSS or latency",
        "cold_scope": "Source<true> + Memory::new(1) + Waiters::default + initialize + drop; not runtime::bind or public CLI startup",
        "initialize": initialization.json(),
        "cold_construct_drop": cold.json(),
        "lifecycle": {
            "backend_strong_after_initialize": backend_strong,
            "backend_weak_after_initialize": backend_weak,
            "waiters_strong_after_initialize": waiters_strong,
            "waiters_weak_after_initialize": waiters_weak,
            "backend_drops_before_follower_drop": backend_drops,
            "cold_backend_drops": cold_drops.load(Ordering::SeqCst),
            "backend_unavailable_before_follower_drop": backend_unavailable,
            "waiters_unavailable_with_follower_retained": waiters_unavailable,
            "follower_unavailable_after_drop": follower_unavailable,
        },
    });
    println!("F_BINDING_METRICS_JSON {receipt}");
    assert_eq!(backend_strong, 1);
    assert_eq!(waiters_strong, 1);
    assert_eq!(backend_drops, 1);
    assert_eq!(cold_drops.load(Ordering::SeqCst), 1);
    assert!(backend_unavailable && waiters_unavailable && follower_unavailable);
    assert_eq!(receipt["initialize"]["metrics_complete"], true);
    assert_eq!(receipt["cold_construct_drop"]["metrics_complete"], true);
}
