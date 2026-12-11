use super::*;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

thread_local! {
    static FAIL_NEXT_START: Cell<bool> = const { Cell::new(false) };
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
        let _ = self.resume.recv_timeout(Duration::from_secs(3));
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

pub(super) fn before_start() -> io::Result<()> {
    if FAIL_NEXT_START.replace(false) {
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "test-only Lua worker spawn failure",
        ))
    } else {
        Ok(())
    }
}

fn connection() -> (Connection, TcpStream) {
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
fn default_waiters_execute_lua_synchronously_without_an_offload_owner() {
    let waiters = Waiters::default();
    let db = crate::Memory::default();
    let (mut connection, mut reader) = connection();
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    assert!(!waiters.scripts.executor.configured());
    assert!(
        connection
            .step_with_session(&db, 0, false, &mut delivery, 2)
            .unwrap()
    );
    assert!(!connection.script_offload);
    assert!(!connection.script_worker);
    assert!(waiters.scripts.executor.sender.get().is_none());
    let mut reply = [0; 5];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b":13\r\n");
}

#[test]
fn failed_worker_start_retains_no_backend_or_runtime_owner() {
    let db = Arc::new(crate::Memory::default());
    let waiters = Arc::new(Waiters::default());
    let weak = Arc::weak_count(&waiters);
    assert!(!FAIL_NEXT_START.replace(true));
    let error = install(db.clone(), &waiters)
        .err()
        .expect("injected start failure");
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&waiters), 1);
    assert_eq!(Arc::weak_count(&waiters), weak);
    assert!(!waiters.scripts.executor.configured());
    assert!(waiters.scripts.executor.sender.get().is_none());
    assert!(!waiters.scripts.executor.busy.load(Ordering::Acquire));
}

#[test]
fn failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions() {
    for disconnected in [false, true] {
        let db = Arc::new(crate::Memory::default());
        let mut waiters = Waiters::default();
        waiters.scripts.executor.configure();
        let waiters = Arc::new(waiters);
        let executor = &waiters.scripts.executor;
        assert!(executor.configured());
        assert!(executor.sender.get().is_none());
        if disconnected {
            let (sender, receiver) = mpsc::sync_channel(1);
            drop(receiver);
            assert!(executor.sender.set(sender).is_ok());
        } else {
            assert!(!FAIL_NEXT_START.replace(true));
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
                &db,
                &waiters,
                peer,
                Some(permit),
                2,
                completed.clone(),
                wake.clone(),
            )
            .unwrap_err();
        assert_eq!(
            error.kind(),
            if disconnected {
                io::ErrorKind::Other
            } else {
                io::ErrorKind::WouldBlock
            }
        );
        assert!(!executor.busy.load(Ordering::Acquire));
        assert!(pause.poll());
        assert!(delivery.take_ready().unwrap().contains(&19));
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        assert!(completed.take().is_empty());
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
        assert_eq!(Arc::strong_count(&db), 1);
        assert_eq!(executor.sender.get().is_some(), disconnected);
        if disconnected {
            // A failed existing worker remains disconnected, never restarted.
            continue;
        }

        let (peer, mut reader) = connection();
        let permit = Permit::acquire(&waiters).unwrap();
        assert!(executor.claim());
        executor
            .dispatch(
                &db,
                &waiters,
                peer,
                Some(permit),
                2,
                completed.clone(),
                wake.clone(),
            )
            .unwrap();
        assert!(executor.sender.get().is_some());
        let mut reply = [0; 5];
        reader.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b":13\r\n");
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let finished = loop {
            let mut ready = completed.take();
            if let Some(finished) = ready.pop() {
                assert!(ready.is_empty());
                break finished;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        };
        assert_eq!(finished.slot, 2);
        assert!(matches!(finished.result, Ok(true)));
        assert!(!finished.connection.script_worker);
        assert!(!finished.connection.script_offload);
        drop(finished);
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
        drop(delivery);
        drop(waiters);
        while Arc::strong_count(&db) != 1 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
}

#[test]
fn panicking_worker_disconnects_before_releasing_its_claim() {
    let db = Arc::new(crate::Memory::default());
    let mut waiters = Waiters::default();
    waiters.scripts.executor.configure();
    let waiters = Arc::new(waiters);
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

    let (peer, mut reader) = connection();
    assert!(executor.claim());
    executor
        .dispatch(
            &db,
            &waiters,
            peer,
            Some(Permit::acquire(&waiters).unwrap()),
            2,
            completed.clone(),
            wake.clone(),
        )
        .unwrap();
    ready.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(!executor.busy.load(Ordering::Acquire));
    let mut finished = completed.take();
    assert_eq!(finished.len(), 1);
    let failed = finished.pop().unwrap();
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
                &db,
                &waiters,
                next,
                Some(Permit::acquire(&waiters).unwrap()),
                3,
                completed.clone(),
                wake,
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

    resume.send(()).unwrap();
    worker_exited.recv_timeout(Duration::from_secs(3)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while Arc::strong_count(&db) != 1 || Arc::strong_count(&waiters) != 1 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
}
