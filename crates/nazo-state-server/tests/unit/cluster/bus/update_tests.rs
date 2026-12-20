//! Real native bus packets through accept, followed by the same durable-state
//! decoder as ordinary startup. These tests do not hand-implement acceptance.
use super::{HEADER, accept, packet};
use crate::{
    client::pause::Admission,
    cluster::{Cluster, Node, Route, State},
    engine::Memory,
    replication::follower,
    resp::Args,
    session::Waiters,
    transaction::test_support,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const LAST: u16 = 5460;
const TARGET: u8 = 4;
const REPORTER: u8 = 3;
const UNCHANGED: &str = "CLUSTER_UPDATE_UNCHANGED_REPORTER_ROLE";
const CHANGED: &str = "CLUSTER_UPDATE_CHANGED_REPORTER_ROLE";
const WITNESS: &str = "CLUSTER_UPDATE_FINAL_WITNESS_ROLE";

fn id(number: u8) -> String {
    format!("{number:040x}")
}

fn bitmap(slots: impl IntoIterator<Item = u16>) -> Vec<u8> {
    let mut result = vec![0; 2048];
    for slot in slots {
        result[usize::from(slot) / 8] |= 1 << (slot % 8);
    }
    result
}

fn node(number: u8, slots: impl IntoIterator<Item = u16>) -> Node {
    Node {
        id: id(number),
        shard_id: id(number),
        address: ([127, 0, 0, 1], 6379 + u16::from(number)).into(),
        bus: 16379 + u16::from(number),
        epoch: 1,
        offset: 0,
        slots: bitmap(slots),
        last: Instant::now(),
        master: None,
        failed: false,
    }
}

struct Runtime {
    _db: Arc<Memory>,
    shared: Arc<Waiters>,
}

impl Runtime {
    fn new() -> Self {
        // Normal runtime binding installs the real native role callback and
        // follower transport. With CONFIG unset it starts no cluster bus.
        let (db, shared) = crate::runtime::bind(
            Memory::new(4),
            ([127, 0, 0, 1], 0).into(),
            Default::default(),
        )
        .unwrap();
        assert!(shared.cluster.is_none());
        Self { _db: db, shared }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // Revoke any receiver epoch and owned socket before its endpoints go
        // away, including on a failed parent assertion.
        let _ = self.shared.follower.configure(None);
    }
}

struct Fixture {
    runtime: Runtime,
    cluster: Arc<Cluster>,
    directory: PathBuf,
    target_address: SocketAddr,
    changed_reporter_address: SocketAddr,
    // Every possible follow target is a reserved local address. No test
    // accepts a connection, contacts an external node, or runs a bus worker.
    _endpoints: Vec<TcpListener>,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-update-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let endpoints = (0..3)
            .map(|_| TcpListener::bind(("127.0.0.1", 0)).unwrap())
            .collect::<Vec<_>>();
        let runtime = Runtime::new();
        let own = node(1, 0..=LAST);
        let second = node(2, LAST + 1..=10922);
        let mut reporter = node(REPORTER, 10923..=16383);
        reporter.address = endpoints[0].local_addr().unwrap();
        let mut target = node(TARGET, 0..=LAST);
        target.address = endpoints[1].local_addr().unwrap();
        target.master = Some(own.id.clone());
        target.shard_id = own.shard_id.clone();
        let target_address = target.address;
        let changed_reporter_address = endpoints[2].local_addr().unwrap();
        let state = State {
            own,
            internal_secret: [b'0'; 40],
            nodes: [second, reporter, target]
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
        let cluster = Arc::new(Self::view(&directory, "local", state, &runtime.shared));
        cluster.save(&mut cluster.state.lock().unwrap()).unwrap();
        assert!(cluster.state.lock().unwrap().healthy(cluster.timeout));
        Self {
            runtime,
            cluster,
            directory,
            target_address,
            changed_reporter_address,
            _endpoints: endpoints,
        }
    }

    fn view(directory: &Path, name: &str, state: State, shared: &Waiters) -> Cluster {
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

    fn target(&self, epoch: u64, slots: impl IntoIterator<Item = u16>) -> Node {
        let mut target = self.cluster.state.lock().unwrap().nodes[&id(TARGET)].clone();
        target.master = None;
        target.epoch = epoch;
        target.slots = bitmap(slots);
        target
    }

    fn sender(&self, number: u8) -> Node {
        self.cluster.state.lock().unwrap().nodes[&id(number)].clone()
    }

    fn announcement(&self, sender: Node, kind: u16, current_epoch: u64) -> (Vec<u8>, SocketAddr) {
        let mut state = self.cluster.state.lock().unwrap().clone();
        state.nodes.remove(&sender.id);
        state.epoch = state.epoch.max(current_epoch);
        let previous = std::mem::replace(&mut state.own, sender);
        state.nodes.insert(previous.id.clone(), previous);
        let peer = Self::view(
            &self.directory,
            "packet-source",
            state,
            &self.runtime.shared,
        );
        peer.save(&mut peer.state.lock().unwrap()).unwrap();
        let message = packet(&peer, kind, false).unwrap();
        let state = peer.state.lock().unwrap();
        let remote = SocketAddr::new(state.own.address.ip(), state.own.bus);
        (message, remote)
    }

    fn update_message(&self, sender: Node, target: &Node) -> (Vec<u8>, SocketAddr) {
        let (mut message, remote) = self.announcement(sender, 7, target.epoch);
        assert_eq!(message.len(), HEADER);
        message.extend_from_slice(&target.epoch.to_be_bytes());
        message.extend_from_slice(target.id.as_bytes());
        message.extend_from_slice(&target.slots);
        let length = message.len() as u32;
        message[4..8].copy_from_slice(&length.to_be_bytes());
        (message, remote)
    }

    fn update(&self, sender: Node, target: &Node) {
        let (message, remote) = self.update_message(sender, target);
        assert_eq!(accept(&self.cluster, &message, remote).unwrap(), 7);
    }

    fn heartbeat(&self, sender: Node) {
        let (message, remote) = self.announcement(sender, 1, 1);
        assert_eq!(accept(&self.cluster, &message, remote).unwrap(), 1);
    }

    fn observations(&self) -> (Role, Role) {
        observations(&self.cluster, &self.directory)
    }

    fn assert_follows(&self, expected: &Node, marker: &str) {
        assert_follows(&self.cluster, &self.directory, expected, marker);
    }

    fn assert_primary(&self, slots: impl IntoIterator<Item = u16>, marker: &str) {
        let observations = self.observations();
        let wanted = Role {
            master: None,
            epoch: 1,
            shard: id(1),
            slots: bitmap(slots),
            upstream: None,
            fenced: false,
        };
        assert_eq!(
            observations.0, wanted,
            "{marker}: primary changed unexpectedly"
        );
        assert_eq!(
            observations.1, wanted,
            "{marker}: reopened primary changed unexpectedly"
        );
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.runtime.shared.follower.configure(None);
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[derive(Debug, PartialEq)]
struct Role {
    master: Option<String>,
    epoch: u64,
    shard: String,
    slots: Vec<u8>,
    upstream: Option<SocketAddr>,
    fenced: bool,
}

impl Role {
    fn read(state: &State, upstream: Option<SocketAddr>) -> Self {
        Self {
            master: state.own.master.clone(),
            epoch: state.own.epoch,
            shard: state.own.shard_id.clone(),
            slots: state.own.slots.clone(),
            upstream,
            fenced: state.fenced,
        }
    }
}

fn observations(cluster: &Cluster, directory: &Path) -> (Role, Role) {
    let (live, own_address, own_bus) = {
        let state = cluster.state.lock().unwrap();
        (
            Role::read(&state, cluster.follower.role_view().upstream()),
            state.own.address,
            state.own.bus,
        )
    };
    // State::restore is extracted unchanged from Cluster::open and is also
    // called by production startup. Refresh matches open's initial save.
    let mut restored = State::restore(&cluster.file, own_address, own_bus).unwrap();
    restored.refresh();
    let reopened_runtime = Runtime::new();
    let reopened = Fixture::view(directory, "reopened", restored, &reopened_runtime.shared);
    reopened.resume().unwrap();
    let durable = Role::read(
        &reopened.state.lock().unwrap(),
        reopened_runtime.shared.follower.role_view().upstream(),
    );
    (live, durable)
}

/// Shared with the admitted-writer fixture so ordering and the durable final
/// target are checked on the same UPDATE, using production restore/resume.
pub(super) fn assert_follows(cluster: &Cluster, directory: &Path, expected: &Node, marker: &str) {
    let observations = observations(cluster, directory);
    let wanted = Role {
        master: Some(expected.id.clone()),
        epoch: expected.epoch,
        shard: expected.shard_id.clone(),
        slots: expected.slots.clone(),
        upstream: Some(expected.address),
        fenced: false,
    };
    println!(
        "{marker} live_master={:?} live_epoch={} live_upstream={:?} reopened_master={:?} reopened_epoch={} reopened_upstream={:?}",
        observations.0.master,
        observations.0.epoch,
        observations.0.upstream,
        observations.1.master,
        observations.1.epoch,
        observations.1.upstream
    );
    assert_eq!(
        observations.0, wanted,
        "{marker}: live role did not follow the final slot owner"
    );
    assert_eq!(
        observations.1, wanted,
        "{marker}: durable reopen did not restore the final slot owner"
    );
}

#[test]
fn unchanged_reporter_update_follows_payload_winner() {
    let fixture = Fixture::new();
    let target = fixture.target(5, 0..=LAST);
    fixture.update(fixture.sender(REPORTER), &target);
    fixture.assert_follows(&target, UNCHANGED);
}

#[test]
fn metadata_changed_reporter_update_follows_payload_winner() {
    let fixture = Fixture::new();
    let target = fixture.target(5, 0..=LAST);
    let mut reporter = fixture.sender(REPORTER);
    reporter.address = fixture.changed_reporter_address;
    fixture.update(reporter, &target);
    fixture.assert_follows(&target, CHANGED);
}

#[test]
fn payload_finishes_a_partial_header_transfer_and_becomes_the_upstream() {
    let fixture = Fixture::new();
    let mut reporter = fixture.sender(REPORTER);
    reporter.epoch = 5;
    reporter.slots = bitmap((LAST / 2 + 1..=LAST).chain(10923..=16383));
    // The header takes the higher local slots first. The lower remaining
    // range is then transferred by the payload, so its final owner supplies
    // the new upstream. Do not retain a witness from the removed high range.
    let target = fixture.target(6, 0..=LAST / 2);
    fixture.update(reporter, &target);
    fixture.assert_follows(&target, "CLUSTER_UPDATE_FINAL_TRANSFER_CONTROL");
}

#[test]
fn payload_reassigns_the_slot_that_header_used_to_empty_the_local_primary() {
    let fixture = Fixture::new();
    let mut reporter = fixture.sender(REPORTER);
    reporter.epoch = 5;
    reporter.slots = bitmap((0..=LAST).chain(10923..=16383));
    // Header takes every old local slot first. The later UPDATE payload
    // transfers only the final witness. Resolve that witness after both
    // observations even though the original local range now has two owners.
    let target = fixture.target(6, [LAST]);
    fixture.update(reporter, &target);
    fixture.assert_follows(&target, WITNESS);
}

#[test]
fn payload_leaves_the_final_local_slot_with_the_reporter() {
    let fixture = Fixture::new();
    let mut reporter = fixture.sender(REPORTER);
    reporter.epoch = 5;
    reporter.slots = bitmap((0..=LAST).chain(10923..=16383));
    let target = fixture.target(6, 0..=LAST / 2);
    fixture.update(reporter.clone(), &target);
    // The payload is a real newer claimant, but it does not take the final
    // local slot relinquished by the header. Its presence must not by itself
    // choose it as the upstream. The final owner of LAST is still reporter.
    reporter.slots = bitmap((LAST / 2 + 1..=LAST).chain(10923..=16383));
    fixture.assert_follows(&reporter, "CLUSTER_UPDATE_RETAINED_WITNESS_CONTROL");
}

#[test]
fn ordinary_successor_announcement_preserves_existing_demotion() {
    let fixture = Fixture::new();
    let target = fixture.target(5, 0..=LAST);
    fixture.heartbeat(target.clone());
    fixture.assert_follows(&target, "CLUSTER_UPDATE_ORDINARY_HEARTBEAT_CONTROL");
}

#[test]
fn same_sender_and_update_target_preserves_existing_demotion() {
    let fixture = Fixture::new();
    let target = fixture.target(6, 0..=LAST);
    let mut header = target.clone();
    header.epoch = 5;
    fixture.update(header, &target);
    fixture.assert_follows(&target, "CLUSTER_UPDATE_SAME_TARGET_CONTROL");
    // An existing replica must not be retargeted by an unrelated reporter's
    // metadata refresh, a repeated UPDATE, or its next unchanged heartbeat.
    let mut reporter = fixture.sender(REPORTER);
    reporter.address = fixture.changed_reporter_address;
    fixture.update(reporter.clone(), &target);
    fixture.heartbeat(reporter);
    fixture.assert_follows(&target, "CLUSTER_UPDATE_EXISTING_REPLICA_CONTROL");
    assert_eq!(fixture.target_address, target.address);
}

#[test]
fn stale_update_keeps_local_primary_and_replica_target_unchanged() {
    let fixture = Fixture::new();
    let target = fixture.target(1, 0..=LAST);
    fixture.update(fixture.sender(REPORTER), &target);
    fixture.assert_primary(0..=LAST, "CLUSTER_UPDATE_STALE_CONTROL");
    let state = fixture.cluster.state.lock().unwrap();
    assert_eq!(
        state.nodes[&id(TARGET)].master.as_deref(),
        Some(id(1).as_str())
    );
}

#[test]
fn partial_update_preserves_the_remaining_local_primary_slots() {
    let fixture = Fixture::new();
    let target = fixture.target(5, 0..=LAST / 2);
    fixture.update(fixture.sender(REPORTER), &target);
    fixture.assert_primary(LAST / 2 + 1..=LAST, "CLUSTER_UPDATE_PARTIAL_CONTROL");
}

#[test]
fn unknown_or_empty_update_target_does_not_create_a_follower() {
    for unknown in [false, true] {
        let fixture = Fixture::new();
        let target = if unknown {
            let mut target = fixture.target(5, 0..=LAST);
            target.id = id(9);
            target
        } else {
            fixture.target(5, [])
        };
        fixture.update(fixture.sender(REPORTER), &target);
        fixture.assert_primary(0..=LAST, "CLUSTER_UPDATE_INELIGIBLE_TARGET_CONTROL");
    }
}

#[test]
fn failed_update_transport_fences_routes_and_retains_the_saved_target() {
    let fixture = Fixture::new();
    let target = fixture.target(5, 0..=LAST);
    let (message, remote) = fixture.update_message(fixture.sender(REPORTER), &target);
    let error = follower::with_rejected_transport(|| accept(&fixture.cluster, &message, remote))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "injected replica transport start rejection"
    );
    assert!(!fixture.runtime.shared.clients.pause_active());
    assert!(!fixture.runtime.shared.follower.active());
    {
        let state = fixture.cluster.state.lock().unwrap();
        assert_eq!(state.owner(LAST).map(|owner| &owner.id), Some(&target.id));
        assert!(state.fenced);
    }

    // Admission is released, but a newly admitted routed read must observe
    // the publication fence instead of using the incomplete live role.
    let session = test_support::session(&fixture.runtime.shared);
    let bytes = b"GET{\0}:update";
    let spans = [(0, 3), (3, bytes.len())];
    let args = Args::from_spans(bytes, &spans);
    let activity = fixture.runtime.shared.clients.admit_command(
        &session.record,
        session.pause_barrier(args),
        || session.pause_classification(args),
    );
    assert!(matches!(activity, Admission::Active { .. }));
    let mut reply = Vec::new();
    assert!(matches!(
        fixture
            .cluster
            .route(args, false, false, session.route_keys(args), &mut reply),
        Route::Local
    ));
    drop(activity);
    assert_eq!(reply, b"-CLUSTERDOWN The cluster is down\r\n");

    let (live, durable) = fixture.observations();
    let mut wanted = Role {
        master: Some(target.id.clone()),
        epoch: target.epoch,
        shard: target.shard_id.clone(),
        slots: target.slots.clone(),
        upstream: None,
        fenced: true,
    };
    assert_eq!(live, wanted, "failed UPDATE must fence its published role");
    // The final role was saved before configure failed. Reopen uses that
    // exact target, with normal transport available; the live fence is not
    // a durable role rollback or a persisted promise of transport success.
    wanted.upstream = Some(target.address);
    wanted.fenced = false;
    assert_eq!(
        durable, wanted,
        "reopen must resume the saved UPDATE target"
    );
}

#[test]
fn forgotten_member_cannot_rejoin_by_heartbeat_meet_or_gossip_after_restart() {
    let fixture = Fixture::new();
    let cluster = &fixture.cluster;
    let sender = fixture.sender(TARGET);
    let (heartbeat, remote) = fixture.announcement(sender.clone(), 1, 1);
    let (meet, _) = fixture.announcement(sender.clone(), 2, 1);
    let reporter = fixture.sender(REPORTER);
    let (mut gossip, reporter_addr) = fixture.announcement(reporter, 0, 1);
    let mut row = [0; super::GOSSIP];
    row[..40].copy_from_slice(sender.id.as_bytes());
    row[48..57].copy_from_slice(b"127.0.0.1");
    super::put16(&mut row, 96, remote.port());
    gossip.splice(HEADER..HEADER, row);
    super::put16(&mut gossip, 14, 1);
    let length = gossip.len() as u32;
    gossip[4..8].copy_from_slice(&length.to_be_bytes());
    for _ in 0..2 {
        let mut out = Vec::new();
        cluster.forget(sender.id.as_bytes(), &mut out).unwrap();
        assert_eq!(out, crate::resp::OK);
    }
    let own = cluster.state.lock().unwrap().own.clone();
    *cluster.state.lock().unwrap() = State::restore(&cluster.file, own.address, own.bus).unwrap();
    assert!(accept(cluster, &heartbeat, remote).is_err());
    assert!(accept(cluster, &meet, remote).is_err());
    accept(cluster, &gossip, reporter_addr).unwrap();
    let state = cluster.state.lock().unwrap();
    assert!(!state.nodes.contains_key(&sender.id));
    assert!(!state.seeds.contains(&remote));
}

#[test]
fn reset_rejects_an_old_reply_but_accepts_a_new_meet() {
    let fixture = Fixture::new();
    let cluster = &fixture.cluster;
    let sender = fixture.sender(REPORTER);
    let (reply, remote) = fixture.announcement(sender.clone(), 1, 1);
    let (meet, _) = fixture.announcement(sender, 2, 1);
    let mut out = Vec::new();
    cluster.reset(&Memory::new(4), None, &mut out).unwrap();
    assert_eq!(out, crate::resp::OK);
    assert!(accept(cluster, &reply, remote).is_err());
    assert!(cluster.state.lock().unwrap().nodes.is_empty());
    assert_eq!(accept(cluster, &meet, remote).unwrap(), 2);
}

#[test]
fn seed_reply_consumes_the_dialled_alias_before_forget() {
    let fixture = Fixture::new();
    let cluster = &fixture.cluster;
    let sender = fixture.sender(REPORTER);
    let (reply, mut alias) = fixture.announcement(sender.clone(), 1, 1);
    alias.set_ip([127, 0, 0, 2].into());
    let mut out = Vec::new();
    cluster.reset(&Memory::new(4), None, &mut out).unwrap();
    cluster.state.lock().unwrap().seeds.insert(alias);
    assert_eq!(accept(cluster, &reply, alias).unwrap(), 1);
    cluster.forget(sender.id.as_bytes(), &mut out).unwrap();
    let state = cluster.state.lock().unwrap();
    assert!(state.seeds.is_empty());
    assert!(state.nodes.is_empty());
}
