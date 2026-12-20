//! The same admission and storage-role oracles run on parent and candidate.
//! An admitted read remains live until progress either completes or closes the
//! real runtime gate. No elapsed-time improvement is treated as proof.
use super::{Cluster, Node, Route, State, pending::Pending, slot};
use crate::{
    client::pause::Admission,
    database::Database,
    engine::{Engine, LiveRowVisitor, Memory, execute_version},
    resp::Args,
    resp_codec::RespVersion,
    runtime,
    session::Waiters,
    transaction::test_support,
};
use nazo_state::{Change, EntryRef, TransactionEdit, TransactionRead};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    net::TcpListener,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const KEY: &[u8] = b"{\0}:promotion-retained";
const VALUE: &[u8] = b"retained";
const WAIT: Duration = Duration::from_secs(10);
const ORDER: &str = "CLUSTER_PROMOTION_ADMISSION_ORDER";
const UNWIND: &str = "CLUSTER_PROMOTION_UNWIND_FENCE";

struct RoleEngine {
    inner: Memory,
    interrupt_promotion: AtomicBool,
    reject_barrier: AtomicBool,
}

impl Engine for RoleEngine {
    const ATOMIC_COMMANDS: bool = true;

    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Engine::memory_view(&self.inner)
    }
    fn barrier(&self) -> io::Result<bool> {
        if self.reject_barrier.load(Ordering::SeqCst) {
            return Err(io::Error::other("injected RESET barrier failure"));
        }
        Ok(false)
    }
    fn set_replica_mode(&self, replica: bool) {
        assert!(
            replica || !self.interrupt_promotion.swap(false, Ordering::SeqCst),
            "injected promotion storage-role unwind"
        );
        Engine::set_replica_mode(&self.inner, replica);
    }
    fn observe_keys(&self, observer: &Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        Engine::observe_keys(&self.inner, observer)
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        Engine::command_scope(&self.inner, run)
    }
    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        Engine::visit_live_rows(&self.inner, visit)
    }
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&self.inner, key, read)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Engine::entry(&self.inner, key, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&self.inner, key, edit)
    }
    fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        Engine::put(&self.inner, key, value, deadline)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&self.inner, key)
    }
    fn replace_many(&self, rows: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&self.inner, rows)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&self.inner, keys)
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&self.inner, key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        deadline: Option<Instant>,
        condition: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&self.inner, key, deadline, condition)
    }
    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&self.inner)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&self.inner, keys, read)
    }
}

fn node(number: u8, range: std::ops::RangeInclusive<u16>) -> Node {
    let mut slots = vec![0; 2048];
    for slot in range {
        slots[usize::from(slot) / 8] |= 1 << (slot % 8);
    }
    Node {
        id: format!("{number:040x}"),
        shard_id: format!("{number:040x}"),
        address: ([127, 0, 0, 1], 6379 + u16::from(number)).into(),
        bus: 0,
        epoch: 1,
        offset: 0,
        slots,
        last: Instant::now(),
        master: None,
        failed: false,
    }
}

struct Fixture {
    db: Arc<RoleEngine>,
    shared: Arc<Waiters>,
    cluster: Arc<Cluster>,
    directory: PathBuf,
    own: String,
    master: String,
    voters: [String; 2],
    // This listener reserves the only upstream endpoint. No fake peer data is
    // accepted; the real receiver is revoked through configure(None) at drop.
    _upstream: TcpListener,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-promotion-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let upstream = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let (db, shared) = runtime::bind(
            RoleEngine {
                inner: Memory::new(4),
                interrupt_promotion: AtomicBool::new(false),
                reject_barrier: AtomicBool::new(false),
            },
            ([127, 0, 0, 1], 0).into(),
            Default::default(),
        )
        .unwrap();
        assert!(shared.cluster.is_none());
        let mut master = node(2, 0..=5460);
        master.address = upstream.local_addr().unwrap();
        let first = node(3, 5461..=10922);
        let second = node(4, 10923..=16383);
        let mut own = node(1, 0..=5460);
        own.master = Some(master.id.clone());
        own.shard_id = master.shard_id.clone();
        let own_id = own.id.clone();
        let master_id = master.id.clone();
        let voters = [first.id.clone(), second.id.clone()];
        let cluster = Arc::new(Cluster {
            links: Default::default(),
            migration: Default::default(),
            state: Mutex::new(State {
                own,
                internal_secret: [b'0'; 40],
                nodes: [master, first, second]
                    .into_iter()
                    .map(|node| (node.id.clone(), node))
                    .collect(),
                seeds: BTreeSet::new(),
                released_task: None,
                forgotten: BTreeMap::new(),
                importing: BTreeMap::new(),
                migrating: BTreeMap::new(),
                owners: vec![None; 16384],
                unclaimed: BTreeSet::new(),
                epoch: 10,
                voted_epoch: 0,
                election: None,
                manual: None,
                paused_until: None,
                paused_offset: None,
                reports: BTreeMap::new(),
                sent: 0,
                received: 0,
                fenced: false,
            }),
            file: directory.join("nodes.conf"),
            timeout: Duration::from_secs(3600),
            broker: shared.channels.clone(),
            shards: shared.shards.clone(),
            _lock: std::fs::File::create(directory.join("nodes.lock")).unwrap(),
            primary: shared.primary.clone(),
            follower: shared.follower.clone(),
        });
        cluster.save(&mut cluster.state.lock().unwrap()).unwrap();
        Engine::put(&*db, KEY, &nazo_state::native::encode_string(VALUE), None).unwrap();
        shared
            .follower
            .configure(Some(upstream.local_addr().unwrap()))
            .unwrap();
        assert!(shared.follower.active());
        assert_eq!(slot(KEY), 0);
        Self {
            db,
            shared,
            cluster,
            directory,
            own: own_id,
            master: master_id,
            voters,
            _upstream: upstream,
        }
    }

    fn force(&self) -> u64 {
        let (bytes, spans) = words(&[b"CLUSTER", b"FAILOVER", b"FORCE"]);
        let mut reply = Vec::new();
        assert!(
            self.cluster
                .command(
                    &*self.db,
                    Args::from_spans(&bytes, &spans),
                    RespVersion::Resp2,
                    &mut reply,
                )
                .unwrap()
        );
        assert_eq!(reply, b"+OK\r\n");
        self.cluster.state.lock().unwrap().epoch
    }

    fn certified(&self) -> u64 {
        let epoch = self.force();
        for voter in &self.voters {
            self.cluster.voted(voter, epoch);
        }
        assert_eq!(self.cluster.state.lock().unwrap().quorum(), 2);
        epoch
    }

    fn assert_value(&self) {
        assert_eq!(
            Engine::get(&*self.db, KEY, |row| row.map(<[u8]>::to_vec)).unwrap(),
            Some(nazo_state::native::encode_string(VALUE).into_owned())
        );
    }

    fn assert_promoted(&self, epoch: u64) {
        let state = self.cluster.state.lock().unwrap();
        assert!(state.own.master.is_none());
        assert_eq!(state.own.epoch, epoch);
        assert_eq!(state.epoch, epoch);
        assert!(state.election.is_none());
        assert_eq!(state.owner(slot(KEY)).unwrap().id, self.own);
        assert!(!state.fenced);
        drop(state);
        assert!(!self.shared.follower.active());
        self.assert_saved_role(epoch, false);
        self.assert_value();
    }

    fn assert_saved_role(&self, epoch: u64, replica: bool) {
        let image: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&self.cluster.file).unwrap()).unwrap();
        let own = image["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"].as_str() == Some(self.own.as_str()))
            .unwrap();
        assert_eq!(
            own["master"].as_str(),
            replica.then_some(self.master.as_str())
        );
        assert_eq!(image["epoch"].as_u64(), Some(epoch));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.db.interrupt_promotion.store(false, Ordering::SeqCst);
        self.shared.follower.recover_test_role_unwind().unwrap();
        std::fs::remove_dir_all(&self.directory).unwrap();
    }
}

fn words(arguments: &[&[u8]]) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for argument in arguments {
        let start = bytes.len();
        bytes.extend_from_slice(argument);
        spans.push((start, bytes.len()));
    }
    (bytes, spans)
}

fn admitted_read(history_active: bool, replace_election: bool, quorum: bool) {
    let fixture = Fixture::new();
    let epoch = if quorum {
        fixture.certified()
    } else {
        fixture.force()
    };
    if history_active {
        fixture.shared.primary.enable(&*fixture.db).unwrap();
    }
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"GET", KEY]);
    let args = Args::from_spans(&bytes, &spans);
    let activity =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    let mut reply = Vec::new();
    assert!(matches!(
        fixture
            .cluster
            .route(args, false, true, session.route_keys(args), &mut reply),
        Route::Local
    ));
    assert!(reply.is_empty());
    // This is a valid replica READONLY lookup after routing and admission.
    // Hold active history too when downstream replication is enabled.
    let history = fixture.shared.primary.lock_if_active();
    let cluster = fixture.cluster.clone();
    let (send, completion) = mpsc::channel();
    let worker = thread::spawn(move || send.send(cluster.progress()).unwrap());
    let until = Instant::now() + WAIT;
    let early = loop {
        match completion.try_recv() {
            Ok(result) => break Some(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                break Some(Err(io::Error::other("progress worker disconnected")));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if fixture.shared.clients.pause_active() || Instant::now() >= until {
            break None;
        }
        thread::yield_now();
    };
    let gate_closed = fixture.shared.clients.pause_active();
    let before = fixture.cluster.state.try_lock().ok().map(|state| {
        (
            state.own.master.clone(),
            state.owner(slot(KEY)).map(|node| node.id.clone()),
        )
    });
    let replica_before_completion = fixture.shared.follower.active();
    let completed_early = early.is_some();
    let replacement = replace_election && gate_closed && before.is_some();
    if replacement {
        // Replace the current election while the background owner is draining.
        // This deterministic state interleave is identical on both arms; it
        // asserts revalidation, not a new admitted network command.
        let mut state = fixture.cluster.state.lock().unwrap();
        state.epoch = epoch + 1;
        state.election = Some((epoch + 1, BTreeSet::new(), Instant::now()));
        fixture.cluster.save(&mut state).unwrap();
    }
    let database = Database::new(&*fixture.db, 0).with_waiters(&fixture.shared);
    let read = execute_version(&database, args, &mut reply, RespVersion::Resp2);
    drop(history);
    drop(activity);
    let result = early.unwrap_or_else(|| completion.recv_timeout(WAIT).unwrap());
    worker.join().unwrap();
    read.unwrap();
    assert_eq!(reply, b"$8\r\nretained\r\n");
    result.unwrap();
    assert!(!fixture.shared.clients.pause_active());
    if quorum {
        assert!(
            !completed_early
                && gate_closed
                && replica_before_completion
                && before.as_ref().is_some_and(|(master, owner)| {
                    master.as_deref() == Some(fixture.master.as_str())
                        && owner.as_deref() == Some(fixture.master.as_str())
                }),
            "{ORDER}: history={history_active} replacement={replace_election} early={completed_early} gate={gate_closed} state={before:?} replica={replica_before_completion}"
        );
        if replace_election {
            assert!(replacement);
            let state = fixture.cluster.state.lock().unwrap();
            assert_eq!(state.own.master.as_deref(), Some(fixture.master.as_str()));
            let (current, votes, _) = state.election.as_ref().unwrap();
            assert_eq!(*current, epoch + 1);
            assert!(votes.is_empty());
            assert!(!state.fenced);
            drop(state);
            assert!(fixture.shared.follower.active());
            fixture.assert_saved_role(epoch + 1, true);
        } else {
            fixture.assert_promoted(epoch);
        }
    } else {
        assert!(
            completed_early && !gate_closed,
            "CLUSTER_PROMOTION_UNNECESSARY_DRAIN"
        );
        assert!(fixture.shared.follower.active());
        let state = fixture.cluster.state.lock().unwrap();
        assert_eq!(state.own.master.as_deref(), Some(fixture.master.as_str()));
        let (current, votes, _) = state.election.as_ref().unwrap();
        assert_eq!(*current, epoch);
        assert!(votes.is_empty());
        assert!(!state.fenced);
        drop(state);
        fixture.assert_saved_role(epoch, true);
    }
    fixture.assert_value();
}

#[test]
fn automatic_promotion_waits_for_admitted_read_without_history() {
    admitted_read(false, false, true);
}

#[test]
fn automatic_promotion_waits_for_admitted_read_with_history() {
    admitted_read(true, false, true);
}

#[test]
fn automatic_promotion_rechecks_election_after_admission_drain() {
    admitted_read(false, true, true);
}

#[test]
fn automatic_promotion_without_quorum_does_not_drain_service() {
    admitted_read(false, false, false);
}

#[test]
fn automatic_promotion_save_failure_fences_and_releases_admission() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let saved = std::fs::read(&fixture.cluster.file).unwrap();
    let backup = fixture.directory.join("nodes.previous");
    std::fs::rename(&fixture.cluster.file, &backup).unwrap();
    std::fs::create_dir(&fixture.cluster.file).unwrap();
    let result = fixture.cluster.progress();
    std::fs::remove_dir(&fixture.cluster.file).unwrap();
    std::fs::rename(&backup, &fixture.cluster.file).unwrap();
    assert!(result.is_err());
    assert!(fixture.cluster.routing_fenced());
    assert!(fixture.shared.follower.active());
    assert!(!fixture.shared.clients.pause_active());
    assert_eq!(std::fs::read(&fixture.cluster.file).unwrap(), saved);
    fixture.assert_saved_role(epoch, true);
    fixture.assert_value();
}

#[test]
fn automatic_promotion_role_unwind_fences_before_reopening_admission() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    fixture.db.interrupt_promotion.store(true, Ordering::SeqCst);
    let interrupted = catch_unwind(AssertUnwindSafe(|| fixture.cluster.progress()));
    let fenced = fixture.cluster.routing_fenced();
    let gate_reopened = !fixture.shared.clients.pause_active();
    let replica = fixture.shared.follower.active();
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"GET", KEY]);
    let args = Args::from_spans(&bytes, &spans);
    let admission =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    let admitted = matches!(admission, Admission::Active { .. });
    let mut routed = Vec::new();
    fixture
        .cluster
        .route(args, false, true, session.route_keys(args), &mut routed);
    drop(admission);
    // The storage callback runs after nodes.conf has acquired the primary role.
    // Capture that mismatch and fence before cleanup repairs the test runtime.
    fixture.assert_saved_role(epoch, false);
    fixture.shared.follower.recover_test_role_unwind().unwrap();
    assert!(interrupted.is_err());
    assert!(replica && gate_reopened && admitted);
    assert!(
        fenced && routed == b"-CLUSTERDOWN The cluster is down\r\n",
        "{UNWIND}: newly admitted lookup observed unfenced published primary role"
    );
    fixture.assert_value();
}

fn explicit_takeover(pending_scope: bool) {
    let (send, completion) = mpsc::channel();
    let worker = thread::spawn(move || {
        let fixture = Fixture::new();
        let session = test_support::session(&fixture.shared);
        let (bytes, spans) = words(&[b"CLUSTER", b"FAILOVER", b"TAKEOVER"]);
        let args = Args::from_spans(&bytes, &spans);
        let admission = fixture.shared.clients.admit_command(
            &session.record,
            session.pause_barrier(args),
            || session.pause_classification(args),
        );
        assert!(matches!(admission, Admission::Exclusive { .. }));
        fixture.shared.primary.enable(&*fixture.db).unwrap();
        let history = fixture.shared.primary.lock_if_active();
        let mut reply = Vec::new();
        if pending_scope {
            // Exact EXEC lock context: real Exclusive/history ownership,
            // native command_scope, Pending prepare/publish/deferred effects.
            // This is not a claimed end-to-end Session/TCP EXEC test.
            let role = fixture.shared.follower.role_view();
            let mut pending = None;
            fixture
                .db
                .command_scope(|_| {
                    pending = Some(Pending::begin(&fixture.cluster, role)?);
                    assert!(fixture.cluster.command(
                        &*fixture.db,
                        args,
                        RespVersion::Resp2,
                        &mut reply
                    )?);
                    pending.as_mut().unwrap().prepare()?;
                    Ok((Vec::new(), ()))
                })
                .unwrap();
            pending
                .take()
                .unwrap()
                .publish(&*fixture.db)
                .unwrap()
                .finish()
                .unwrap();
        } else {
            assert!(
                fixture
                    .cluster
                    .command(&*fixture.db, args, RespVersion::Resp2, &mut reply)
                    .unwrap()
            );
        }
        assert_eq!(reply, b"+OK\r\n");
        drop(history);
        drop(admission);
        fixture.assert_promoted(11);
        assert!(!fixture.shared.clients.pause_active());
        send.send(()).unwrap();
    });
    completion.recv_timeout(WAIT).expect(
        "CLUSTER_PROMOTION_EXPLICIT_REENTRY: TAKEOVER waited for its existing admission owner",
    );
    worker.join().unwrap();
}

#[test]
fn direct_takeover_keeps_existing_exclusive_owner() {
    explicit_takeover(false);
}

#[test]
fn pending_takeover_keeps_existing_exclusive_owner() {
    explicit_takeover(true);
}

#[test]
fn fenced_progress_preserves_election_epoch_and_manual_without_draining() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let manual_deadline = Instant::now() - Duration::from_secs(1);
    {
        let mut state = fixture.cluster.state.lock().unwrap();
        state.fenced = true;
        state.nodes.get_mut(&fixture.master).unwrap().failed = true;
        state.election = None;
        state.manual = Some(super::Manual {
            deadline: manual_deadline,
            master_offset: Some(123),
        });
    }
    let saved = std::fs::read(&fixture.cluster.file).unwrap();
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"GET", KEY]);
    let args = Args::from_spans(&bytes, &spans);
    let activity =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    let cluster = fixture.cluster.clone();
    let (send, completion) = mpsc::channel();
    let worker = thread::spawn(move || send.send(cluster.progress()).unwrap());
    let until = Instant::now() + WAIT;
    let early = loop {
        match completion.try_recv() {
            Ok(result) => break Some(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                break Some(Err(io::Error::other("fenced progress worker disconnected")));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if fixture.shared.clients.pause_active() || Instant::now() >= until {
            break None;
        }
        thread::yield_now();
    };
    let completed_without_drain = early.is_some() && !fixture.shared.clients.pause_active();
    drop(activity);
    let result = early.unwrap_or_else(|| completion.recv_timeout(WAIT).unwrap());
    worker.join().unwrap();
    let state = fixture.cluster.state.lock().unwrap();
    assert!(
        result.is_err()
            && completed_without_drain
            && state.fenced
            && state.epoch == epoch
            && state.election.is_none()
            && state
                .manual
                .as_ref()
                .map(|manual| (manual.deadline, manual.master_offset))
                == Some((manual_deadline, Some(123)))
            && state.own.master.as_deref() == Some(fixture.master.as_str()),
        "CLUSTER_PROMOTION_FENCED_PROGRESS_CHANGED: fenced tick mutated election, epoch or manual state or entered admission"
    );
    drop(state);
    assert_eq!(std::fs::read(&fixture.cluster.file).unwrap(), saved);
    assert!(!fixture.shared.clients.pause_active());
    fixture.assert_value();
}

fn manual_deadline_after_admission_drain(expire: bool) {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let master_offset = fixture.shared.follower.offset();
    {
        let mut state = fixture.cluster.state.lock().unwrap();
        // Reuse the real vote certificate and exercise the state after a
        // manual election has acquired quorum. The manual-start/paused-offset
        // wire exchange is outside this oracle; admission and role publication
        // below use the actual runtime. A distant deadline makes its passage
        // a controlled state interleave rather than a wall-clock assertion.
        state.manual = Some(super::Manual {
            deadline: Instant::now() + Duration::from_secs(3600),
            master_offset: Some(master_offset),
        });
    }
    let saved = std::fs::read(&fixture.cluster.file).unwrap();
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"GET", KEY]);
    let args = Args::from_spans(&bytes, &spans);
    let activity =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    let mut reply = Vec::new();
    assert!(matches!(
        fixture
            .cluster
            .route(args, false, true, session.route_keys(args), &mut reply),
        Route::Local
    ));
    assert!(reply.is_empty());
    let cluster = fixture.cluster.clone();
    let (send, completion) = mpsc::channel();
    let worker = thread::spawn(move || send.send(cluster.progress()).unwrap());
    let until = Instant::now() + WAIT;
    let early = loop {
        match completion.try_recv() {
            Ok(result) => break Some(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                break Some(Err(io::Error::other("manual progress worker disconnected")));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if fixture.shared.clients.pause_active() || Instant::now() >= until {
            break None;
        }
        thread::yield_now();
    };
    let completed_early = early.is_some();
    let gate_closed = fixture.shared.clients.pause_active();
    let replica_before_completion = fixture.shared.follower.active();
    let adjusted = gate_closed
        && fixture
            .cluster
            .state
            .try_lock()
            .ok()
            .is_some_and(|mut state| {
                if state.own.master.as_deref() != Some(fixture.master.as_str())
                    || state.election.as_ref().map(|(current, _, _)| *current) != Some(epoch)
                {
                    return false;
                }
                let Some(manual) = state.manual.as_mut() else {
                    return false;
                };
                if expire {
                    manual.deadline = Instant::now() - Duration::from_secs(1);
                }
                true
            });
    let database = Database::new(&*fixture.db, 0).with_waiters(&fixture.shared);
    let read = execute_version(&database, args, &mut reply, RespVersion::Resp2);
    drop(activity);
    let result = early.unwrap_or_else(|| completion.recv_timeout(WAIT).unwrap());
    worker.join().unwrap();
    read.unwrap();
    result.unwrap();
    assert_eq!(reply, b"$8\r\nretained\r\n");
    assert!(!fixture.shared.clients.pause_active());
    assert!(
        !completed_early && gate_closed && replica_before_completion && adjusted,
        "CLUSTER_PROMOTION_MANUAL_SETUP: early={completed_early} gate={gate_closed} replica={replica_before_completion} adjusted={adjusted}"
    );
    if expire {
        let state = fixture.cluster.state.lock().unwrap();
        assert!(
            state.own.master.as_deref() == Some(fixture.master.as_str())
                && state.owner(slot(KEY)).map(|node| node.id.as_str())
                    == Some(fixture.master.as_str())
                && state.own.epoch == 1
                && state.epoch == epoch
                && state.manual.is_none()
                && state.election.is_none()
                && !state.fenced
                && fixture.shared.follower.active()
                && std::fs::read(&fixture.cluster.file).unwrap() == saved,
            "CLUSTER_PROMOTION_EXPIRED_MANUAL: admission drain consumed an expired manual certificate or changed the durable/native role"
        );
        drop(state);
        fixture.assert_saved_role(epoch, true);
        fixture.assert_value();
    } else {
        fixture.assert_promoted(epoch);
        assert!(fixture.cluster.state.lock().unwrap().manual.is_none());
    }
}

#[test]
fn automatic_promotion_expires_manual_election_after_admission_drain() {
    manual_deadline_after_admission_drain(true);
}

#[test]
fn automatic_promotion_keeps_valid_manual_election_after_admission_drain() {
    manual_deadline_after_admission_drain(false);
}

#[test]
fn replica_reset_barrier_failure_keeps_the_saved_role_and_fences_routing() {
    let fixture = Fixture::new();
    fixture.db.reject_barrier.store(true, Ordering::SeqCst);
    let mut out = Vec::new();
    let error = fixture
        .cluster
        .reset(&*fixture.db, None, &mut out)
        .unwrap_err();
    assert_eq!(error.to_string(), "injected RESET barrier failure");
    assert!(out.is_empty());
    assert!(fixture.cluster.routing_fenced());
    assert!(fixture.shared.follower.active());
    fixture.assert_saved_role(10, true);
    Engine::get(&*fixture.db, KEY, |value| assert!(value.is_none())).unwrap();
}

#[test]
fn replica_reset_role_unwind_fences_the_published_primary() {
    let fixture = Fixture::new();
    fixture.db.interrupt_promotion.store(true, Ordering::SeqCst);
    let mut out = Vec::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        fixture.cluster.reset(&*fixture.db, None, &mut out)
    }));
    assert!(result.is_err());
    assert!(out.is_empty());
    assert!(fixture.cluster.routing_fenced());
    assert!(fixture.shared.follower.active());
    fixture.assert_saved_role(10, false);
}
