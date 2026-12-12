use super::*;
use crate::engine::{EngineSource, Persisted, PersistedView};
use std::{
    fs,
    path::PathBuf,
    sync::{Barrier, mpsc},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const STILL_RUNNING: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);
impl Gate {
    fn wait(&self) {
        let (open, timeout) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap(), TIMEOUT, |open| !*open)
            .unwrap();
        assert!(
            *open && !timeout.timed_out(),
            "worker release was not delivered"
        );
    }
    fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "nazo-shutdown-owner-{}-{nonce}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn source(&self) -> PathBuf {
        self.0.join("native")
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct HeldSource {
    inner: Persisted<true>,
    before: Option<Arc<Gate>>,
    after: Option<Arc<Gate>>,
    entered: mpsc::Sender<()>,
    returned: mpsc::Sender<()>,
}
impl EngineSource for HeldSource {
    type View<'a>
        = PersistedView<'a, true>
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        self.entered.send(()).unwrap();
        if let Some(gate) = &self.before {
            gate.wait();
        }
        let result = self.inner.with_engine(run);
        self.returned.send(()).unwrap();
        if let Some(gate) = &self.after {
            gate.wait();
        }
        result
    }
}
fn source(
    directory: &Directory,
    before: Option<Arc<Gate>>,
    after: Option<Arc<Gate>>,
) -> (Arc<HeldSource>, mpsc::Receiver<()>, mpsc::Receiver<()>) {
    let (entered, entering) = mpsc::channel();
    let (returned, returning) = mpsc::channel();
    (
        Arc::new(HeldSource {
            inner: Persisted::open(directory.source(), 1, false).unwrap(),
            before,
            after,
            entered,
            returned,
        }),
        entering,
        returning,
    )
}
fn command(shared: &Waiters, words: &[&[u8]]) -> (io::Result<Option<Wait>>, Vec<u8>) {
    let mut bytes = Vec::new();
    let spans = words
        .iter()
        .map(|word| {
            let start = bytes.len();
            bytes.extend_from_slice(word);
            (start, bytes.len())
        })
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    let result = shared
        .shutdown
        .command(shared, Args::from_spans(&bytes, &spans), &mut out);
    (result, out)
}
fn start(shared: &Waiters, words: &[&[u8]]) -> Wait {
    let (result, out) = command(shared, words);
    assert!(out.is_empty(), "unexpected reply: {out:?}");
    result.unwrap().expect("shutdown attempt")
}
fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "owner did not reach checkpoint");
        std::thread::yield_now();
    }
}

#[test]
fn unused_queries_abort_and_permanent_stop_do_not_initialize_an_owner() {
    let shared = Arc::<Waiters>::default();
    let db = Arc::new(crate::memory::Memory::new(1));
    bind(&db, &shared).unwrap();
    for _ in 0..4 {
        assert!(!shared.shutdown.finishing());
        assert!(shared.shutdown.info().is_empty());
    }
    let (aborted, out) = command(&shared, &[b"SHUTDOWN", b"ABORT"]);
    assert!(aborted.unwrap().is_none());
    assert_eq!(out, b"-ERR No shutdown in progress.\r\n");
    assert!(shared.shutdown.owner.get().is_none());

    for _ in 0..4 {
        shared.shutdown.request_stop();
        shared.shutdown.join().unwrap();
        assert!(!shared.shutdown.finishing());
        assert!(shared.shutdown.info().is_empty());
        assert!(!shared.shutdown.stopped());
        assert!(shared.shutdown.owner.get().is_none());
    }
    let (late, out) = command(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    assert_eq!(late.err().unwrap().kind(), io::ErrorKind::NotConnected);
    assert!(out.is_empty());
    assert!(shared.shutdown.owner.get().is_none());
}

#[test]
fn stop_winning_before_first_publication_rejects_the_in_flight_command() {
    let directory = Directory::new();
    let (db, entered, _returned) = source(&directory, None, None);
    let backend = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    bind(&db, &shared).unwrap();
    let release = Arc::<Gate>::default();
    let gate = release.clone();
    let (created, creating) = mpsc::channel();
    *shared.shutdown.before_publish.lock().unwrap() = Some(Box::new(move || {
        created.send(()).unwrap();
        gate.wait();
    }));
    let caller = {
        let shared = shared.clone();
        std::thread::spawn(move || command(&shared, &[b"SHUTDOWN", b"NOSAVE"]))
    };
    creating.recv_timeout(TIMEOUT).unwrap();
    assert!(shared.shutdown.owner.get().is_some());
    assert_eq!(
        shared.shutdown.publication.load(Ordering::Acquire),
        OWNER_IDLE
    );

    // The command already has its allocation, but has not published an owner
    // that can create a worker. Neither stop nor join needs that caller to run.
    shared.shutdown.request_stop();
    shared.shutdown.join().unwrap();
    assert!(!shared.shutdown.stopped());
    assert!(shared.shutdown.owner().recover().worker.is_none());
    drop(db);
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());

    release.open();
    let (result, out) = caller.join().unwrap();
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::NotConnected);
    assert!(out.is_empty());
    assert!(entered.try_recv().is_err());
    let state = shared.shutdown.owner().recover();
    assert!(state.active.is_none() && state.pending.is_none() && state.worker.is_none());
    assert_eq!(shared.shutdown.generation.load(Ordering::Relaxed), 0);
}

#[test]
fn join_finishes_closing_while_the_first_stopper_is_paused_after_its_swap() {
    let directory = Directory::new();
    let execution_release = Arc::<Gate>::default();
    let (db, entered, _returned) = source(&directory, Some(execution_release.clone()), None);
    let backend = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    bind(&db, &shared).unwrap();
    let attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    entered.recv_timeout(TIMEOUT).unwrap();

    let stop_release = Arc::<Gate>::default();
    let gate = stop_release.clone();
    let (claimed, claiming) = mpsc::channel();
    *shared.shutdown.after_close.lock().unwrap() = Some(Box::new(move || {
        claimed.send(()).unwrap();
        gate.wait();
    }));
    let stopper = {
        let shutdown = shared.shutdown.clone();
        std::thread::spawn(move || shutdown.request_stop())
    };
    claiming.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        shared.shutdown.publication.load(Ordering::Acquire),
        OWNER_CLOSED
    );
    assert!(!shared.shutdown.owner().lock().closed);

    let (joined, joining) = mpsc::channel();
    let joiner = {
        let shutdown = shared.shutdown.clone();
        std::thread::spawn(move || joined.send(shutdown.join()).unwrap())
    };
    until(|| shared.shutdown.owner().recover().closed);
    assert_eq!(attempt.0.phase.load(Ordering::Acquire), CANCELLED);
    assert!(matches!(
        joining.recv_timeout(STILL_RUNNING),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    drop(db);
    assert!(backend.upgrade().is_some());
    execution_release.open();
    joining.recv_timeout(TIMEOUT).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    assert!(!shared.shutdown.stopped());

    // The first stopper is still paused. Its later completion is idempotent
    // and cannot be the reason that the independent join above returned.
    stop_release.open();
    stopper.join().unwrap();
    shared.shutdown.join().unwrap();
}

#[test]
fn stopped_does_not_release_native_lease_or_complete_concurrent_joins() {
    let directory = Directory::new();
    let release = Arc::<Gate>::default();
    let (db, entered, returned) = source(&directory, None, Some(release.clone()));
    let backend = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    bind(&db, &shared).unwrap();
    let attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE", b"NOW"]);
    entered.recv_timeout(TIMEOUT).unwrap();
    returned.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(attempt.0.phase.load(Ordering::Acquire), STOPPED);
    assert!(shared.shutdown.stopped());
    drop(db);
    assert!(backend.upgrade().is_some());
    assert!(Persisted::<true>::open(directory.source(), 1, false).is_err());

    let ready = Arc::new(Barrier::new(3));
    let (done, completions) = mpsc::channel();
    let joiners = (0..2)
        .map(|_| {
            let shutdown = shared.shutdown.clone();
            let ready = ready.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                ready.wait();
                done.send(shutdown.join()).unwrap();
            })
        })
        .collect::<Vec<_>>();
    ready.wait();
    assert!(matches!(
        completions.recv_timeout(STILL_RUNNING),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert!(Persisted::<true>::open(directory.source(), 1, false).is_err());
    release.open();
    for _ in 0..2 {
        completions.recv_timeout(TIMEOUT).unwrap().unwrap();
    }
    for joiner in joiners {
        joiner.join().unwrap();
    }
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    shared.shutdown.request_stop();
    shared.shutdown.join().unwrap();
    let (late, _) = command(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    assert_eq!(late.err().unwrap().kind(), io::ErrorKind::NotConnected);
}

#[cfg(feature = "replication")]
#[test]
fn abort_retires_execution_before_one_queued_successor_and_stop_cancels_pending() {
    for cancel_pending in [false, true] {
        let directory = Directory::new();
        let db = Arc::new(Persisted::<true>::open(directory.source(), 1, false).unwrap());
        let backend = Arc::downgrade(&db);
        let shared = Arc::<Waiters>::default();
        let waiters = Arc::downgrade(&shared);
        let old_release = Arc::<Gate>::default();
        let finishing_release = Arc::<Gate>::default();
        let (entered, executions) = mpsc::channel();
        let (cancelled, cancellations) = mpsc::channel();
        let (completed, completions) = mpsc::channel();
        let worker_backend = backend.clone();
        let old = old_release.clone();
        let finishing = finishing_release.clone();
        assert!(
            shared
                .shutdown
                .execute
                .set(Arc::new(move |_, attempt| {
                    let db = worker_backend.upgrade().unwrap();
                    let shared = waiters.upgrade().unwrap();
                    let shutdown = &shared.shutdown;
                    assert!(shutdown.prepare(&shared, &attempt));
                    if attempt.generation == 1 {
                        assert!(shutdown.waiting(&attempt, Instant::now() + TIMEOUT));
                        entered.send((1, std::thread::current().id())).unwrap();
                        while !shutdown.cancelled(&attempt) {
                            std::thread::park();
                        }
                        cancelled.send(()).unwrap();
                        old.wait();
                        db.with_engine(|db| {
                            shared
                                .clients
                                .shutdown_resume(db, attempt.generation, false)
                        });
                        shutdown.finish(
                            &shared,
                            &attempt,
                            Err(io::Error::other("shutdown aborted")),
                        );
                    } else {
                        assert!(shutdown.start_finishing(&attempt));
                        entered
                            .send((attempt.generation, std::thread::current().id()))
                            .unwrap();
                        finishing.wait();
                        let result = db.with_engine(|db| {
                            shared.persistence.shutdown(db, &shared, false, false)
                        });
                        shutdown.finish(&shared, &attempt, result);
                        completed.send(()).unwrap();
                    }
                }))
                .is_ok()
        );

        let first = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
        let (_, worker) = executions.recv_timeout(TIMEOUT).unwrap();
        let (aborted, out) = command(&shared, &[b"SHUTDOWN", b"ABORT"]);
        assert!(aborted.unwrap().is_none());
        assert_eq!(out, resp::OK);
        cancellations.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(first.0.phase.load(Ordering::Acquire), CANCELLED);
        let retired = Arc::downgrade(&first.0);
        drop(first);
        let next = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
        assert!(matches!(
            executions.recv_timeout(STILL_RUNNING),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(
            shared
                .shutdown
                .owner()
                .lock()
                .worker
                .as_ref()
                .unwrap()
                .thread
                .id(),
            worker
        );
        assert!(backend.upgrade().is_some());
        if cancel_pending {
            drop(db);
            shared.shutdown.request_stop();
            assert_eq!(next.0.phase.load(Ordering::Acquire), CANCELLED);
            old_release.open();
        } else {
            old_release.open();
            assert_eq!(executions.recv_timeout(TIMEOUT).unwrap(), (2, worker));
            drop(db);
            shared.shutdown.request_stop();
            assert_eq!(next.0.phase.load(Ordering::Acquire), FINISHING);
            finishing_release.open();
            completions.recv_timeout(TIMEOUT).unwrap();
        }
        shared.shutdown.join().unwrap();
        assert!(retired.upgrade().is_none());
        assert!(backend.upgrade().is_none());
        assert_eq!(shared.shutdown.stopped(), !cancel_pending);
        assert!(executions.try_recv().is_err());
        if cancel_pending {
            let pending = Arc::downgrade(&next.0);
            drop(next);
            assert!(pending.upgrade().is_none());
        }
        drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    }
}

#[test]
fn stop_during_preparing_cannot_be_overwritten_by_waiting_or_finishing() {
    let directory = Directory::new();
    let release = Arc::<Gate>::default();
    let (db, entered, returned) = source(&directory, Some(release.clone()), None);
    let backend = Arc::downgrade(&db);
    let shared = Arc::<Waiters>::default();
    bind(&db, &shared).unwrap();
    let attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    entered.recv_timeout(TIMEOUT).unwrap();
    shared.shutdown.request_stop();
    #[cfg(feature = "replication")]
    assert!(
        !shared
            .shutdown
            .waiting(&attempt.0, Instant::now() + TIMEOUT)
    );
    assert!(!shared.shutdown.start_finishing(&attempt.0));
    drop(db);
    release.open();
    returned.recv_timeout(TIMEOUT).unwrap();
    shared.shutdown.join().unwrap();
    assert_eq!(attempt.0.phase.load(Ordering::Acquire), CANCELLED);
    assert!(!shared.shutdown.stopped());
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
}

#[cfg(feature = "replication")]
#[test]
fn request_stop_wakes_a_waiting_worker_without_reporting_successful_shutdown() {
    let shared = Arc::<Waiters>::default();
    let waiters = Arc::downgrade(&shared);
    let source = Arc::new(crate::memory::Memory::new(1));
    let backend = Arc::downgrade(&source);
    let held = backend.clone();
    let (entered, entering) = mpsc::channel();
    let (cancelled, cancelling) = mpsc::channel();
    assert!(
        shared
            .shutdown
            .execute
            .set(Arc::new(move |_, attempt| {
                let _source = held.upgrade().unwrap();
                let shared = waiters.upgrade().unwrap();
                let shutdown = &shared.shutdown;
                assert!(shutdown.prepare(&shared, &attempt));
                assert!(shutdown.waiting(&attempt, Instant::now() + TIMEOUT));
                entered.send(()).unwrap();
                while !shutdown.cancelled(&attempt) {
                    std::thread::park();
                }
                cancelled.send(()).unwrap();
            }))
            .is_ok()
    );
    let attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    entering.recv_timeout(TIMEOUT).unwrap();
    drop(source);
    shared.shutdown.request_stop();
    cancelling.recv_timeout(TIMEOUT).unwrap();
    shared.shutdown.join().unwrap();
    assert_eq!(attempt.0.phase.load(Ordering::Acquire), CANCELLED);
    assert!(!shared.shutdown.stopped());
    assert!(backend.upgrade().is_none());
}

#[test]
fn failed_save_reuses_worker_without_retaining_source_while_idle() {
    let directory = Directory::new();
    let (db, entered, returned) = source(&directory, None, None);
    let shared = Arc::<Waiters>::default();
    let invalid = directory.0.join("file-not-directory");
    fs::write(&invalid, b"not a directory").unwrap();
    let mut options = shared.persistence.options();
    options.directory = invalid;
    shared.persistence.configure(options);
    bind(&db, &shared).unwrap();
    let mut worker = None;
    for generation in 1..=4 {
        let attempt = start(&shared, &[b"SHUTDOWN", b"SAVE", b"NOW"]);
        entered.recv_timeout(TIMEOUT).unwrap();
        returned.recv_timeout(TIMEOUT).unwrap();
        until(|| Arc::strong_count(&db) == 1);
        assert_eq!(attempt.0.generation, generation);
        assert_eq!(attempt.0.phase.load(Ordering::Acquire), CANCELLED);
        assert!(!shared.shutdown.stopped());
        let state = shared.shutdown.owner().lock();
        assert!(!state.closed && state.active.is_none() && state.pending.is_none());
        let current = state.worker.as_ref().unwrap().thread.id();
        assert_eq!(*worker.get_or_insert(current), current);
    }
    let last = start(&shared, &[b"SHUTDOWN", b"NOSAVE", b"NOW"]);
    entered.recv_timeout(TIMEOUT).unwrap();
    returned.recv_timeout(TIMEOUT).unwrap();
    shared.shutdown.join().unwrap();
    assert_eq!(last.0.phase.load(Ordering::Acquire), STOPPED);
    drop(db);
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
}

#[test]
fn self_join_fails_without_losing_another_callers_join_responsibility() {
    let shared = Arc::<Waiters>::default();
    let shutdown = Arc::downgrade(&shared.shutdown);
    let release = Arc::<Gate>::default();
    let gate = release.clone();
    let (entered, entering) = mpsc::channel();
    let (self_result, self_completion) = mpsc::channel();
    assert!(
        shared
            .shutdown
            .execute
            .set(Arc::new(move |_, _| {
                let shutdown = shutdown.upgrade().unwrap();
                entered.send(()).unwrap();
                gate.wait();
                self_result.send(shutdown.join()).unwrap();
            }))
            .is_ok()
    );
    let _attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    entering.recv_timeout(TIMEOUT).unwrap();
    let shutdown = shared.shutdown.clone();
    let (joined, joining) = mpsc::channel();
    let joiner = std::thread::spawn(move || joined.send(shutdown.join()).unwrap());
    until(|| shared.shutdown.owner().lock().joining);
    release.open();
    assert!(self_completion.recv_timeout(TIMEOUT).unwrap().is_err());
    joining.recv_timeout(TIMEOUT).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(shared.shutdown.owner().lock().worker.is_none());
    shared.shutdown.join().unwrap();
}

#[test]
fn poisoned_cold_owner_keeps_the_real_handle_and_remembers_join_failure() {
    let shared = Arc::<Waiters>::default();
    let shutdown = Arc::downgrade(&shared.shutdown);
    let source = Arc::new(crate::memory::Memory::new(1));
    let backend = Arc::downgrade(&source);
    let held = backend.clone();
    let release = Arc::<Gate>::default();
    let gate = release.clone();
    let (entered, entering) = mpsc::channel();
    assert!(
        shared
            .shutdown
            .execute
            .set(Arc::new(move |_, _| {
                let _source = held.upgrade().unwrap();
                let shutdown = shutdown.upgrade().unwrap();
                let _state = shutdown.owner().state.lock().unwrap();
                entered.send(()).unwrap();
                gate.wait();
                panic!("poison shutdown cold owner");
            }))
            .is_ok()
    );
    let _attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    entering.recv_timeout(TIMEOUT).unwrap();
    drop(source);
    release.open();
    assert!(shared.shutdown.join().is_err());
    assert!(shared.shutdown.owner().state.is_poisoned());
    assert!(shared.shutdown.owner().recover().worker.is_none());
    assert!(backend.upgrade().is_none());
    shared.shutdown.request_stop();
    assert!(shared.shutdown.join().is_err());
    assert!(!shared.shutdown.stopped());
}

#[test]
fn panic_payload_destructor_observes_joined_native_and_published_failure() {
    struct Payload {
        entered: mpsc::Sender<()>,
        release: Arc<Gate>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let _ = self.entered.send(());
            self.release.wait();
            panic!("controlled shutdown panic payload destructor");
        }
    }
    struct Release(Arc<Gate>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.open();
        }
    }
    let directory = Directory::new();
    let (db, _entered, _returned) = source(&directory, None, None);
    let backend = Arc::downgrade(&db);
    let held = backend.clone();
    let shared = Arc::<Waiters>::default();
    let release = Arc::<Gate>::default();
    let _cleanup = Release(release.clone());
    let checkpoint = release.clone();
    let (entered, entering) = mpsc::channel();
    let (owned, owning) = mpsc::channel();
    assert!(
        shared
            .shutdown
            .execute
            .set(Arc::new(move |_, _| {
                let _source = held.upgrade().unwrap();
                owned.send(()).unwrap();
                std::panic::panic_any(Payload {
                    entered: entered.clone(),
                    release: checkpoint.clone(),
                });
            }))
            .is_ok()
    );
    let _attempt = start(&shared, &[b"SHUTDOWN", b"NOSAVE"]);
    owning.recv_timeout(TIMEOUT).unwrap();
    drop(db);
    let (done, finished) = mpsc::channel();
    let shutdown = shared.shutdown.clone();
    let joiner = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shutdown.join()));
        let _ = done.send(result.is_err());
    });
    entering.recv_timeout(TIMEOUT).unwrap();
    {
        let state = shared.shutdown.owner().recover();
        assert!(!state.joining && state.worker.is_none() && state.join_failed);
        assert!(state.active.is_none() && state.pending.is_none());
    }
    assert!(backend.upgrade().is_none());
    drop(Persisted::<true>::open(directory.source(), 1, false).unwrap());
    assert!(shared.shutdown.join().is_err());
    release.open();
    assert!(finished.recv_timeout(TIMEOUT).unwrap());
    joiner.join().unwrap();
    assert!(shared.shutdown.join().is_err());
    assert!(!shared.shutdown.stopped());
}
