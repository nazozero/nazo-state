//! Terminal ownership controls only; the earlier FAILOVER protocol/lock oracles
//! remain unchanged. Tests use the real bind closure, source and standard join.
use super::*;
use crate::engine::{Engine, Memory};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    sync::{Condvar, Weak, mpsc},
    thread,
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(10);
thread_local! {
    static REJECT_SPAWN: Cell<bool> = const { Cell::new(false) };
    static EXIT: RefCell<Option<Exit>> = const { RefCell::new(None) };
}
pub(super) fn before_spawn() -> io::Result<()> {
    if REJECT_SPAWN.replace(false) {
        Err(io::Error::other("controlled failover spawn rejection"))
    } else {
        Ok(())
    }
}

#[derive(Default)]
struct Signal(Mutex<bool>, Condvar);
impl Signal {
    fn set(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
    fn wait(&self) -> bool {
        let (set, _) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap(), TIMEOUT, |set| !*set)
            .unwrap();
        *set
    }
    fn require(&self) {
        assert!(self.wait(), "controlled lifecycle event was not observed");
    }
}
#[derive(Default)]
struct Plan {
    entered: Signal,
    body_returned: Signal,
    tls_entered: Signal,
    release_tls: Signal,
    tls_done: Signal,
    timed_out: AtomicBool,
    panic_after_body: bool,
    panic_payload: Mutex<Option<Box<dyn std::any::Any + Send>>>,
}
struct Source {
    memory: Memory,
    plans: Mutex<VecDeque<Arc<Plan>>>,
    this: OnceLock<Weak<Source>>,
    runtime: OnceLock<Weak<Waiters>>,
    dropped: Arc<Signal>,
}
impl Drop for Source {
    fn drop(&mut self) {
        self.dropped.set();
    }
}
struct Exit {
    source: Option<Arc<Source>>,
    runtime: Option<Arc<Waiters>>,
    plan: Arc<Plan>,
}
impl Drop for Exit {
    fn drop(&mut self) {
        self.plan.tls_entered.set();
        if !self.plan.release_tls.wait() {
            // Do not panic in a TLS destructor during the controlled panic case.
            self.plan.timed_out.store(true, Ordering::Release);
        }
        drop(self.runtime.take());
        drop(self.source.take());
        self.plan.tls_done.set();
    }
}
impl EngineSource for Source {
    type View<'a>
        = Memory
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let plan = self
            .plans
            .lock()
            .unwrap()
            .pop_front()
            .expect("source entry plan");
        EXIT.with(|exit| {
            assert!(exit.borrow().is_none());
            *exit.borrow_mut() = Some(Exit {
                source: Some(self.this.get().unwrap().upgrade().unwrap()),
                runtime: Some(self.runtime.get().unwrap().upgrade().unwrap()),
                plan: plan.clone(),
            });
        });
        plan.entered.set();
        let result = run(&self.memory);
        plan.body_returned.set();
        assert!(!plan.panic_after_body, "controlled failover worker panic");
        let payload = plan.panic_payload.lock().unwrap().take();
        if let Some(payload) = payload {
            std::panic::resume_unwind(payload);
        }
        result
    }
}
fn bound(plans: &[Arc<Plan>]) -> (Arc<Source>, Arc<Waiters>, Arc<Signal>) {
    let dropped = Arc::<Signal>::default();
    let source = Arc::new(Source {
        memory: Memory::new(1),
        plans: Mutex::new(plans.iter().cloned().collect()),
        this: OnceLock::new(),
        runtime: OnceLock::new(),
        dropped: dropped.clone(),
    });
    let shared = Arc::new(Waiters::default());
    assert!(source.this.set(Arc::downgrade(&source)).is_ok());
    assert!(source.runtime.set(Arc::downgrade(&shared)).is_ok());
    shared.primary.enable(&source.memory).unwrap();
    bind(&source, &shared).unwrap();
    (source, shared, dropped)
}
fn attempt(generation: u64) -> Arc<Attempt> {
    Arc::new(Attempt {
        generation,
        phase: AtomicU8::new(WAITING),
        target: None,
        deadline: None,
        force: false,
    })
}
fn launch(shared: &Waiters, attempt: Arc<Attempt>, execute: Arc<Execute>) -> io::Result<()> {
    let mut active = shared.failover.active.lock().unwrap();
    assert!(active.is_none());
    shared.failover.start(shared, &mut active, attempt, execute)
}
fn start(shared: &Waiters, generation: u64) -> Arc<Attempt> {
    let attempt = attempt(generation);
    launch(
        shared,
        attempt.clone(),
        shared.failover.execute.get().unwrap().clone(),
    )
    .unwrap();
    attempt
}
fn joiner(failover: Arc<Failover>) -> (thread::JoinHandle<()>, mpsc::Receiver<io::Result<()>>) {
    let (send, receive) = mpsc::channel();
    let handle = thread::spawn(move || send.send(failover.join()).unwrap());
    (handle, receive)
}
fn waiting(shared: &Waiters) {
    shared.failover.workers.get().unwrap().wait_until_joining();
}
fn no_result(result: &mpsc::Receiver<io::Result<()>>) {
    assert!(matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)));
}
fn finished(plan: &Plan) {
    plan.tls_done.require();
    assert!(
        !plan.timed_out.load(Ordering::Acquire),
        "TLS safety deadline expired"
    );
}

#[test]
fn waiting_attempt_stop_joins_bound_source_with_external_runtime_retained() {
    let plan = Arc::<Plan>::default();
    let (source, shared, dropped) = bound(&[plan.clone()]);
    let attempt = start(&shared, 1);
    plan.entered.require();
    drop(source);
    shared.failover.request_stop();
    shared.failover.request_stop();
    plan.tls_entered.require();
    assert_eq!(attempt.phase.load(Ordering::Acquire), WAITING);
    let mut reply = Vec::new();
    let error = shared
        .failover
        .command(
            &shared,
            Args::from_spans(b"FAILOVER", &[(0, 8)]),
            &mut reply,
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
    assert!(reply.is_empty());
    let (handle, result) = joiner(shared.failover.clone());
    waiting(&shared);
    no_result(&result);
    plan.release_tls.set();
    result.recv_timeout(TIMEOUT).unwrap().unwrap();
    handle.join().unwrap();
    finished(&plan);
    dropped.require();
    assert!(!shared.failover.active());
    shared.failover.join().unwrap();
}

#[test]
fn retired_attempt_tls_does_not_serialize_replacement_but_terminal_joins_both() {
    let old = Arc::<Plan>::default();
    let next = Arc::<Plan>::default();
    let (source, shared, dropped) = bound(&[old.clone(), next.clone()]);
    start(&shared, 1);
    old.entered.require();
    assert!(shared.failover.abort(&shared));
    old.tls_entered.require();
    start(&shared, 2);
    next.entered.require(); // Old TLS is still held: normal replacement stays independent.
    drop(source);
    shared.failover.request_stop();
    next.tls_entered.require();
    let (first, first_result) = joiner(shared.failover.clone());
    waiting(&shared);
    let (second, second_result) = joiner(shared.failover.clone());
    next.release_tls.set();
    next.tls_done.require();
    no_result(&first_result);
    no_result(&second_result);
    old.release_tls.set();
    first_result.recv_timeout(TIMEOUT).unwrap().unwrap();
    second_result.recv_timeout(TIMEOUT).unwrap().unwrap();
    first.join().unwrap();
    second.join().unwrap();
    finished(&old);
    finished(&next);
    dropped.require();
    shared.failover.join().unwrap();
}

#[test]
fn rejected_spawn_rolls_back_publication_and_later_attempt_can_be_joined() {
    let plan = Arc::<Plan>::default();
    let (source, shared, dropped) = bound(&[plan.clone()]);
    REJECT_SPAWN.set(true);
    let error = launch(
        &shared,
        attempt(1),
        shared.failover.execute.get().unwrap().clone(),
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "controlled failover spawn rejection");
    assert!(!shared.failover.active());
    assert!(!shared.clients.pause_active());
    start(&shared, 2);
    plan.entered.require();
    drop(source);
    shared.failover.request_stop();
    plan.tls_entered.require();
    plan.release_tls.set();
    shared.failover.join().unwrap();
    finished(&plan);
    dropped.require();
}

#[test]
fn self_join_is_rejected_while_external_join_owns_the_handle() {
    let shared = Arc::new(Waiters::default());
    let entered = Arc::<Signal>::default();
    let release = Arc::<Signal>::default();
    let (send, receive) = mpsc::channel();
    let weak = Arc::downgrade(&shared.failover);
    let entry = entered.clone();
    let gate = release.clone();
    launch(
        &shared,
        attempt(1),
        Arc::new(move |_| {
            entry.set();
            gate.require();
            let error = weak.upgrade().unwrap().join().unwrap_err();
            send.send(error.kind()).unwrap();
        }),
    )
    .unwrap();
    entered.require();
    let (handle, result) = joiner(shared.failover.clone());
    waiting(&shared);
    release.set();
    assert_eq!(
        receive.recv_timeout(TIMEOUT).unwrap(),
        io::ErrorKind::WouldBlock
    );
    result.recv_timeout(TIMEOUT).unwrap().unwrap();
    handle.join().unwrap();
    shared.failover.join().unwrap();
}

#[test]
fn poison_and_worker_panic_do_not_skip_retired_or_current_actual_joins() {
    let old = Arc::new(Plan {
        panic_after_body: true,
        ..Default::default()
    });
    let next = Arc::<Plan>::default();
    let (source, shared, dropped) = bound(&[old.clone(), next.clone()]);
    start(&shared, 1);
    old.entered.require();
    assert!(shared.failover.abort(&shared));
    old.tls_entered.require();
    start(&shared, 2);
    next.entered.require();
    shared.failover.request_stop();
    next.tls_entered.require();
    drop(source);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _active = shared.failover.active.lock().unwrap();
        panic!("controlled failover active poison");
    }));
    let workers = shared.failover.workers.get().unwrap();
    workers.poison_for_test();
    let (handle, result) = joiner(shared.failover.clone());
    waiting(&shared);
    old.release_tls.set();
    old.tls_done.require();
    no_result(&result); // The panic result must not skip the second real handle.
    next.release_tls.set();
    assert_eq!(
        result
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "failover worker panicked"
    );
    handle.join().unwrap();
    assert!(shared.failover.join().is_err());
    assert!(shared.failover.active.is_poisoned());
    assert!(workers.is_poisoned_for_test());
    finished(&old);
    finished(&next);
    dropped.require();
}

#[test]
fn panic_payload_drops_after_all_native_joins_and_reenters_terminal_join() {
    struct Payload {
        failover: Arc<Failover>,
        later: Arc<Plan>,
        report: mpsc::Sender<(bool, bool)>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let later_exited = *self.later.tls_done.0.lock().unwrap();
            let reentered = self
                .failover
                .join()
                .is_err_and(|error| error.to_string() == "failover worker panicked");
            let _ = self.report.send((later_exited, reentered));
        }
    }
    struct Cleanup {
        failover: Arc<Failover>,
        plans: [Arc<Plan>; 2],
        joiner: Option<thread::JoinHandle<()>>,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            // Unwind never leaves a controlled TLS gate closed before joining.
            // A broken reentrant terminal gate still needs the outer hard deadline.
            for plan in &self.plans {
                plan.release_tls.set();
            }
            self.failover.request_stop();
            let _ = self.failover.join();
            if let Some(joiner) = self.joiner.take() {
                let _ = joiner.join();
            }
        }
    }
    let old = Arc::<Plan>::default();
    let next = Arc::<Plan>::default();
    let (source, shared, dropped) = bound(&[old.clone(), next.clone()]);
    let (report, reports) = mpsc::channel();
    let mut cleanup = Cleanup {
        failover: shared.failover.clone(),
        plans: [old.clone(), next.clone()],
        joiner: None,
    };
    *old.panic_payload.lock().unwrap() = Some(Box::new(Payload {
        failover: shared.failover.clone(),
        later: next.clone(),
        report,
    }));
    start(&shared, 1);
    old.entered.require();
    assert!(shared.failover.abort(&shared));
    old.tls_entered.require();
    start(&shared, 2);
    next.entered.require();
    drop(source);
    shared.failover.request_stop();
    next.tls_entered.require();
    old.release_tls.set();
    old.tls_done.require();
    let (handle, result) = joiner(shared.failover.clone());
    cleanup.joiner = Some(handle);
    // The first native join has returned its panic payload before the second
    // handle is taken. The second worker's TLS is still gated, so payload drop
    // cannot be hidden by releasing every worker before the ordering observation.
    shared
        .failover
        .workers
        .get()
        .unwrap()
        .wait_until_taken_for_test(1);
    assert!(!*next.tls_done.0.lock().unwrap());
    assert!(matches!(reports.try_recv(), Err(mpsc::TryRecvError::Empty)));
    next.release_tls.set();
    assert_eq!(
        result
            .recv_timeout(TIMEOUT)
            .unwrap()
            .unwrap_err()
            .to_string(),
        "failover worker panicked"
    );
    cleanup.joiner.take().unwrap().join().unwrap();
    assert_eq!(reports.recv_timeout(TIMEOUT).unwrap(), (true, true));
    finished(&old);
    finished(&next);
    dropped.require();
}

#[test]
fn terminal_stop_fences_handoff_after_history_capture_without_changing_role() {
    let shared = Arc::new(Waiters::default());
    let entered = Arc::<Signal>::default();
    let release = Arc::<Signal>::default();
    let entry = entered.clone();
    let gate = release.clone();
    let weak = Arc::downgrade(&shared);
    let (send, receive) = mpsc::channel();
    launch(
        &shared,
        attempt(1),
        Arc::new(move |attempt| {
            let shared = weak.upgrade().unwrap();
            let switched = shared
                .failover
                .begin_switch(&shared, &attempt, ([127, 0, 0, 1], 1).into(), || {
                    entry.set();
                    gate.require();
                    ("native-cursor".into(), 7)
                })
                .unwrap();
            send.send((switched, attempt.phase.load(Ordering::Acquire)))
                .unwrap();
        }),
    )
    .unwrap();
    entered.require();
    shared.failover.request_stop();
    release.set();
    shared.failover.join().unwrap();
    assert_eq!(receive.recv_timeout(TIMEOUT).unwrap(), (false, WAITING));
    assert!(!shared.follower.active());
}

#[test]
fn stopping_switching_attempt_preserves_published_replica_target() {
    let shared = Arc::new(Waiters::default());
    let db = Arc::new(Memory::new(1));
    shared.primary.enable(&*db).unwrap();
    let role = db.clone();
    shared
        .follower
        .install_failover_lifecycle_transport(move |replica| role.set_replica_mode(replica));
    let target = ([127, 0, 0, 1], 1).into();
    let switched = Arc::<Signal>::default();
    let release = Arc::<Signal>::default();
    let signal = switched.clone();
    let gate = release.clone();
    let weak = Arc::downgrade(&shared);
    let weak_db = Arc::downgrade(&db);
    let decision = attempt(1);
    launch(
        &shared,
        decision.clone(),
        Arc::new(move |attempt| {
            let shared = weak.upgrade().unwrap();
            let db = weak_db.upgrade().unwrap();
            assert!(
                shared
                    .failover
                    .begin_switch(&shared, &attempt, target, || shared
                        .primary
                        .failover_cursor(&*db))
                    .unwrap()
            );
            signal.set();
            gate.require();
        }),
    )
    .unwrap();
    let did_switch = switched.wait();
    let phase_before = decision.phase.load(Ordering::Acquire);
    let before = shared.follower.role_view();
    shared.failover.request_stop();
    release.set();
    let failover_join = shared.failover.join();
    shared.follower.request_stop();
    let receiver_join = shared.follower.join_receivers();
    failover_join.unwrap();
    receiver_join.unwrap();
    assert!(did_switch, "controlled switch was not observed");
    assert_eq!(phase_before, SWITCHING);
    assert_eq!(decision.phase.load(Ordering::Acquire), SWITCHING);
    assert!(shared.follower.active());
    let after = shared.follower.role_view();
    assert_eq!(before.upstream(), Some(target));
    assert_eq!(after.upstream(), before.upstream());
    assert_eq!(after.offset(), before.offset());
}
