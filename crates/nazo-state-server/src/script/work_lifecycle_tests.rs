use super::*;

#[test]
fn duplicate_installation_preserves_the_original_store_and_runtime_lifetime() {
    let original = Arc::new(crate::Memory::default());
    let other = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(original.clone(), &waiters).unwrap();
    assert!(install(other.clone(), &waiters).is_err());
    let executor = &waiters.scripts.executor;
    assert!(executor.configured());
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (mut peer, mut reader) = connection();
    let body = "return redis.call('INCR', 'owner')";
    peer.rx = format!(
        "*3\r\n$4\r\nEVAL\r\n${}\r\n{body}\r\n$1\r\n0\r\n",
        body.len()
    )
    .into_bytes();
    assert!(executor.claim());
    executor
        .dispatch(
            &waiters.clients,
            peer,
            Some(Permit::acquire(&waiters).unwrap()),
            2,
            completed.clone(),
            wake,
        )
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut finished = loop {
        let mut batch = completed.take();
        if !batch.is_empty() {
            assert_eq!(batch.len(), 1);
            break batch.pop().unwrap();
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    };
    assert!(matches!(finished.result, Ok(true)));
    assert!(
        finished
            .connection
            .step_with_session(&*original, 0, false, &mut delivery, finished.slot)
            .unwrap()
    );
    let mut reply = [0; 4];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b":1\r\n");
    assert_eq!(
        original
            .get(b"owner", |value| {
                value.map(|bytes| nazo_state::native::decode_string(bytes).unwrap().to_vec())
            })
            .unwrap(),
        Some(b"1".to_vec())
    );
    assert!(other.get(b"owner", |value| value.is_none()).unwrap());
    drop(finished);
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(delivery);
    drop(waiters);
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&original) != 1 || Arc::strong_count(&other) != 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
}

#[cfg(target_os = "linux")]
fn current_cpus() -> io::Result<Vec<usize>> {
    let mut mask: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&mask), &mut mask) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((0..libc::CPU_SETSIZE as usize)
        .filter(|&cpu| unsafe { libc::CPU_ISSET(cpu, &mask) })
        .collect())
}

#[cfg(target_os = "linux")]
#[derive(Debug)]
enum WorkerReport {
    Entered {
        tid: libc::pid_t,
        cpus: io::Result<Vec<usize>>,
    },
    Exited,
}

#[cfg(target_os = "linux")]
struct ObservedSource {
    store: crate::Memory,
    reports: mpsc::Sender<WorkerReport>,
}

#[cfg(target_os = "linux")]
impl EngineSource for ObservedSource {
    type View<'a>
        = crate::Memory
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let worker = std::thread::current().name() == Some("nazo-lua");
        if worker {
            let _ = self.reports.send(WorkerReport::Entered {
                tid: unsafe { libc::gettid() },
                cpus: current_cpus(),
            });
        }
        let result = run(&self.store);
        if worker {
            let _ = self.reports.send(WorkerReport::Exited);
        }
        result
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_worker_keeps_runtime_affinity_after_the_first_reactor_is_pinned() {
    const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
    const GET: &[u8] = b"*2\r\n$3\r\nGET\r\n$15\r\nworker-affinity\r\n";
    let runtime_cpus = current_cpus().unwrap();
    let &reactor_cpu = runtime_cpus.first().expect("nonempty runtime affinity");
    let (reports, observed) = mpsc::channel();
    let source = Arc::new(ObservedSource {
        store: crate::Memory::default(),
        reports,
    });
    let weak_source = Arc::downgrade(&source);
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    // This is the same installation entry point used during runtime::bind,
    // before admission pins any reactor. Only the new reactor thread is pinned.
    install(source.clone(), &waiters).unwrap();
    let (sender, receiver) = mpsc::channel();
    let (mut wake, incoming) = crate::admission::wake_pair().unwrap();
    incoming.set_nonblocking(true).unwrap();
    let (initialized, ready) = mpsc::channel();
    let backend = source.clone();
    let shared = waiters.clone();
    let reactor = std::thread::Builder::new()
        .name("affinity-oracle-reactor".into())
        .spawn(move || {
            let mut narrowed: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            unsafe { libc::CPU_SET(reactor_cpu, &mut narrowed) };
            assert_eq!(
                unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&narrowed), &narrowed) },
                0,
                "{}",
                io::Error::last_os_error()
            );
            backend.with_engine(|db| {
                crate::reactor::run(
                    crate::admission::Source::Assigned(incoming, receiver),
                    db,
                    &shared.channels,
                    &shared,
                    5,
                    false,
                    || {
                        initialized
                            .send((unsafe { libc::gettid() }, current_cpus()?))
                            .map_err(io::Error::other)
                    },
                )
            })
        })
        .unwrap();
    let (reactor_tid, reactor_cpus) = ready.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(reactor_cpus, [reactor_cpu]);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = admit_to_reactor(&listener, &sender, &mut wake, &waiters);
    request(&mut ordinary, PING, b"+PONG\r\n");
    let mut scripted: Vec<_> = (0..4)
        .map(|_| admit_to_reactor(&listener, &sender, &mut wake, &waiters))
        .collect();
    let body = "return redis.call('INCR', KEYS[1])";
    let eval = format!(
        "*4\r\n$4\r\nEVAL\r\n${}\r\n{body}\r\n$1\r\n1\r\n$15\r\nworker-affinity\r\n",
        body.len()
    );
    for expected in [1u8..=4, 5..=8] {
        // Queue all four first calls before waiting for any reply. The warm
        // repetition must retain the same execution owner and atomic key state.
        for reader in &mut scripted {
            reader.write_all(eval.as_bytes()).unwrap();
        }
        let mut values = Vec::new();
        for reader in &mut scripted {
            let mut reply = [0; 4];
            reader.read_exact(&mut reply).unwrap();
            assert_eq!(reply[0], b':');
            assert_eq!(&reply[2..], b"\r\n");
            values.push(reply[1] - b'0');
        }
        values.sort_unstable();
        assert_eq!(values, expected.collect::<Vec<_>>());
        request(&mut ordinary, PING, b"+PONG\r\n");
    }
    request(&mut ordinary, GET, b"$1\r\n8\r\n");
    let WorkerReport::Entered { tid, cpus } =
        observed.recv_timeout(Duration::from_secs(3)).unwrap()
    else {
        panic!("execution owner exited before it entered its engine view");
    };
    let worker_cpus = cpus.unwrap();
    assert_ne!(tid, reactor_tid);
    assert_eq!(worker_cpus, runtime_cpus);
    assert!(matches!(
        observed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    eprintln!(
        "lua affinity oracle: runtime={runtime_cpus:?} reactor={reactor_cpus:?} worker={worker_cpus:?} multiple_cpus={}",
        runtime_cpus.len() > 1
    );
    assert_eq!(current_cpus().unwrap(), runtime_cpus);
    drop(scripted);
    drop(ordinary);
    drop(sender);
    drop(wake);
    reactor.join().unwrap().unwrap();
    // The reactor can exit before the worker drops its last Completions Arc.
    // Clearing busy precedes that Task tail, so wait for the permits as well.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while waiters.scripts.executor.busy.load(Ordering::Acquire)
        || waiters.clients.active.load(Ordering::Acquire) != 0
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    drop(waiters);
    assert!(matches!(
        observed.recv_timeout(Duration::from_secs(3)).unwrap(),
        WorkerReport::Exited
    ));
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&source) != 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert!(weak_waiters.upgrade().is_none());
    drop(source);
    assert!(weak_source.upgrade().is_none());
}
