//! Shared parent/candidate lifecycle and resource probes.
//! No assertion in this module depends on the private Binding representation.
use super::*;
use crate::engine::Memory;
use std::{
    alloc::{GlobalAlloc, Layout},
    cell::Cell,
    collections::BTreeSet,
    mem::{align_of, offset_of, size_of},
    sync::{Condvar, mpsc::Receiver},
};

const COMMAND: &[u8] = b"TS.MGET";
const SPANS: &[(usize, usize)] = &[(0, 7)];
const ARITY: &[u8] = b"-ERR wrong number of arguments for 'ts.mget' command\r\n";
const LIMIT: Duration = Duration::from_secs(10);

struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}
impl Gate {
    fn new(open: bool) -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(open),
            changed: Condvar::new(),
        })
    }
    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
    fn wait(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }
}
struct Release(Arc<Gate>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}
struct Probe {
    store: Memory,
    calls: Arc<AtomicUsize>,
    entered: mpsc::Sender<String>,
    gate: Arc<Gate>,
    panic: bool,
    drop_budget: Option<(Arc<AtomicUsize>, mpsc::Sender<usize>)>,
}
impl EngineSource for Probe {
    type View<'a>
        = Memory
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        self.calls.fetch_add(1, Ordering::AcqRel);
        let _ = self.entered.send(
            std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_owned(),
        );
        self.gate.wait();
        assert!(!self.panic, "injected EngineSource panic");
        run(&self.store)
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        if let Some((bytes, result)) = &self.drop_budget {
            let _ = result.send(bytes.load(Ordering::Acquire));
        }
    }
}
fn probe(gate: &Arc<Gate>, panic: bool) -> (Probe, Receiver<String>, Arc<AtomicUsize>) {
    let (entered, receive) = mpsc::channel();
    let calls = Arc::new(AtomicUsize::new(0));
    (
        Probe {
            store: Memory::new(1),
            calls: calls.clone(),
            entered,
            gate: gate.clone(),
            panic,
            drop_budget: None,
        },
        receive,
        calls,
    )
}
fn shared() -> Arc<Waiters> {
    let shared = Arc::new(Waiters::default());
    *shared.timeseries.source.lock().unwrap() = Source::Explicit(Topology {
        own: "local".into(),
        shards: vec![
            Shard {
                id: "local".into(),
                address: std::net::SocketAddr::from(([127, 0, 0, 1], 1)),
                password: Vec::new(),
            },
            Shard {
                id: "remote".into(),
                address: std::net::SocketAddr::from(([127, 0, 0, 1], 1)),
                password: Vec::new(),
            },
        ],
    });
    // The deliberately incomplete command returns an arity reply before any
    // remote query. These tests never need or contact an external peer.
    shared
}
fn auth(shared: &Waiters, client: &Arc<Record>) -> Auth {
    let mut auth = Auth::new(client);
    auth.initialize(&shared.acl);
    auth
}
fn dispatch(shared: &Waiters, client: &Arc<Record>) -> io::Result<Pending> {
    shared
        .timeseries
        .dispatch(
            0,
            RespVersion::Resp2,
            Args::from_spans(COMMAND, SPANS),
            auth(shared, client),
            client,
        )
        .map(|pending| pending.expect("fixture has a distributed bound coordinator"))
}
fn wait_for(mut predicate: impl FnMut() -> bool) {
    let stop = Instant::now() + LIMIT;
    while !predicate() {
        assert!(
            Instant::now() < stop,
            "lifecycle observation did not complete"
        );
        std::thread::yield_now();
    }
}
fn reply(pending: &mut Pending) -> Vec<u8> {
    let mut out = Vec::new();
    wait_for(|| pending.poll(&mut out));
    out
}
fn reserved() -> usize {
    COMMAND.len() + size_of::<(usize, usize)>()
}
fn queued_task(shared: &Waiters, client: &Arc<Record>, deadline: Instant) -> (Task, Pending) {
    let reply = Arc::new(Mutex::new(None));
    shared
        .timeseries
        .bytes
        .fetch_add(reserved(), Ordering::AcqRel);
    (
        Task {
            data: COMMAND.to_vec(),
            spans: SPANS.to_vec(),
            database: 0,
            version: RespVersion::Resp2,
            auth: auth(shared, client),
            client: Arc::downgrade(client),
            reply: reply.clone(),
            deadline,
            _budget: Budget {
                bytes: shared.timeseries.bytes.clone(),
                size: reserved(),
            },
        },
        Pending { reply, deadline },
    )
}

#[test]
fn idle_binding_keeps_owners_weak_and_does_not_start_the_queue() {
    let db = Arc::new(Memory::new(1));
    let shared = shared();
    let source = Arc::downgrade(&db);
    let settings = Arc::downgrade(&shared);
    bind(&db, &shared).unwrap();
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&shared), 1);
    assert!(shared.timeseries.queue.lock().unwrap().is_none());
    assert_eq!(shared.timeseries.bytes.load(Ordering::Acquire), 0);
    let error = bind(&db, &shared).unwrap_err();
    assert_eq!(
        error.to_string(),
        "time-series query executor already bound"
    );
    assert_eq!(Arc::strong_count(&db), 1);
    assert_eq!(Arc::strong_count(&shared), 1);
    drop(db);
    drop(shared);
    assert!(source.upgrade().is_none());
    assert!(settings.upgrade().is_none());
}

#[test]
fn first_dispatch_keeps_four_workers_and_failed_send_releases_its_budget() {
    let gate = Gate::new(false);
    let _release = Release(gate.clone());
    let (source, entered, _) = probe(&gate, false);
    let db = Arc::new(source);
    let shared = shared();
    let client = Record::new(9001);
    bind(&db, &shared).unwrap();
    let mut pending = (0..4)
        .map(|_| dispatch(&shared, &client).unwrap())
        .collect::<Vec<_>>();
    let names = (0..4)
        .map(|_| entered.recv_timeout(LIMIT).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        names,
        (0..4).map(|n| format!("nazo-ts-query-{n}")).collect()
    );
    for _ in 0..64 {
        pending.push(dispatch(&shared, &client).unwrap());
    }
    assert_eq!(
        shared.timeseries.bytes.load(Ordering::Acquire),
        68 * reserved()
    );
    let error = match dispatch(&shared, &client) {
        Ok(_) => panic!("queue overflow admitted"),
        Err(error) => error,
    };
    assert_eq!(error.to_string(), "ERR Time-series query queue is full");
    assert_eq!(
        shared.timeseries.bytes.load(Ordering::Acquire),
        68 * reserved()
    );
    gate.release();
    for pending in &mut pending {
        assert_eq!(reply(pending), ARITY);
    }
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
}

#[test]
fn missing_source_and_closed_client_drop_tasks_without_entering_the_engine() {
    for missing_source in [false, true] {
        let gate = Gate::new(true);
        let (source, _, calls) = probe(&gate, false);
        let db = Arc::new(source);
        let shared = shared();
        let client = Record::new(9002);
        bind(&db, &shared).unwrap();
        if missing_source {
            drop(db);
        } else {
            client.closed.store(true, Ordering::Release);
        }
        let mut pending = dispatch(&shared, &client).unwrap();
        wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert!(pending.reply.lock().unwrap().is_none());
        pending.deadline = Instant::now();
        assert_eq!(reply(&mut pending), format!("-{TIMEOUT}\r\n").as_bytes());
    }
}

#[test]
fn missing_settings_drops_tasks_while_source_and_client_remain_alive() {
    let gate = Gate::new(true);
    let (source, _, calls) = probe(&gate, false);
    let db = Arc::new(source);
    let shared = shared();
    let coordinator = shared.timeseries.clone();
    let settings = Arc::downgrade(&shared);
    let client = Record::new(9009);
    let authority = auth(&shared, &client);
    bind(&db, &shared).unwrap();
    drop(shared);
    assert!(settings.upgrade().is_none());
    let mut pending = coordinator
        .dispatch(
            0,
            RespVersion::Resp2,
            Args::from_spans(COMMAND, SPANS),
            authority,
            &client,
        )
        .unwrap()
        .expect("fixture still owns the distributed coordinator");
    wait_for(|| coordinator.bytes.load(Ordering::Acquire) == 0);
    assert_eq!(calls.load(Ordering::Acquire), 0);
    assert_eq!(Arc::strong_count(&db), 1);
    assert!(pending.reply.lock().unwrap().is_none());
    pending.deadline = Instant::now();
    assert_eq!(reply(&mut pending), format!("-{TIMEOUT}\r\n").as_bytes());
}

#[test]
fn queued_expired_and_missing_client_tasks_preserve_deadline_and_release() {
    let gate = Gate::new(true);
    let (source, _, calls) = probe(&gate, false);
    let db = Arc::new(source);
    let shared = shared();
    let client = Record::new(9003);
    bind(&db, &shared).unwrap();
    assert_eq!(reply(&mut dispatch(&shared, &client).unwrap()), ARITY);
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
    let initial = calls.load(Ordering::Acquire);
    let (task, mut expired) =
        queued_task(&shared, &client, Instant::now() - Duration::from_secs(1));
    // Keep poll from synthesizing its own deadline reply; observe worker output.
    expired.deadline = Instant::now() + LIMIT;
    shared
        .timeseries
        .queue
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .send(task)
        .unwrap();
    assert_eq!(reply(&mut expired), format!("-{TIMEOUT}\r\n").as_bytes());
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
    assert_eq!(calls.load(Ordering::Acquire), initial + 1);
    let orphan = Record::new(9004);
    let (task, pending) = queued_task(&shared, &orphan, Instant::now() + LIMIT);
    drop(orphan);
    shared
        .timeseries
        .queue
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .send(task)
        .unwrap();
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
    assert!(pending.reply.lock().unwrap().is_none());
    assert_eq!(calls.load(Ordering::Acquire), initial + 1);
}

#[test]
fn source_drop_precedes_task_budget_and_panic_reply_follows_budget_release() {
    let gate = Gate::new(false);
    let _release = Release(gate.clone());
    let shared = shared();
    let bytes = shared.timeseries.bytes.clone();
    let (mut source, entered, _) = probe(&gate, true);
    let (dropped, observed) = mpsc::channel();
    source.drop_budget = Some((bytes.clone(), dropped));
    let db = Arc::new(source);
    let weak = Arc::downgrade(&db);
    let client = Record::new(9005);
    bind(&db, &shared).unwrap();
    let mut pending = dispatch(&shared, &client).unwrap();
    entered.recv_timeout(LIMIT).unwrap();
    drop(db);
    gate.release();
    assert_eq!(observed.recv_timeout(LIMIT).unwrap(), reserved());
    assert_eq!(
        reply(&mut pending),
        b"-ERR Time-series query worker failed\r\n"
    );
    assert_eq!(bytes.load(Ordering::Acquire), 0);
    assert!(weak.upgrade().is_none());
}

#[test]
fn dropping_runtime_owners_does_not_leave_a_queue_cycle() {
    let gate = Gate::new(false);
    let _release = Release(gate.clone());
    let (source, entered, _) = probe(&gate, false);
    let db = Arc::new(source);
    let shared = shared();
    let bytes = shared.timeseries.bytes.clone();
    let source = Arc::downgrade(&db);
    let settings = Arc::downgrade(&shared);
    let coordinator = Arc::downgrade(&shared.timeseries);
    let client = Record::new(9006);
    bind(&db, &shared).unwrap();
    let mut pending = Vec::new();
    for _ in 0..4 {
        pending.push(dispatch(&shared, &client).unwrap());
    }
    for _ in 0..4 {
        entered.recv_timeout(LIMIT).unwrap();
    }
    for _ in 0..64 {
        pending.push(dispatch(&shared, &client).unwrap());
    }
    drop(db);
    drop(shared);
    gate.release();
    wait_for(|| {
        source.upgrade().is_none()
            && settings.upgrade().is_none()
            && coordinator.upgrade().is_none()
    });
    // Budget::drop publishes zero before its Arc field is itself dropped.
    // Wait for both observations; a worker may be preempted between them.
    wait_for(|| bytes.load(Ordering::Acquire) == 0 && Arc::strong_count(&bytes) == 1);
    drop(pending);
}

#[test]
fn executor_accepts_an_engine_source_with_a_temporary_gat_view() {
    struct Temporary(Memory);
    impl EngineSource for Temporary {
        type View<'a>
            = crate::database::Database<'a, Memory>
        where
            Self: 'a;
        fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
            run(&crate::database::Database::new(&self.0, 0))
        }
    }
    let db = Arc::new(Temporary(Memory::new(1)));
    let shared = shared();
    let client = Record::new(9007);
    bind(&db, &shared).unwrap();
    assert_eq!(reply(&mut dispatch(&shared, &client).unwrap()), ARITY);
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
}

// This is the exact parent field/type declaration, measured by the same compiler.
// The CI common suite must additionally report the actual parent Coordinator.
#[allow(dead_code)]
struct ParentLayout {
    source: Mutex<Source>,
    #[cfg(feature = "cluster")]
    cluster: OnceLock<Weak<crate::cluster::Cluster>>,
    settings: OnceLock<Weak<Waiters>>,
    execute: OnceLock<Arc<dyn Fn(Task) + Send + Sync>>,
    queue: Mutex<Option<SyncSender<Task>>>,
    bytes: Arc<AtomicUsize>,
}

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<[usize; 4]> = const { Cell::new([0; 4]) };
}
struct CountingAllocator;
// SAFETY: every method forwards its unchanged pointer/layout to System. The
// thread-local counters neither allocate nor alter the allocation result.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocation(layout.size(), false);
        // SAFETY: the caller's GlobalAlloc layout precondition is preserved.
        unsafe { super::first_use_meter::system_alloc(layout, false) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        allocation(layout.size(), false);
        // SAFETY: the caller's GlobalAlloc layout precondition is preserved.
        unsafe { super::first_use_meter::system_alloc(layout, true) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if COUNTING.try_with(Cell::get).unwrap_or(false) {
            let _ = COUNTS.try_with(|counts| {
                let mut v = counts.get();
                v[2] += 1;
                counts.set(v);
            });
        }
        // SAFETY: pointer/layout are forwarded without change to their allocator.
        unsafe { super::first_use_meter::system_dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        allocation(size, true);
        // SAFETY: caller's pointer/layout/new-size preconditions are unchanged.
        unsafe { super::first_use_meter::system_realloc(pointer, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;
fn allocation(size: usize, realloc: bool) {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        let _ = COUNTS.try_with(|counts| {
            let mut values = counts.get();
            values[0] += 1;
            values[1] += size;
            values[3] += usize::from(realloc);
            counts.set(values);
        });
    }
}
fn measured<R>(run: impl FnOnce() -> R) -> (R, [usize; 4]) {
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            COUNTING.set(false);
        }
    }
    COUNTS.set([0; 4]);
    COUNTING.set(true);
    let stop = Stop;
    let result = run();
    drop(stop);
    (result, COUNTS.get())
}

#[test]
fn report_actual_layout_bind_and_first_dispatch_resources() {
    assert!(
        size_of::<Coordinator>() <= size_of::<ParentLayout>(),
        "unbound Coordinator grew"
    );
    assert_eq!(align_of::<Coordinator>(), align_of::<ParentLayout>());
    println!(
        "TS_BIND_LAYOUT coordinator={} parent_model={} waiters={} alignment={} source_offset={} queue_offset={} bytes_offset={}",
        size_of::<Coordinator>(),
        size_of::<ParentLayout>(),
        size_of::<Waiters>(),
        align_of::<Coordinator>(),
        offset_of!(Coordinator, source),
        offset_of!(Coordinator, queue),
        offset_of!(Coordinator, bytes)
    );
    let db = Arc::new(Memory::new(1));
    let shared = shared();
    let client = Record::new(9008);
    let (result, binding) = measured(|| bind(&db, &shared));
    result.unwrap();
    let (result, first) = measured(|| dispatch(&shared, &client));
    assert_eq!(reply(&mut result.unwrap()), ARITY);
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
    let (result, warm) = measured(|| dispatch(&shared, &client));
    assert_eq!(reply(&mut result.unwrap()), ARITY);
    wait_for(|| shared.timeseries.bytes.load(Ordering::Acquire) == 0);
    println!(
        "TS_BIND_ALLOCATION_SCOPE caller_thread_only [calls,requested_bytes,dealloc_calls,realloc_calls] bind={binding:?} first_dispatch={first:?} warm_dispatch={warm:?}"
    );
    // Values are reported, not promoted to an all-thread allocation/CPU/RSS claim.
    // Compare exact parent and candidate receipts in both CI feature profiles.
}

#[cfg(target_os = "linux")]
include!("full_first_use_fixture.rs");
