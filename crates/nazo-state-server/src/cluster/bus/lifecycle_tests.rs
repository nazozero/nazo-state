//! Candidate-only ownership oracles. Gates establish order; no sleep is proof
//! of completion. Cleanup releases gates and really joins before assertions.
use super::Owner;
use std::{
    cell::RefCell,
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);
impl Gate {
    fn wait(&self) {
        let (lock, changed) = &*self.0;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = changed.wait(open).unwrap();
        }
    }
    fn open(&self) {
        let (lock, changed) = &*self.0;
        *lock.lock().unwrap() = true;
        changed.notify_all();
    }
}

struct Exit {
    entered: mpsc::Sender<()>,
    release: Gate,
    finished: Arc<AtomicBool>,
    self_join: Option<(Arc<Owner>, mpsc::Sender<bool>)>,
}
impl Drop for Exit {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        self.release.wait();
        if let Some((owner, result)) = &self.self_join {
            let _ = result.send(owner.join().is_err());
        }
        self.finished.store(true, Ordering::Release);
    }
}
thread_local! {
    static EXIT: RefCell<Option<Exit>> = const { RefCell::new(None) };
}

struct Cleanup {
    owner: Arc<Owner>,
    gates: Vec<Gate>,
    joins: Vec<JoinHandle<io::Result<()>>>,
}
impl Cleanup {
    fn new() -> Self {
        Self {
            owner: Arc::default(),
            gates: Vec::new(),
            joins: Vec::new(),
        }
    }
    fn finish(&mut self) -> (io::Result<()>, Vec<bool>) {
        for gate in &self.gates {
            gate.open();
        }
        self.owner.request_stop();
        let result = self.owner.join();
        let joins = self
            .joins
            .drain(..)
            .map(|join| join.join().is_ok_and(|r| r.is_ok()))
            .collect();
        (result, joins)
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn terminal_entered(owner: &Owner) -> bool {
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if matches!(
            owner.terminal.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ) {
            return true;
        }
        thread::yield_now();
    }
    false
}

fn worker(owner: &Owner, run: impl FnOnce() + Send + 'static) -> io::Result<()> {
    owner.spawn(|| super::super::spawn_worker("nazo-cluster-owner-test", run).map(Some))
}

#[test]
fn every_worker_and_concurrent_terminal_callers_wait_for_real_tls() {
    let mut cleanup = Cleanup::new();
    let (entered, ready) = mpsc::channel();
    let mut finished = Vec::new();
    for _ in 0..3 {
        let gate = Gate::default();
        cleanup.gates.push(gate.clone());
        let done = Arc::new(AtomicBool::new(false));
        finished.push(done.clone());
        let entered = entered.clone();
        worker(&cleanup.owner, move || {
            EXIT.with(|exit| {
                *exit.borrow_mut() = Some(Exit {
                    entered,
                    release: gate,
                    finished: done,
                    self_join: None,
                });
            })
        })
        .unwrap();
    }
    for _ in 0..3 {
        ready.recv_timeout(WAIT).unwrap();
    }
    let (returned, results) = mpsc::channel();
    for _ in 0..2 {
        let owner = cleanup.owner.clone();
        let returned = returned.clone();
        cleanup.joins.push(thread::spawn(move || {
            let result = owner.join();
            let _ = returned.send(());
            result
        }));
    }
    let waiting = terminal_entered(&cleanup.owner);
    let returned_early = results.try_recv().is_ok();
    let (result, joined) = cleanup.finish();
    assert!(waiting && !returned_early);
    assert!(result.is_ok() && joined == [true, true]);
    assert!(finished.iter().all(|done| done.load(Ordering::Acquire)));
    assert!(cleanup.owner.registry.lock().unwrap().workers.is_empty());
    assert!(cleanup.owner.join().is_ok());
}

#[test]
fn body_and_tls_reentry_cannot_wait_on_their_own_native_join() {
    let mut cleanup = Cleanup::new();
    let gate = Gate::default();
    cleanup.gates.push(gate.clone());
    let (entered, ready) = mpsc::channel();
    let (report, reports) = mpsc::channel();
    let owner = cleanup.owner.clone();
    worker(&cleanup.owner, move || {
        let _ = report.send(owner.join().is_err());
        EXIT.with(|exit| {
            *exit.borrow_mut() = Some(Exit {
                entered,
                release: gate,
                finished: Arc::new(AtomicBool::new(false)),
                self_join: Some((owner, report)),
            })
        });
    })
    .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let owner = cleanup.owner.clone();
    cleanup.joins.push(thread::spawn(move || owner.join()));
    let waiting = terminal_entered(&cleanup.owner);
    let (result, joined) = cleanup.finish();
    let body = reports.recv_timeout(WAIT).unwrap();
    let tls = reports.recv_timeout(WAIT).unwrap();
    assert!(waiting && body && tls && result.is_ok() && joined == [true]);
}

#[test]
fn panic_and_poison_keep_all_handles_and_drop_payload_after_native_joins() {
    struct Payload {
        owner: Arc<Owner>,
        finished: Arc<AtomicBool>,
        dropped: Arc<AtomicBool>,
        report: mpsc::Sender<bool>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Release);
            let all_exited = self.finished.load(Ordering::Acquire);
            let reentered = self.owner.join().is_err();
            let _ = self.report.send(all_exited && reentered);
        }
    }
    let mut cleanup = Cleanup::new();
    let gate = Gate::default();
    cleanup.gates.push(gate.clone());
    let (entered, ready) = mpsc::channel();
    let finished = Arc::new(AtomicBool::new(false));
    let dropped = Arc::new(AtomicBool::new(false));
    let (report, reports) = mpsc::channel();
    let payload = Payload {
        owner: cleanup.owner.clone(),
        finished: finished.clone(),
        dropped: dropped.clone(),
        report,
    };
    // The panic precedes a still-blocked native/TLS join in registry order.
    worker(&cleanup.owner, move || std::panic::panic_any(payload)).unwrap();
    let done = finished.clone();
    worker(&cleanup.owner, move || {
        EXIT.with(|exit| {
            *exit.borrow_mut() = Some(Exit {
                entered,
                release: gate,
                finished: done,
                self_join: None,
            })
        })
    })
    .unwrap();
    ready.recv_timeout(WAIT).unwrap();
    let registry_poison = catch_unwind(AssertUnwindSafe(|| {
        let _guard = cleanup.owner.registry.lock().unwrap();
        panic!("cluster registry poison oracle");
    }));
    let terminal_poison = catch_unwind(AssertUnwindSafe(|| {
        let _guard = cleanup.owner.terminal.lock().unwrap();
        panic!("cluster terminal poison oracle");
    }));
    let owner = cleanup.owner.clone();
    cleanup.joins.push(thread::spawn(move || owner.join()));
    let deadline = Instant::now() + WAIT;
    let waiting_on_later = loop {
        let registry = cleanup
            .owner
            .registry
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let waiting = registry
            .workers
            .first()
            .is_some_and(|worker| worker.panic.is_some())
            && registry
                .workers
                .get(1)
                .is_some_and(|worker| worker.handle.is_none());
        drop(registry);
        if waiting || Instant::now() >= deadline {
            break waiting;
        }
        thread::yield_now();
    };
    // The first panic has been retained and the later handle taken for join;
    // its TLS gate remains closed. A destructor marker precedes payload reentry.
    let dropped_before_release = dropped.load(Ordering::Acquire);
    let tls_finished_before_release = finished.load(Ordering::Acquire);
    let (result, _) = cleanup.finish();
    let payload_after_threads = reports.recv_timeout(WAIT).unwrap();
    assert!(registry_poison.is_err() && terminal_poison.is_err());
    assert!(waiting_on_later && !dropped_before_release && !tls_finished_before_release);
    assert!(result.is_err() && cleanup.owner.join().is_err());
    assert!(payload_after_threads);
    assert!(cleanup.owner.registry.is_poisoned() && cleanup.owner.terminal.is_poisoned());
    assert!(
        cleanup
            .owner
            .registry
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .workers
            .is_empty()
    );
}

#[test]
fn permanent_stop_during_startup_rollback_cannot_be_reopened() {
    let mut cleanup = Cleanup::new();
    let gate = Gate::default();
    cleanup.gates.push(gate.clone());
    let finished = Arc::new(AtomicBool::new(false));
    let done = finished.clone();
    let (entered, ready) = mpsc::channel();
    let (wake, _reader) = crate::admission::wake_pair().unwrap();
    let mut startup = cleanup.owner.begin_start(wake).unwrap();
    startup
        .spawn("nazo-cluster-accept", move || {
            EXIT.with(|exit| {
                *exit.borrow_mut() = Some(Exit {
                    entered,
                    release: gate,
                    finished: done,
                    self_join: None,
                });
            });
        })
        .unwrap();
    let failed = super::super::launch_tests::reject_next("nazo-cluster-gossip", || {
        startup.spawn("nazo-cluster-gossip", || {})
    });
    drop(startup);
    ready.recv_timeout(WAIT).unwrap();
    let owner = cleanup.owner.clone();
    cleanup
        .joins
        .push(thread::spawn(move || owner.rollback_start()));
    let deadline = Instant::now() + WAIT;
    let rollback_waiting = loop {
        let registry = cleanup.owner.registry.lock().unwrap();
        let waiting = registry
            .workers
            .first()
            .is_some_and(|worker| worker.handle.is_none());
        drop(registry);
        if waiting || Instant::now() >= deadline {
            break waiting;
        }
        thread::yield_now();
    };
    // Rollback has taken the real handle while its TLS gate is still closed.
    // This permanent request must win over rollback's later clean reset.
    cleanup.owner.request_stop();
    cleanup.gates[0].open();
    let rollback = cleanup.joins.pop().unwrap().join();
    let remained_closed = cleanup.owner.check().is_err();
    let (wake, _retry_reader) = crate::admission::wake_pair().unwrap();
    let retry_rejected = cleanup.owner.begin_start(wake).is_err();
    // Observe the closed state before supplemental terminal cleanup can mask it.
    let (joined, _) = cleanup.finish();
    assert!(failed.is_err() && rollback_waiting);
    assert!(rollback.is_ok_and(|result| result.is_ok()) && joined.is_ok());
    assert!(remained_closed && retry_rejected && finished.load(Ordering::Acquire));
}

#[test]
fn rejected_and_terminal_launches_never_detach_or_publish_new_workers() {
    let mut cleanup = Cleanup::new();
    let active = Arc::new(AtomicUsize::new(0));
    worker(&cleanup.owner, || {}).unwrap();
    let failed = super::super::launch_tests::reject_next("nazo-cluster-link", || {
        cleanup
            .owner
            .spawn(|| super::super::spawn_incoming(super::Launcher::untracked(), &active, || {}))
    });
    let retained = cleanup.owner.registry.lock().unwrap().workers.len();
    cleanup.owner.request_stop();
    let attempted = AtomicBool::new(false);
    let late = cleanup.owner.spawn(|| {
        attempted.store(true, Ordering::Release);
        super::super::spawn_incoming(super::Launcher::untracked(), &active, || {})
    });
    let (result, _) = cleanup.finish();
    assert!(failed.is_err() && late.is_err() && result.is_ok());
    assert_eq!(retained, 1);
    assert_eq!(active.load(Ordering::Acquire), 0);
    assert!(!attempted.load(Ordering::Acquire));
}
