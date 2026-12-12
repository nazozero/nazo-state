//! Typed first-use controls. Existing channel/completion controls stay separate.
use super::*;
use std::{
    cell::{Cell, RefCell},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Weak,
    time::Duration,
};

const GUARD: Duration = Duration::from_secs(10);
type Initialization = Box<dyn FnOnce() -> io::Result<()> + Send>;

thread_local! {
    #[cfg(target_os = "linux")]
    static CAPTURE_FAILURE: Cell<bool> = const { Cell::new(false) };
    static SPAWN_FAILURE: Cell<bool> = const { Cell::new(false) };
    static INITIALIZATION: RefCell<Option<Initialization>> = const { RefCell::new(None) };
    static READY_PANIC: Cell<bool> = const { Cell::new(false) };
    static PENDING_JOIN: RefCell<Option<mpsc::Sender<()>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "linux")]
pub(super) fn take_capture_failure() -> bool {
    CAPTURE_FAILURE.replace(false)
}

pub(super) fn before_spawn() -> io::Result<()> {
    if SPAWN_FAILURE.replace(false) {
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "controlled rejection before OS spawn",
        ))
    } else {
        Ok(())
    }
}

pub(super) fn take_initialization() -> Option<Initialization> {
    INITIALIZATION.with(|slot| slot.borrow_mut().take())
}

pub(super) fn after_ready() {
    assert!(
        !READY_PANIC.replace(false),
        "controlled creator ready panic"
    );
}

pub(super) fn before_pending_join_wait() {
    PENDING_JOIN.with(|slot| {
        if let Some(entered) = slot.borrow_mut().take() {
            let _ = entered.send(());
        }
    });
}

struct Entry {
    id: ThreadId,
    #[cfg(target_os = "linux")]
    affinity: Affinity,
}

struct Source {
    memory: crate::Memory,
    scope: Mutex<()>,
    entered: mpsc::Sender<Entry>,
}

impl EngineSource for Source {
    type View<'a> = crate::Memory;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let _scope = self.scope.lock().unwrap();
        let _ = self.entered.send(Entry {
            id: thread::current().id(),
            #[cfg(target_os = "linux")]
            affinity: Affinity::capture().unwrap(),
        });
        run(&self.memory)
    }
}

fn source() -> (Arc<Source>, Weak<Source>, mpsc::Receiver<Entry>) {
    let (entered, ready) = mpsc::channel();
    let db = Arc::new(Source {
        memory: crate::Memory::default(),
        scope: Mutex::new(()),
        entered,
    });
    let weak = Arc::downgrade(&db);
    (db, weak, ready)
}

struct Cleanup<'a>(&'a Arc<Waiters>);
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        self.0.scripts.shutdown_terminal();
        let _ = self.0.scripts.executor.request_stop();
        let _ = self.0.scripts.executor.join();
    }
}

struct Release(Option<mpsc::Sender<()>>);
impl Release {
    fn open(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        self.open();
    }
}

fn running_id(executor: &Executor) -> ThreadId {
    let state = executor.lifecycle.lock().unwrap();
    let Worker::Running(worker) = &state.worker else {
        panic!("the original native handle was not retained");
    };
    worker.thread().id()
}

#[test]
fn unused_configuration_does_not_retain_or_enter_the_source() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, weak, entered) = source();
    configure(&db, &waiters).unwrap();
    let executor = &waiters.scripts.executor;
    assert!(executor.configuration.get().unwrap().is_some());
    assert!(executor.configured());
    assert!(executor.sender.get().is_none());
    assert!(matches!(
        executor.lifecycle.lock().unwrap().worker,
        Worker::Absent
    ));
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&waiters), 1);
    drop(db);
    assert!(weak.upgrade().is_none());
    assert!(matches!(
        entered.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    executor.request_stop().unwrap();
    executor.join().unwrap();
}

#[test]
fn ready_does_not_wait_for_an_existing_source_view() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, entered) = source();
    configure(&db, &waiters).unwrap();
    let (result, starter) = db.with_engine(|_| {
        let backend = db.clone();
        let shared = waiters.clone();
        let (done, result) = mpsc::channel();
        let starter = thread::spawn(move || {
            let result = ensure(&backend, &shared);
            let _ = done.send(result);
        });
        // On a regression this timeout is captured, then the Source view is
        // released before cleanup joins; timeout can never count as success.
        (result.recv_timeout(GUARD), starter)
    });
    starter.join().unwrap();
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    result
        .expect("startup waited for an existing Source view")
        .unwrap();
    let entries: Vec<_> = entered.try_iter().collect();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, thread::current().id());
    assert_ne!(entries[1].id, entries[0].id);
    assert_eq!(Arc::strong_count(&db), 1);
}

#[test]
fn permanent_fence_rejects_first_dispatch_but_ordinary_kill_keeps_it_available() {
    for terminal in [false, true] {
        let waiters = Arc::new(Waiters::default());
        let _cleanup = Cleanup(&waiters);
        let (db, _, entered) = source();
        configure(&db, &waiters).unwrap();
        if terminal {
            waiters.scripts.shutdown_terminal();
        } else {
            waiters.scripts.shutdown();
        }
        let executor = &waiters.scripts.executor;
        let mut delivery = Delivery::new(&waiters.channels, &waiters);
        let completed = Arc::<Completions>::default();
        let (connection, mut peer) = super::tests::connection();
        assert!(executor.claim());
        let result = executor.dispatch(
            &waiters.clients,
            connection,
            Some(Permit::acquire(&waiters).unwrap()),
            2,
            completed.clone(),
            delivery.notifier().unwrap(),
            &|| ensure(&db, &waiters),
        );
        executor.request_stop().unwrap();
        executor.join().unwrap();
        if terminal {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
            assert!(executor.sender.get().is_none());
            assert!(entered.try_iter().next().is_none());
            assert!(completed.take().is_empty());
        } else {
            result.unwrap();
            let mut finished = completed.take();
            assert_eq!(finished.len(), 1);
            let finished = finished.pop().unwrap().into_finished();
            assert!(matches!(finished.result, Ok(true)));
            assert_eq!(finished.slot, 2);
            drop(finished);
        }
        let mut reply = Vec::new();
        peer.read_to_end(&mut reply).unwrap();
        assert_eq!(reply, if terminal { &b""[..] } else { &b":13\r\n"[..] });
        assert!(!executor.busy.load(Ordering::Acquire));
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        assert_eq!(Arc::strong_count(&db), 1);
    }
}

#[test]
fn pre_spawn_rejection_keeps_no_handle_and_allows_one_later_worker() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, entered) = source();
    configure(&db, &waiters).unwrap();
    SPAWN_FAILURE.set(true);
    assert_eq!(
        ensure(&db, &waiters).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    let executor = &waiters.scripts.executor;
    assert!(matches!(
        executor.lifecycle.lock().unwrap().worker,
        Worker::Absent
    ));
    assert!(executor.sender.get().is_none());
    assert_eq!(Arc::strong_count(&db), 1);
    ensure(&db, &waiters).unwrap();
    let id = running_id(executor);
    ensure(&db, &waiters).unwrap();
    assert_eq!(running_id(executor), id);
    executor.request_stop().unwrap();
    executor.join().unwrap();
    assert_eq!(entered.try_iter().count(), 1);
    assert_eq!(Arc::strong_count(&db), 1);
}

#[test]
fn post_spawn_error_and_panic_keep_one_owned_handle_without_retry() {
    for panic in [false, true] {
        let waiters = Arc::new(Waiters::default());
        let _cleanup = Cleanup(&waiters);
        let (db, _, entered) = source();
        configure(&db, &waiters).unwrap();
        INITIALIZATION.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                assert!(!panic, "controlled worker initialization panic");
                Err(io::ErrorKind::PermissionDenied.into())
            }));
        });
        assert!(ensure(&db, &waiters).is_err());
        let executor = &waiters.scripts.executor;
        let id = running_id(executor);
        assert!(executor.sender.get().is_none());
        assert!(ensure(&db, &waiters).is_err());
        assert_eq!(running_id(executor), id);
        executor.request_stop().unwrap();
        assert!(executor.join().is_err());
        assert!(entered.try_iter().next().is_none());
        assert_eq!(Arc::strong_count(&db), 1);
    }
}

#[test]
fn creator_unwind_after_ready_ends_pending_without_losing_the_handle() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, _) = source();
    configure(&db, &waiters).unwrap();
    READY_PANIC.set(true);
    let panic = catch_unwind(AssertUnwindSafe(|| ensure(&db, &waiters))).unwrap_err();
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str));
    assert_eq!(message, Some("controlled creator ready panic"));
    let executor = &waiters.scripts.executor;
    let _ = running_id(executor);
    assert!(executor.sender.get().is_none());
    assert!(executor.lifecycle.lock().unwrap().startup.failed());
    executor.request_stop().unwrap();
    assert!(executor.join().is_err());
    assert_eq!(Arc::strong_count(&db), 1);
}

#[test]
fn terminal_stop_during_ready_wait_keeps_the_registered_thread_joinable() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, _) = source();
    configure(&db, &waiters).unwrap();
    let (entered, in_initializer) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let mut release = Release(Some(release));
    let backend = db.clone();
    let shared = waiters.clone();
    let starter = thread::spawn(move || {
        INITIALIZATION.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                entered.send(()).unwrap();
                resume.recv_timeout(GUARD).unwrap();
                Ok(())
            }));
        });
        ensure(&backend, &shared)
    });
    in_initializer.recv_timeout(GUARD).unwrap();
    let _ = running_id(&waiters.scripts.executor);
    // Both of these cold locks must remain available during child readiness.
    waiters.scripts.shutdown_terminal();
    waiters.scripts.executor.request_stop().unwrap();
    let (waiting, pending_join) = mpsc::channel();
    let (done, joined) = mpsc::channel();
    let shared = waiters.clone();
    let joiner = thread::spawn(move || {
        PENDING_JOIN.with(|slot| *slot.borrow_mut() = Some(waiting));
        let result = shared.scripts.executor.join();
        let _ = done.send(result);
    });
    pending_join.recv_timeout(GUARD).unwrap();
    assert!(matches!(joined.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.open();
    assert_eq!(
        starter.join().unwrap().unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    joined.recv_timeout(GUARD).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(waiters.scripts.executor.sender.get().is_none());
    assert_eq!(Arc::strong_count(&db), 1);
}

#[cfg(target_os = "linux")]
#[test]
fn typed_start_restores_binding_affinity_without_changing_the_producer() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, entered) = source();
    configure(&db, &waiters).unwrap();
    let original = waiters
        .scripts
        .executor
        .configuration
        .get()
        .unwrap()
        .unwrap();
    let cpus: Vec<_> = (0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &original.mask) })
        .collect();
    assert!(
        cpus.len() >= 2,
        "LUA_TYPED_AFFINITY precondition=require_two_cpus original={cpus:?}"
    );
    let cpu = *cpus.first().expect("binding affinity was empty");
    let backend = db.clone();
    let shared = waiters.clone();
    let producer = thread::spawn(move || {
        let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        unsafe { libc::CPU_SET(cpu, &mut mask) };
        assert_eq!(
            unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&mask), &mask) },
            0
        );
        ensure(&backend, &shared).unwrap();
        let after = Affinity::capture().unwrap();
        assert!(unsafe { libc::CPU_EQUAL(&mask, &after.mask) });
        after
    });
    let producer = producer.join().unwrap();
    let worker = entered.recv_timeout(GUARD).unwrap();
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    assert!(unsafe { libc::CPU_EQUAL(&original.mask, &worker.affinity.mask) });
    let producer_cpus: Vec<_> = (0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &producer.mask) })
        .collect();
    let worker_cpus: Vec<_> = (0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &worker.affinity.mask) })
        .collect();
    assert_eq!(producer_cpus.len(), 1);
    eprintln!(
        "LUA_TYPED_AFFINITY case=typed_start_restores_binding_affinity_without_changing_the_producer original={cpus:?} producer={producer_cpus:?} worker={worker_cpus:?} narrowed=true"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn typed_affinity_accepts_kernel_intersection_without_hiding_set_errors() {
    let original = Affinity::capture().unwrap();
    let observed = thread::spawn(move || {
        let unavailable = (0..libc::CPU_SETSIZE as usize)
            .rev()
            .find(|&cpu| !unsafe { libc::CPU_ISSET(cpu, &original.mask) })
            .expect("LUA_TYPED_AFFINITY_INTERSECTION precondition=no_extra_mask_bit observed=false");
        let mut only_unavailable: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        unsafe { libc::CPU_SET(unavailable, &mut only_unavailable) };
        // Being absent from an inherited mask alone does not prove that a CPU
        // is unavailable. Require the actual single-CPU request to get EINVAL.
        let rejected = unsafe {
            libc::sched_setaffinity(
                0,
                std::mem::size_of_val(&only_unavailable),
                &only_unavailable,
            )
        };
        let error = io::Error::last_os_error();
        assert!(
            rejected == -1 && error.raw_os_error() == Some(libc::EINVAL),
            "LUA_TYPED_AFFINITY_INTERSECTION precondition=extra_cpu_unavailable observed=false cpu={unavailable} rc={rejected} error={error}"
        );
        let mut requested = original;
        unsafe { libc::CPU_SET(unavailable, &mut requested.mask) };
        // Establish the kernel's real successful-intersection behavior before
        // asking the product helper to accept exactly this permitted request.
        assert_eq!(
            unsafe {
                libc::sched_setaffinity(
                    0,
                    std::mem::size_of_val(&requested.mask),
                    &requested.mask,
                )
            },
            0,
            "LUA_TYPED_AFFINITY_INTERSECTION precondition=kernel_accepts_nonempty_intersection observed=false"
        );
        let applied = Affinity::capture().unwrap();
        let actual: Vec<_> = (0..libc::CPU_SETSIZE as usize)
            .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &applied.mask) })
            .collect();
        let request: Vec<_> = (0..libc::CPU_SETSIZE as usize)
            .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &requested.mask) })
            .collect();
        assert!(!actual.is_empty());
        assert!(!actual.contains(&unavailable));
        assert!(actual.iter().all(|cpu| request.contains(cpu)));
        assert!(actual.len() < request.len());
        eprintln!(
            "LUA_TYPED_AFFINITY_INTERSECTION_PHASE unavailable_errno={} raw_set_ok=true strict_subset=true request={request:?} actual={actual:?}",
            libc::EINVAL
        );
        match requested.apply() {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::Other
                    && error.to_string()
                        == "script execution worker could not restore runtime CPU affinity" =>
            {
                panic!("LUA_TYPED_AFFINITY_COUNTEREXAMPLE legal-kernel-intersection-rejected")
            }
            Err(error) => panic!("unexpected affinity application failure: {error}"),
        }
        let final_mask = Affinity::capture().unwrap();
        let final_cpus: Vec<_> = (0..libc::CPU_SETSIZE as usize)
            .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &final_mask.mask) })
            .collect();
        assert!(!final_cpus.is_empty());
        assert!(!final_cpus.contains(&unavailable));
        assert!(final_cpus.iter().all(|cpu| request.contains(cpu)));
        let no_intersection = Affinity {
            mask: only_unavailable,
        }
        .apply()
        .expect_err("a request with no permitted CPU must still fail");
        assert_eq!(no_intersection.raw_os_error(), Some(libc::EINVAL));
        (unavailable, request, final_cpus)
    })
    .join()
    .unwrap();
    let parent_after = Affinity::capture().unwrap();
    assert!(unsafe { libc::CPU_EQUAL(&original.mask, &parent_after.mask) });
    eprintln!(
        "LUA_TYPED_AFFINITY_INTERSECTION case=typed_affinity_accepts_kernel_intersection_without_hiding_set_errors unavailable={} request={:?} actual={:?} intersection=true empty_intersection_errno={} parent_unchanged=true",
        observed.0,
        observed.1,
        observed.2,
        libc::EINVAL
    );
}

#[cfg(target_os = "linux")]
#[test]
fn capture_failure_keeps_eager_inheritance_at_the_binding_thread() {
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    let (db, _, entered) = source();
    let original = Affinity::capture().unwrap();
    CAPTURE_FAILURE.set(true);
    configure(&db, &waiters).unwrap();
    assert!(
        waiters
            .scripts
            .executor
            .configuration
            .get()
            .unwrap()
            .is_none()
    );
    let worker = entered.recv_timeout(GUARD).unwrap();
    assert_eq!(running_id(&waiters.scripts.executor), worker.id);
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    assert!(unsafe { libc::CPU_EQUAL(&original.mask, &worker.affinity.mask) });
    assert_eq!(Arc::strong_count(&db), 1);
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
                .map_err(|_| io::Error::other("reactor panicked"))??;
        }
        Ok(())
    }
}
impl Drop for Reactor {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[test]
fn rejected_first_start_preserves_other_peers_and_reuses_the_slot() {
    const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
    const EVAL: &[u8] = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n";
    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let _cleanup = Cleanup(&waiters);
    configure(&db, &waiters).unwrap();
    let (sender, receiver) = mpsc::channel();
    let (wake, source) = crate::admission::wake_pair().unwrap();
    source.set_nonblocking(true).unwrap();
    let (initialized, ready) = mpsc::channel();
    let backend = db.clone();
    let shared = waiters.clone();
    let worker = thread::spawn(move || {
        SPAWN_FAILURE.set(true);
        let start = || ensure(&backend, &shared);
        crate::reactor::run(
            crate::admission::Source::Assigned(source, receiver),
            &*backend,
            &shared.channels,
            &shared,
            2,
            false,
            &start,
            || initialized.send(()).map_err(io::Error::other),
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
    assert!(waiters.scripts.executor.sender.get().is_none());
    let mut failed = reactor.admit(&listener, &waiters);
    failed.write_all(EVAL).unwrap();
    assert_eq!(failed.read(&mut [0]).unwrap(), 0);
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
    let mut replacement = reactor.admit(&listener, &waiters);
    super::tests::request(&mut replacement, EVAL, b":13\r\n");
    super::tests::request(&mut ordinary, PING, b"+PONG\r\n");
    reactor.close().unwrap();
    waiters.scripts.executor.request_stop().unwrap();
    waiters.scripts.executor.join().unwrap();
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&waiters), 1);
}
