//! Normal packets through the actual bus accept path, with an admitted service
//! writer stopped after routing/role checks. No elapsed-time assertion proves
//! ordering: either acceptance completes or the real admission gate closes.
use super::{accept, accept_reply, packet};
use crate::{
    client::pause::Admission,
    cluster::{Cluster, Manual, Node, Route, State, pending::Pending},
    database::Database,
    engine::{Engine, Memory, execute_version},
    hash_slot::slot,
    replication::{effects, follower},
    resp::Args,
    resp_codec::RespVersion,
    session::Waiters,
    transaction::test_support,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    io,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const KEY: &[u8] = b"{\0}:demotion";
const VALUE: &[u8] = b"accepted";
const WAIT: Duration = Duration::from_secs(10);
const ORDER: &str = "CLUSTER_DEMOTION_ADMISSION_ORDER";
const FAILURE: &str = "CLUSTER_DEMOTION_CONFIGURE_FAILURE";

thread_local! {
    static INTERRUPT_AFTER_OBSERVATION: Cell<bool> = const { Cell::new(false) };
    static REJECT_MANAGER: Cell<Option<&'static str>> = const { Cell::new(None) };
}

pub(super) fn after_observation_if_armed() {
    assert!(
        !INTERRUPT_AFTER_OBSERVATION.replace(false),
        "interrupted cluster routing publication"
    );
}

pub(super) fn reject_manager_if_armed(name: &'static str) -> io::Result<()> {
    if REJECT_MANAGER.get() == Some(name) {
        REJECT_MANAGER.set(None);
        Err(io::Error::other("injected cluster manager spawn rejection"))
    } else {
        Ok(())
    }
}

fn node(number: u8, slots: std::ops::RangeInclusive<u16>) -> Node {
    let mut bitmap = vec![0; 2048];
    for slot in slots {
        bitmap[usize::from(slot) / 8] |= 1 << (slot % 8);
    }
    Node {
        id: format!("{number:040x}"),
        shard_id: format!("{number:040x}"),
        address: ([127, 0, 0, 1], 6379 + u16::from(number)).into(),
        bus: 16379 + u16::from(number),
        epoch: 1,
        offset: 0,
        slots: bitmap,
        last: Instant::now(),
        master: None,
        failed: false,
    }
}

struct Fixture {
    db: Arc<Memory>,
    shared: Arc<Waiters>,
    cluster: Arc<Cluster>,
    directory: PathBuf,
    // Reserve the only data address configure may connect to. This fixture
    // never accepts or serves a connection, and cleanup closes the follower.
    _upstream: TcpListener,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-demotion-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let upstream = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        // Use the ordinary production runtime binder so its client registry,
        // follower and native expiry callback have their real associations.
        // Cluster CONFIG is unset in unit tests, so no bus listener is started.
        let (db, shared) = crate::runtime::bind(
            Memory::new(4),
            ([127, 0, 0, 1], 0).into(),
            Default::default(),
        )
        .unwrap();
        assert!(shared.cluster.is_none());
        let own = node(1, 0..=5460);
        let second = node(2, 5461..=10922);
        let third = node(3, 10923..=16383);
        let mut successor = node(4, 0..=5460);
        successor.address = upstream.local_addr().unwrap();
        successor.master = Some(own.id.clone());
        successor.shard_id = own.shard_id.clone();
        let mut remote_successor = node(5, 5461..=10922);
        remote_successor.master = Some(second.id.clone());
        remote_successor.shard_id = second.shard_id.clone();
        let state = State {
            own,
            internal_secret: [b'0'; 40],
            nodes: [second, third, successor, remote_successor]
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
            epoch: 1,
            voted_epoch: 0,
            election: None,
            manual: None,
            paused_until: None,
            paused_offset: None,
            reports: BTreeMap::new(),
            sent: 0,
            received: 0,
            fenced: false,
        };
        let cluster = Arc::new(Self::view(&directory, "local", state, &shared));
        cluster.save(&mut cluster.state.lock().unwrap()).unwrap();
        assert!(cluster.state.lock().unwrap().healthy(cluster.timeout));
        assert_eq!(slot(KEY), 0);
        Self {
            db,
            shared,
            cluster,
            directory,
            _upstream: upstream,
        }
    }

    fn view(directory: &std::path::Path, name: &str, state: State, shared: &Waiters) -> Cluster {
        Cluster {
            links: Default::default(),
            migration: Default::default(),
            state: Mutex::new(state),
            file: directory.join(format!("{name}.conf")),
            timeout: Duration::from_secs(3600),
            broker: shared.channels.clone(),
            shards: shared.shards.clone(),
            _lock: std::fs::File::create(directory.join(format!("{name}.lock"))).unwrap(),
            primary: shared.primary.clone(),
            follower: shared.follower.clone(),
        }
    }

    fn announcement(&self, number: u8, promote: bool) -> (Vec<u8>, SocketAddr) {
        self.announcement_kind(number, promote, 1)
    }

    fn announcement_kind(&self, number: u8, promote: bool, kind: u16) -> (Vec<u8>, SocketAddr) {
        let mut state = self.cluster.state.lock().unwrap().clone();
        let id = format!("{number:040x}");
        let mut peer = state.nodes.remove(&id).unwrap();
        if promote {
            peer.master = None;
            peer.epoch = 5;
            state.epoch = 5;
        }
        let previous = std::mem::replace(&mut state.own, peer);
        state.nodes.insert(previous.id.clone(), previous);
        let peer = Self::view(
            &self.directory,
            &format!("peer-{number}"),
            state,
            &self.shared,
        );
        peer.save(&mut peer.state.lock().unwrap()).unwrap();
        assert!(peer.state.lock().unwrap().healthy(peer.timeout));
        let remote = {
            let state = peer.state.lock().unwrap();
            SocketAddr::new(state.own.address.ip(), state.own.bus)
        };
        (packet(&peer, kind, false).unwrap(), remote)
    }

    fn update_announcement(&self) -> (Vec<u8>, SocketAddr, Node) {
        let mut state = self.cluster.state.lock().unwrap().clone();
        let target = state.nodes.get_mut(&format!("{:040x}", 4)).unwrap();
        target.master = None;
        target.epoch = 5;
        let target = target.clone();
        state.epoch = 5;
        // A third primary reports the successor's normal UPDATE. The sender
        // retains its original slots; only the payload target takes our slots.
        let sender = state.nodes.remove(&format!("{:040x}", 3)).unwrap();
        let old = std::mem::replace(&mut state.own, sender);
        state.nodes.insert(old.id.clone(), old);
        let peer = Self::view(&self.directory, "update-sender", state, &self.shared);
        peer.save(&mut peer.state.lock().unwrap()).unwrap();
        assert!(peer.state.lock().unwrap().healthy(peer.timeout));
        let mut bytes = packet(&peer, 7, false).unwrap();
        bytes.extend_from_slice(&target.epoch.to_be_bytes());
        bytes.extend_from_slice(target.id.as_bytes());
        bytes.extend_from_slice(&target.slots);
        let length = bytes.len() as u32;
        bytes[4..8].copy_from_slice(&length.to_be_bytes());
        let own = &peer.state.lock().unwrap().own;
        (bytes, SocketAddr::new(own.address.ip(), own.bus), target)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // This invalidates the receiver's epoch and shuts down its owned socket
        // before the reserved loopback endpoint and runtime are released.
        let _ = self.shared.follower.configure(None);
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn words(parts: &[&[u8]]) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for part in parts {
        let start = bytes.len();
        bytes.extend_from_slice(part);
        spans.push((start, bytes.len()));
    }
    (bytes, spans)
}

struct Observed {
    completed_before_write: bool,
    gate_closed: bool,
    state_available: bool,
    owner_before_write: Option<String>,
    master_before_write: Option<String>,
    replica_before_write: bool,
}

fn admitted_writer(history_active: bool, peer: u8, promote: bool, update: bool) -> Observed {
    let fixture = Fixture::new();
    let (message, remote, update_target) = if update {
        let (message, remote, target) = fixture.update_announcement();
        (message, remote, Some(target))
    } else {
        let (message, remote) = fixture.announcement(peer, promote);
        (message, remote, None)
    };
    if history_active {
        fixture.shared.primary.enable(&*fixture.db).unwrap();
    }
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"SET", KEY, VALUE]);
    let args = Args::from_spans(&bytes, &spans);
    let activity =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    let mut routed = Vec::new();
    assert!(matches!(
        fixture
            .cluster
            .route(args, false, false, session.route_keys(args), &mut routed),
        Route::Local
    ));
    assert!(routed.is_empty());
    assert!(!fixture.shared.follower.active());
    // These are exactly the service's completed routing/role checkpoints.
    // Retain admission and, in the active case, history until SET publishes.
    let mut history = fixture.shared.primary.lock_if_active();
    if let Some(history) = history.as_mut() {
        fixture.shared.primary.preflight(history, &*fixture.db);
    }
    let cluster = fixture.cluster.clone();
    let (send, completion) = mpsc::channel();
    let worker = thread::spawn(move || {
        send.send(accept(&cluster, &message, remote)).unwrap();
    });
    let until = Instant::now() + WAIT;
    let early = loop {
        match completion.try_recv() {
            Ok(result) => break Some(result),
            Err(mpsc::TryRecvError::Disconnected) => {
                break Some(Err(io::Error::other("accept worker disconnected")));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if fixture.shared.clients.pause_active() || Instant::now() >= until {
            break None;
        }
        thread::yield_now();
    };
    let before = fixture.cluster.state.try_lock().ok().map(|state| {
        (
            state.owner(slot(KEY)).map(|owner| owner.id.clone()),
            state.own.master.clone(),
        )
    });
    let observed = Observed {
        completed_before_write: early.is_some(),
        gate_closed: fixture.shared.clients.pause_active(),
        state_available: before.is_some(),
        owner_before_write: before.as_ref().and_then(|(owner, _)| owner.clone()),
        master_before_write: before.and_then(|(_, master)| master),
        replica_before_write: fixture.shared.follower.active(),
    };
    let boundary_observed = observed.completed_before_write || observed.gate_closed;
    let database = Database::new(&*fixture.db, 0).with_waiters(&fixture.shared);
    let effect = effects::Command::begin(&database, 0, args);
    let mut reply = Vec::new();
    let write = execute_version(&database, args, &mut reply, RespVersion::Resp2);
    effect.finish(&database, 0, args, &reply);
    if write.is_ok()
        && let Some(history) = history.as_mut()
    {
        fixture.shared.primary.capture(history, &*fixture.db);
    }
    // Release both gates before any assertion or timeout can fail the test.
    drop(history);
    drop(activity);
    let accepted = early.unwrap_or_else(|| completion.recv_timeout(WAIT).unwrap());
    worker.join().unwrap();
    write.unwrap();
    assert_eq!(accepted.unwrap(), if update { 7 } else { 1 });
    assert_eq!(reply, b"+OK\r\n");
    assert_eq!(
        Engine::get(&*fixture.db, KEY, |row| row.map(<[u8]>::to_vec)).unwrap(),
        Some(nazo_state::native::encode_string(VALUE).into_owned())
    );
    if let Some(target) = update_target {
        {
            let state = fixture.cluster.state.lock().unwrap();
            assert_eq!(
                state.owner(slot(KEY)).map(|owner| &owner.id),
                Some(&target.id)
            );
        }
        super::update_tests::assert_follows(
            &fixture.cluster,
            &fixture.directory,
            &target,
            "CLUSTER_UPDATE_ADMISSION_FINAL_UPSTREAM",
        );
        assert!(!fixture.shared.clients.pause_active());
    }
    assert!(
        boundary_observed,
        "accept never reached a completion or admission boundary"
    );
    println!(
        "{ORDER} history_active={history_active} peer={peer} promote={promote} update={update} early={} gate_closed={} state_available={} replica_before_write={}",
        observed.completed_before_write,
        observed.gate_closed,
        observed.state_available,
        observed.replica_before_write
    );
    observed
}

#[test]
fn automatic_demotion_waits_for_admitted_service_write_without_history() {
    let observed = admitted_writer(false, 4, true, false);
    assert!(
        !observed.completed_before_write
            && observed.gate_closed
            && observed.state_available
            && observed.owner_before_write.as_deref() == Some(format!("{:040x}", 1).as_str())
            && observed.master_before_write.is_none()
            && !observed.replica_before_write,
        "{ORDER}: cluster owners/role became visible before the admitted SET committed"
    );
}

#[test]
fn automatic_demotion_waits_for_admitted_service_write_with_history() {
    let observed = admitted_writer(true, 4, true, false);
    assert!(
        !observed.completed_before_write
            && observed.gate_closed
            && observed.state_available
            && observed.owner_before_write.as_deref() == Some(format!("{:040x}", 1).as_str())
            && observed.master_before_write.is_none()
            && !observed.replica_before_write,
        "{ORDER}: holding primary history did not order automatic demotion after SET"
    );
}

#[test]
fn update_target_waits_for_admitted_service_write_when_sender_is_unchanged() {
    let observed = admitted_writer(true, 3, false, true);
    assert!(
        !observed.completed_before_write
            && observed.gate_closed
            && observed.state_available
            && observed.owner_before_write.as_deref() == Some(format!("{:040x}", 1).as_str())
            && observed.master_before_write.is_none()
            && !observed.replica_before_write,
        "{ORDER}: UPDATE target changed locally served slots before admitted SET committed"
    );
}

#[test]
fn unchanged_heartbeat_does_not_drain_an_admitted_service_write() {
    let observed = admitted_writer(true, 4, false, false);
    assert!(
        observed.completed_before_write && !observed.gate_closed && !observed.replica_before_write,
        "CLUSTER_HEARTBEAT_UNNECESSARY_DRAIN"
    );
}

#[test]
fn remote_slot_transfer_does_not_drain_a_local_service_write() {
    let observed = admitted_writer(true, 5, true, false);
    assert!(
        observed.completed_before_write && !observed.gate_closed && !observed.replica_before_write,
        "CLUSTER_REMOTE_TOPOLOGY_UNNECESSARY_DRAIN"
    );
}

#[test]
fn synchronous_reply_after_pending_publish_does_not_reenter_admission() {
    for update in [false, true] {
        let (send, completion) = mpsc::channel();
        let worker = thread::spawn(move || {
            let fixture = Fixture::new();
            let (message, remote, update_target) = if update {
                let (message, remote, target) = fixture.update_announcement();
                (message, remote, Some(target))
            } else {
                let (message, remote) = fixture.announcement(4, true);
                (message, remote, None)
            };
            let session = test_support::session(&fixture.shared);
            let (bytes, spans) = words(&[b"CLUSTER", b"BUMPEPOCH"]);
            let args = Args::from_spans(&bytes, &spans);
            let admission = fixture.shared.clients.admit_command(
                &session.record,
                session.pause_barrier(args),
                || session.pause_classification(args),
            );
            assert!(matches!(admission, Admission::Exclusive { .. }));
            fixture.shared.primary.enable(&*fixture.db).unwrap();
            let history = fixture.shared.primary.lock_if_active();
            let role = fixture.shared.follower.role_view();
            let mut pending = None;
            fixture
                .db
                .command_scope(|_| {
                    pending = Some(Pending::begin(&fixture.cluster, role)?);
                    let mut reply = Vec::new();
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
            // This is the lock context of an EXEC's deferred transport effects:
            // native storage and Pending state are released, outer history and
            // Exclusive admission are still owned by this exact command.
            let previous = fixture.cluster.state.lock().unwrap().clone();
            let saved = std::fs::read(&fixture.cluster.file).unwrap();
            let synchronous = accept_reply(&fixture.cluster, &message, remote).unwrap_err();
            assert_eq!(
                synchronous.to_string(),
                "local topology change requires background admission"
            );
            {
                let state = fixture.cluster.state.lock().unwrap();
                assert_eq!(state.own.master, previous.own.master);
                assert_eq!(state.own.slots, previous.own.slots);
                assert_eq!(state.owners, previous.owners);
                assert_eq!(state.epoch, previous.epoch);
                assert_eq!(state.received, previous.received);
                assert_eq!(state.internal_secret, previous.internal_secret);
                assert!(!state.fenced);
            }
            assert_eq!(std::fs::read(&fixture.cluster.file).unwrap(), saved);
            assert!(!fixture.shared.follower.active());
            drop(history);
            drop(admission);
            // A separately supplied normal background announcement can apply the
            // transition. The rejected reply neither queues it nor promises it.
            let background = accept(&fixture.cluster, &message, remote).unwrap();
            if let Some(target) = update_target {
                super::update_tests::assert_follows(
                    &fixture.cluster,
                    &fixture.directory,
                    &target,
                    "CLUSTER_UPDATE_REPLY_BACKGROUND_FINAL_UPSTREAM",
                );
            }
            let state = fixture.cluster.state.lock().unwrap();
            let role = state.own.master.clone();
            drop(state);
            send.send((background, role, fixture.shared.follower.active()))
                .unwrap();
        });
        let (background, role, replica) = completion.recv_timeout(WAIT).expect(
            "CLUSTER_EXPLICIT_TRANSITION_REENTERED: synchronous reply deadlocked its caller",
        );
        worker.join().unwrap();
        assert_eq!(background, if update { 7 } else { 1 });
        assert_eq!(role, Some(format!("{:040x}", 4)));
        assert!(replica);
    }
}

#[test]
fn steady_synchronous_heartbeat_and_vote_reply_keep_control_progress() {
    let fixture = Fixture::new();
    let (heartbeat, remote) = fixture.announcement(2, false);
    let (vote, vote_remote) = fixture.announcement_kind(2, false, 6);
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"CLUSTER", b"BUMPEPOCH"]);
    let args = Args::from_spans(&bytes, &spans);
    let admission =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(admission, Admission::Exclusive { .. }));
    fixture.shared.primary.enable(&*fixture.db).unwrap();
    let history = fixture.shared.primary.lock_if_active();
    assert_eq!(
        accept_reply(&fixture.cluster, &heartbeat, remote).unwrap(),
        1
    );
    assert_eq!(
        accept_reply(&fixture.cluster, &vote, vote_remote).unwrap(),
        6
    );
    drop(history);
    drop(admission);
    let state = fixture.cluster.state.lock().unwrap();
    assert!(state.own.master.is_none());
    assert!(!state.fenced);
    assert!(!fixture.shared.clients.pause_active());
}

#[test]
fn synchronous_manual_pause_reply_records_current_primary_offset() {
    let fixture = Fixture::new();
    let (promotion, remote) = fixture.announcement(4, true);
    assert_eq!(accept(&fixture.cluster, &promotion, remote).unwrap(), 1);
    fixture.cluster.state.lock().unwrap().manual = Some(Manual {
        deadline: Instant::now() + WAIT,
        master_offset: None,
    });
    let (mut reply, remote) = fixture.announcement(4, false);
    reply[2253] |= 1;
    reply[32..40].copy_from_slice(&37u64.to_be_bytes());
    let session = test_support::session(&fixture.shared);
    let (bytes, spans) = words(&[b"CLUSTER", b"FAILOVER"]);
    let args = Args::from_spans(&bytes, &spans);
    let admission =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    assert!(matches!(admission, Admission::Exclusive { .. }));
    fixture.shared.primary.enable(&*fixture.db).unwrap();
    let history = fixture.shared.primary.lock_if_active();
    assert_eq!(accept_reply(&fixture.cluster, &reply, remote).unwrap(), 1);
    drop(history);
    drop(admission);
    let state = fixture.cluster.state.lock().unwrap();
    assert_eq!(
        state.own.master.as_deref(),
        Some(format!("{:040x}", 4).as_str())
    );
    assert_eq!(state.manual.as_ref().unwrap().master_offset, Some(37));
    assert!(!state.fenced);
    assert!(!fixture.shared.clients.pause_active());
}

#[test]
fn interrupted_route_publication_fences_before_reopening_admission() {
    let fixture = Fixture::new();
    let (message, remote) = fixture.announcement(4, true);
    assert!(!INTERRUPT_AFTER_OBSERVATION.replace(true));
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        accept(&fixture.cluster, &message, remote)
    }));
    INTERRUPT_AFTER_OBSERVATION.set(false);
    let payload = interrupted.expect_err("configured interruption must unwind");
    let description = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    assert!(
        description.is_some_and(|value| value.contains("interrupted cluster routing publication"))
    );
    assert!(fixture.cluster.state.is_poisoned());
    let state = fixture
        .cluster
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(
        state.fenced,
        "incomplete routing publication must be fenced"
    );
    drop(state);
    assert!(
        fixture.cluster.state.is_poisoned(),
        "poison must remain visible"
    );
    assert!(!fixture.shared.clients.pause_active());
    assert!(!fixture.shared.follower.active());
}

#[test]
fn failed_demotion_transport_fences_or_preserves_the_previous_role() {
    let fixture = Fixture::new();
    let (message, remote) = fixture.announcement(4, true);
    let error = follower::with_rejected_transport(|| accept(&fixture.cluster, &message, remote))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("injected replica transport start rejection")
    );
    let state = fixture.cluster.state.lock().unwrap();
    let consistent = state.fenced
        || (state.own.master.is_none()
            && state
                .owner(slot(KEY))
                .is_some_and(|owner| owner.id == state.own.id));
    drop(state);
    let session = test_support::session(&fixture.shared);
    let args = Args::from_spans(b"PING", &[(0, 4)]);
    let admission =
        fixture
            .shared
            .clients
            .admit_command(&session.record, session.pause_barrier(args), || {
                session.pause_classification(args)
            });
    let released = matches!(admission, Admission::Active { .. });
    drop(admission);
    assert!(!fixture.shared.follower.active());
    assert!(
        released && !fixture.shared.clients.pause_active(),
        "{FAILURE}: transition guard leaked"
    );
    assert!(
        consistent,
        "{FAILURE}: new cluster role remained unfenced after transport rejection"
    );
}

#[test]
fn manager_start_failure_releases_listener_before_return() {
    let fixture = Fixture::new();
    for name in ["nazo-cluster-accept", "nazo-cluster-gossip"] {
        // Transfer an already-bound disposable listener to the production
        // startup owner, so there is no free-port gap in this setup.
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        assert!(REJECT_MANAGER.replace(Some(name)).is_none());
        let result = super::start_with_listener(&fixture.cluster, listener);
        REJECT_MANAGER.set(None);
        assert_eq!(
            result.unwrap_err().to_string(),
            "injected cluster manager spawn rejection"
        );
        let rebound = TcpListener::bind(address).expect("failed startup retained its listener");
        drop(rebound);
        let state = fixture.cluster.state.lock().unwrap();
        assert_eq!((state.sent, state.received), (0, 0));
        assert!(state.own.master.is_none());
        assert!(!state.fenced);
    }
}
