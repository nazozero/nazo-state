use super::*;
use std::cell::RefCell;
use std::io::Read;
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
