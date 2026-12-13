use super::*;
use std::sync::atomic::AtomicUsize;

#[test]
fn unused_runtime_keeps_its_lua_mailbox_uncreated() {
    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    install(db.clone(), &waiters).unwrap();
    let executor = &waiters.scripts.executor;
    assert!(executor.configured());
    assert!(
        executor.sender.get().is_none(),
        "an unused Lua capability already created its worker mailbox"
    );
    drop(waiters);
    assert_eq!(
        Arc::strong_count(&db),
        1,
        "dropping an unused runtime must synchronously release its source"
    );
}

#[test]
fn cold_start_failure_retires_the_task_before_releasing_admission() {
    for panics in [false, true] {
        let waiters = Waiters::default();
        let executor = &waiters.scripts.executor;
        let calls = Arc::new(AtomicUsize::new(0));
        let called = calls.clone();
        assert!(
            executor
                .startup
                .set(Mutex::new(Some(Box::new(move || {
                    called.fetch_add(1, Ordering::Relaxed);
                    assert!(!panics, "cold startup panic");
                    Err(io::ErrorKind::OutOfMemory.into())
                }))))
                .is_ok()
        );
        let mut delivery = Delivery::new(&waiters.channels, &waiters);
        let wake = delivery.notifier().unwrap();
        let waiting = crate::client::Record::new(91);
        waiters.clients.register(&waiting);
        let completed = Arc::<Completions>::default();
        for attempt in 0..2 {
            waiting.wait(&wake, 19);
            let mut pause = waiters.clients.wait_for_worker(executor.busy.clone());
            let permit = Permit::acquire(&waiters).unwrap();
            let (peer, mut reader) = connection();
            assert!(executor.claim());
            assert!(!pause.poll());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                executor.dispatch(
                    &waiters.clients,
                    peer,
                    Some(permit),
                    2,
                    completed.clone(),
                    wake.clone(),
                )
            }));
            if panics && attempt == 0 {
                assert!(result.is_err());
            } else {
                let kind = result.unwrap().unwrap_err().kind();
                assert_eq!(
                    kind,
                    if attempt == 0 {
                        io::ErrorKind::OutOfMemory
                    } else {
                        io::ErrorKind::NotConnected
                    }
                );
            }
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert!(!executor.busy.load(Ordering::Acquire));
            assert!(pause.poll());
            assert!(delivery.take_ready().unwrap().contains(&19));
            assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
            assert_eq!(reader.read(&mut [0]).unwrap(), 0);
            assert!(completed.take().is_empty());
        }
    }
}

struct LockedSource {
    memory: crate::Memory,
    view: Mutex<()>,
}
impl EngineSource for LockedSource {
    type View<'a> = crate::Memory;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let _view = self.view.lock().unwrap();
        run(&self.memory)
    }
}

#[test]
fn cold_dispatch_does_not_wait_for_an_engine_view_held_by_its_caller() {
    let db = Arc::new(LockedSource {
        memory: crate::Memory::default(),
        view: Mutex::new(()),
    });
    let waiters = Arc::new(Waiters::default());
    install(db.clone(), &waiters).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (peer, mut reader) = connection();
    let (sent, accepted) = mpsc::channel();
    let source = db.clone();
    let runtime = waiters.clone();
    let completions = completed.clone();
    let caller = std::thread::spawn(move || {
        source.with_engine(|_| {
            assert!(runtime.scripts.executor.claim());
            runtime
                .scripts
                .executor
                .dispatch(
                    &runtime.clients,
                    peer,
                    Some(Permit::acquire(&runtime).unwrap()),
                    2,
                    completions,
                    wake,
                )
                .unwrap();
        });
        sent.send(()).unwrap();
    });
    accepted.recv_timeout(Duration::from_secs(3)).unwrap();
    caller.join().unwrap();
    let mut reply = [0; 5];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b":13\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let finished = completed.take();
        if !finished.is_empty() {
            assert_eq!(finished.len(), 1);
            assert!(matches!(finished[0].result, Ok(true)));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    drop(delivery);
    drop(waiters);
    while Arc::strong_count(&db) != 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[cfg(target_os = "linux")]
struct PlacedSource {
    memory: crate::Memory,
    entered: mpsc::Sender<Affinity>,
}
#[cfg(target_os = "linux")]
impl EngineSource for PlacedSource {
    type View<'a> = crate::Memory;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        self.entered.send(Affinity::capture().unwrap()).unwrap();
        run(&self.memory)
    }
}

#[cfg(target_os = "linux")]
#[test]
fn cold_worker_uses_the_binding_mask_instead_of_the_pinned_reactor_mask() {
    let binding = Affinity::capture().unwrap();
    let cpu = (0..libc::CPU_SETSIZE as usize)
        .find(|&cpu| unsafe { libc::CPU_ISSET(cpu, &binding.mask) })
        .unwrap();
    let (entered, observe) = mpsc::channel();
    let db = Arc::new(PlacedSource {
        memory: crate::Memory::default(),
        entered,
    });
    let waiters = Arc::new(Waiters::default());
    install(db.clone(), &waiters).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (peer, mut reader) = connection();
    let runtime = waiters.clone();
    let completions = completed.clone();
    let reactor = std::thread::spawn(move || {
        let mut pinned = binding;
        unsafe {
            libc::CPU_ZERO(&mut pinned.mask);
            libc::CPU_SET(cpu, &mut pinned.mask);
        }
        pinned.apply().unwrap();
        let current = Affinity::capture().unwrap();
        assert!(unsafe { libc::CPU_EQUAL(&pinned.mask, &current.mask) });
        assert!(runtime.scripts.executor.claim());
        runtime
            .scripts
            .executor
            .dispatch(
                &runtime.clients,
                peer,
                Some(Permit::acquire(&runtime).unwrap()),
                2,
                completions,
                wake,
            )
            .unwrap();
    });
    reactor.join().unwrap();
    let actual = observe.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(unsafe { libc::CPU_EQUAL(&binding.mask, &actual.mask) });
    let mut reply = [0; 5];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b":13\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let finished = completed.take();
        if !finished.is_empty() {
            assert_eq!(finished.len(), 1);
            assert!(matches!(finished[0].result, Ok(true)));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    drop(delivery);
    drop(waiters);
    while Arc::strong_count(&db) != 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
}
