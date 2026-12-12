use super::*;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

thread_local! {
    static PANIC_NEXT_WORKER: RefCell<Option<WorkerPanic>> = const { RefCell::new(None) };
}

pub(super) struct WorkerPanic {
    released: mpsc::Sender<()>,
    resume: mpsc::Receiver<()>,
    exited: mpsc::Sender<()>,
}

impl WorkerPanic {
    pub(super) fn before_unwind(&self) {
        let _ = self.released.send(());
        // A dropped sender also releases this wait if the test unwinds. A
        // timeout would let the worker escape the precise race window before
        // the asserting thread has observed it on a busy host.
        let _ = self.resume.recv();
    }
}

impl Drop for WorkerPanic {
    fn drop(&mut self) {
        let _ = self.exited.send(());
    }
}

pub(super) fn take_worker_panic() -> Option<WorkerPanic> {
    PANIC_NEXT_WORKER.with(|hook| hook.borrow_mut().take())
}

pub(super) fn connection() -> (Connection, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
    connection.rx = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n".to_vec();
    connection.buffered = true;
    (connection, reader)
}

#[test]
fn panicking_worker_disconnects_before_releasing_its_claim() {
    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let executor = &waiters.scripts.executor;
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let (released, ready) = mpsc::channel();
    let (resume, resume_worker) = mpsc::channel();
    let (exited, worker_exited) = mpsc::channel();
    PANIC_NEXT_WORKER.with(|hook| {
        assert!(
            hook.replace(Some(WorkerPanic {
                released,
                resume: resume_worker,
                exited,
            }))
            .is_none()
        );
    });

    install(db.clone(), &waiters).unwrap();
    let (peer, mut reader) = connection();
    assert!(executor.claim());
    executor
        .dispatch(
            &waiters.clients,
            peer,
            Some(Permit::acquire(&waiters).unwrap()),
            2,
            completed.clone(),
            wake.clone(),
            &unavailable_start,
        )
        .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(!executor.busy.load(Ordering::Acquire));
    let mut finished = completed.take();
    assert_eq!(finished.len(), 1);
    let failed = finished.pop().unwrap().into_finished();
    assert_eq!(failed.slot, 2);
    assert!(failed.result.is_err());
    assert!(!failed.connection.script_worker);
    assert!(!failed.connection.script_offload);
    assert!(delivery.take_ready().unwrap().contains(&2));

    // Keep the failed worker alive after release. Sending must already fail;
    // a success here would strand this task when the worker resumes unwinding.
    let (next, mut next_reader) = connection();
    assert!(executor.claim());
    assert!(
        executor
            .dispatch(
                &waiters.clients,
                next,
                Some(Permit::acquire(&waiters).unwrap()),
                3,
                completed.clone(),
                wake,
                &unavailable_start,
            )
            .is_err()
    );
    assert!(!executor.busy.load(Ordering::Acquire));
    assert!(completed.take().is_empty());
    assert_eq!(next_reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    drop(failed);
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert!(matches!(
        worker_exited.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    // A disconnected receive loop still needs its actual owner joined. Stop
    // must not wait for this paused unwind or manufacture a successful join.
    executor.request_stop().unwrap();
    resume.send(()).unwrap();
    worker_exited.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(executor.join().is_err());
    executor.request_stop().unwrap();
    assert!(executor.join().is_err());
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&waiters), 1);
}

#[test]
fn failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions() {
    for disconnected in [false, true] {
        let waiters = Waiters::default();
        let executor = &waiters.scripts.executor;
        if disconnected {
            let (sender, receiver) = mpsc::sync_channel(1);
            drop(receiver);
            assert!(executor.sender.set(sender).is_ok());
            assert!(executor.configuration.set(None).is_ok());
        }
        let mut delivery = Delivery::new(&waiters.channels, &waiters);
        let wake = delivery.notifier().unwrap();
        let waiting = crate::client::Record::new(91);
        waiters.clients.register(&waiting);
        waiting.wait(&wake, 19);
        let mut pause = waiters.clients.wait_for_worker(executor.busy.clone());
        let completed = Arc::<Completions>::default();
        let permit = Permit::acquire(&waiters).unwrap();
        let (peer, mut reader) = connection();
        assert!(executor.claim());
        assert!(!pause.poll());
        assert!(delivery.take_ready().unwrap().is_empty());
        let error = executor
            .dispatch(
                &waiters.clients,
                peer,
                Some(permit),
                2,
                completed.clone(),
                wake,
                &unavailable_start,
            )
            .unwrap_err();
        assert_eq!(
            error.kind(),
            if disconnected {
                io::ErrorKind::Other
            } else {
                io::ErrorKind::NotConnected
            }
        );
        assert!(!executor.busy.load(Ordering::Acquire));
        assert!(pause.poll());
        assert!(delivery.take_ready().unwrap().contains(&19));
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        assert!(completed.take().is_empty());
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
        assert_eq!(executor.configured(), disconnected);
    }
}

#[test]
fn old_worker_unwind_does_not_release_a_later_claim() {
    struct Cleanup<'a> {
        executor: &'a Executor,
        resume: Option<mpsc::Sender<()>>,
    }
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            drop(self.resume.take());
            let _ = self.executor.request_stop();
            let _ = self.executor.join();
        }
    }

    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let executor = &waiters.scripts.executor;
    let (released, ready) = mpsc::channel();
    let (resume, resume_worker) = mpsc::channel();
    let (exited, worker_exited) = mpsc::channel();
    let mut cleanup = Cleanup {
        executor,
        resume: Some(resume),
    };
    PANIC_NEXT_WORKER.with(|hook| {
        assert!(
            hook.replace(Some(WorkerPanic {
                released,
                resume: resume_worker,
                exited,
            }))
            .is_none()
        );
    });
    install(db, &waiters).unwrap();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let completed = Arc::<Completions>::default();
    let (connection, mut peer) = connection();
    assert!(executor.claim());
    super::ownership_tests::dispatch_existing(
        executor,
        &waiters.clients,
        connection,
        Some(Permit::acquire(&waiters).unwrap()),
        2,
        completed.clone(),
        delivery.notifier().unwrap(),
    )
    .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    let finished = completed.take();
    assert_eq!(finished.len(), 1);
    // The first worker is paused after release but before its Task locals
    // unwind. A second generation can already own this same busy flag.
    assert!(executor.claim());
    cleanup.resume.take().unwrap().send(()).unwrap();
    worker_exited.recv_timeout(Duration::from_secs(3)).unwrap();
    executor.request_stop().unwrap();
    assert!(executor.join().is_err());
    assert!(
        executor.busy.load(Ordering::Acquire),
        "LUA_TASK_OWNER_BAD_GENERATION old-unwind-cleared-new-claim"
    );
    executor.release(&waiters.clients);
    assert!(completed.take().is_empty());
    drop(finished);
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
}

pub(super) fn admit_to_reactor(
    listener: &TcpListener,
    sender: &mpsc::Sender<(TcpStream, Permit)>,
    wake: &mut crate::admission::WakeStream,
    waiters: &Waiters,
) -> TcpStream {
    let reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    reader
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let socket = listener.accept().unwrap().0;
    sender
        .send((socket, Permit::acquire(waiters).unwrap()))
        .unwrap();
    wake.write_all(&[1]).unwrap();
    reader
}

pub(super) fn request(reader: &mut TcpStream, wire: &[u8], expected: &[u8]) {
    reader.write_all(wire).unwrap();
    let mut reply = vec![0; expected.len()];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(reply, expected);
}

#[test]
fn failed_dispatch_keeps_reactor_connections_alive() {
    const PING: &[u8] = b"*1\r\n$4\r\nPING\r\n";
    const EVAL: &[u8] = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n";
    const SET: &[u8] = b"*3\r\n$3\r\nSET\r\n$5\r\nalive\r\n$3\r\nyes\r\n";
    const GET: &[u8] = b"*2\r\n$3\r\nGET\r\n$5\r\nalive\r\n";

    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let (worker_sender, worker_receiver) = mpsc::sync_channel(1);
    drop(worker_receiver);
    assert!(waiters.scripts.executor.sender.set(worker_sender).is_ok());
    assert!(waiters.scripts.executor.configuration.set(None).is_ok());
    let (sender, receiver) = mpsc::channel();
    let (mut wake, source) = crate::admission::wake_pair().unwrap();
    source.set_nonblocking(true).unwrap();
    let (initialized, ready) = mpsc::channel();
    let backend = db.clone();
    let shared = waiters.clone();
    let reactor = std::thread::spawn(move || {
        crate::reactor::run(
            crate::admission::Source::Assigned(source, receiver),
            &*backend,
            &shared.channels,
            &shared,
            2,
            false,
            &unavailable_start,
            || initialized.send(()).map_err(io::Error::other),
        )
    });
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut ordinary = admit_to_reactor(&listener, &sender, &mut wake, &waiters);
    request(&mut ordinary, PING, b"+PONG\r\n");
    assert!(waiters.scripts.executor.configured());

    let mut failed = admit_to_reactor(&listener, &sender, &mut wake, &waiters);
    failed.write_all(EVAL).unwrap();
    assert_eq!(failed.read(&mut [0]).unwrap(), 0);
    // Round trips on the existing connection also establish that dispatch
    // finished releasing its claim after it closed the failed socket.
    request(&mut ordinary, SET, b"+OK\r\n");
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);

    // The installed owner remains disconnected; admission and the peer slot
    // must nevertheless remain reusable by ordinary connections.
    let mut replacement = admit_to_reactor(&listener, &sender, &mut wake, &waiters);
    request(&mut replacement, PING, b"+PONG\r\n");
    replacement.write_all(EVAL).unwrap();
    assert_eq!(replacement.read(&mut [0]).unwrap(), 0);
    request(&mut ordinary, GET, b"$3\r\nyes\r\n");
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);

    drop(sender);
    drop(wake);
    reactor.join().unwrap().unwrap();
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&waiters), 1);
}
