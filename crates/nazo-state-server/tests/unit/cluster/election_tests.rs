//! The same test module and progress hook are used on parent and candidate.
use super::{Cluster, State, owns};
use crate::cluster::support::{node, words};
use crate::{
    engine::{Engine, Memory},
    resp::Args,
    resp_codec::RespVersion,
    runtime,
    session::Waiters,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

// The binary hash tag hashes to slot zero, which the fixture's master owns.
const KEY: &[u8] = b"{\0}:election-retained";
const WAIT: Duration = Duration::from_secs(10);

thread_local! {
    static DECISION_HOOK: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

pub(super) fn after_progress_decision() {
    let hook = DECISION_HOOK.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

struct Hook;
impl Hook {
    fn install(hook: impl FnOnce() + 'static) -> Self {
        DECISION_HOOK.with(|slot| {
            assert!(slot.borrow_mut().replace(Box::new(hook)).is_none());
        });
        Self
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        DECISION_HOOK.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

struct Resume(mpsc::Sender<()>);
impl Drop for Resume {
    fn drop(&mut self) {
        // An assertion failure in the main test thread must not strand progress.
        let _ = self.0.send(());
    }
}

struct Fixture {
    waiters: Arc<Waiters>,
    store: Arc<Memory>,
    cluster: Arc<Cluster>,
    directory: PathBuf,
    own: String,
    master: String,
    voters: [String; 2],
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-election-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let master = node(2, 0..=5460);
        let first = node(3, 5461..=10922);
        let second = node(4, 10923..=16383);
        let mut own = node(1, 0..=5460);
        own.master = Some(master.id.clone());
        own.shard_id = master.shard_id.clone();
        let own_id = own.id.clone();
        let master_id = master.id.clone();
        let voters = [first.id.clone(), second.id.clone()];
        // Automatic progress runs through the production service admission
        // registry. Parent and candidate use the same real runtime binding.
        let (store, waiters) = runtime::bind(Memory::new(4), ([127, 0, 0, 1], 0).into()).unwrap();
        assert!(waiters.cluster.is_none());
        let cluster = Arc::new(Cluster {
            links: Default::default(),
            migration: Default::default(),
            state: Mutex::new(State {
                own,
                internal_secret: [0; 40],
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
            broker: waiters.channels.clone(),
            shards: waiters.shards.clone(),
            _lock: std::fs::File::create(directory.join("nodes.lock")).unwrap(),
            primary: waiters.primary.clone(),
            follower: waiters.follower.clone(),
        });
        cluster.save(&mut cluster.state.lock().unwrap()).unwrap();
        Engine::put(
            &*store,
            KEY,
            &nazo_state::native::encode_string(b"retained"),
            None,
        )
        .unwrap();
        assert_eq!(super::slot(KEY), 0);
        Self {
            waiters,
            store,
            cluster,
            directory,
            own: own_id,
            master: master_id,
            voters,
        }
    }

    fn cluster(&self) -> &Cluster {
        &self.cluster
    }

    fn image(&self) -> Vec<u8> {
        std::fs::read(&self.cluster().file).unwrap()
    }

    fn reply(&self, arguments: &[&[u8]]) -> io::Result<Vec<u8>> {
        let (bytes, spans) = words(arguments);
        let mut out = Vec::new();
        assert!(self.cluster().command(
            &*self.store,
            Args::from_spans(&bytes, &spans),
            RespVersion::Resp2,
            &mut out,
        )?);
        Ok(out)
    }

    fn command(&self, arguments: &[&[u8]]) {
        assert_eq!(self.reply(arguments).unwrap(), b"+OK\r\n");
    }

    fn failover(&self, mode: &[u8]) -> u64 {
        self.command(&[b"CLUSTER", b"FAILOVER", mode]);
        self.cluster().state.lock().unwrap().epoch
    }

    fn votes(&self, epoch: u64) {
        for voter in &self.voters {
            self.cluster().voted(voter, epoch);
        }
    }

    fn certified(&self) -> u64 {
        let epoch = self.failover(b"FORCE");
        self.votes(epoch);
        let state = self.cluster().state.lock().unwrap();
        assert_eq!(state.quorum(), 2);
        assert_eq!(state.election.as_ref().unwrap().1.len(), 2);
        epoch
    }

    fn interleave_after_progress_decision(&self, action: impl FnOnce()) -> io::Result<()> {
        let cluster = self.cluster.clone();
        let (decision_send, decision_receive) = mpsc::channel();
        let (resume_send, resume_receive) = mpsc::channel();
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                let _hook = Hook::install(move || {
                    decision_send.send(()).unwrap();
                    resume_receive.recv_timeout(WAIT).unwrap();
                });
                cluster.progress()
            });
            let resume = Resume(resume_send);
            decision_receive
                .recv_timeout(WAIT)
                .expect("real progress did not reach its promotion decision");
            action();
            drop(resume);
            worker.join().unwrap()
        })
    }

    fn assert_replica(&self, expected_epoch: u64, expected_votes: usize) {
        let state = self.cluster().state.lock().unwrap();
        assert_eq!(
            state.own.master.as_deref(),
            Some(self.master.as_str()),
            "a stale progress decision must not promote the current election"
        );
        let (epoch, votes, _) = state
            .election
            .as_ref()
            .expect("current election was consumed");
        assert_eq!(*epoch, expected_epoch);
        assert_eq!(votes.len(), expected_votes);
        assert!(!state.fenced);
        drop(state);
        let image: serde_json::Value = serde_json::from_slice(&self.image()).unwrap();
        let own = image["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"].as_str() == Some(self.own.as_str()))
            .unwrap();
        assert_eq!(own["master"].as_str(), Some(self.master.as_str()));
        self.assert_value();
    }

    fn assert_promoted(&self, epoch: u64) {
        let state = self.cluster().state.lock().unwrap();
        assert!(state.own.master.is_none());
        assert_eq!(state.own.epoch, epoch);
        assert_eq!(state.epoch, epoch);
        assert!(state.election.is_none());
        assert!(state.manual.is_none());
        assert_eq!(state.owner(0).unwrap().id, self.own);
        assert!(!state.fenced);
        drop(state);
        let image: serde_json::Value = serde_json::from_slice(&self.image()).unwrap();
        let own = image["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"].as_str() == Some(self.own.as_str()))
            .unwrap();
        assert!(own["master"].is_null());
        assert_eq!(own["epoch"].as_u64(), Some(epoch));
        assert_eq!(image["epoch"].as_u64(), Some(epoch));
        assert!(
            own["slots"]
                .as_array()
                .unwrap()
                .iter()
                .any(|slot| slot.as_u64() == Some(0))
        );
        self.assert_value();
    }

    fn assert_value(&self) {
        Engine::get(&*self.store, KEY, |value| {
            assert_eq!(value, Some(b"retained".as_slice()))
        })
        .unwrap();
    }

    fn transfer_second_voter_slots(&self, demote: bool) {
        let cluster = self.cluster();
        let mut state = cluster.state.lock().unwrap();
        let old = state.nodes[&self.voters[1]].clone();
        let mut winner = state.nodes[&self.voters[0]].clone();
        winner.epoch += 1;
        for (to, from) in winner.slots.iter_mut().zip(&old.slots) {
            *to |= *from;
        }
        assert!(state.observe(winner));
        if demote {
            let mut replica = state.nodes[&self.voters[1]].clone();
            replica.master = Some(self.voters[0].clone());
            replica.slots = state.nodes[&self.voters[0]].slots.clone();
            replica.epoch += 1;
            assert!(state.observe(replica));
        }
        cluster.save(&mut state).unwrap();
        assert_eq!(state.covered(), 16384);
        assert_eq!(state.quorum(), 2);
        assert_eq!(state.nodes[&self.voters[1]].master.is_some(), demote);
        if !demote {
            assert!(
                state.nodes[&self.voters[1]]
                    .slots
                    .iter()
                    .all(|byte| *byte == 0)
            );
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.waiters.follower.configure(None).unwrap();
        std::fs::remove_dir_all(&self.directory).unwrap();
    }
}

#[test]
fn replicate_discards_the_previous_primary_pause_only_on_success() {
    let fixture = Fixture::new();
    fixture.command(&[b"CLUSTER", b"FAILOVER"]);
    let target = &fixture.voters[0];
    let deadline = {
        let mut state = fixture.cluster().state.lock().unwrap();
        // Keep the receiver from connecting to another local test server.
        state.nodes.get_mut(target).unwrap().address.set_port(0);
        let manual = state.manual.as_mut().unwrap();
        manual.master_offset = Some(37);
        manual.deadline
    };
    let image = fixture.image();
    assert!(
        fixture
            .reply(&[b"CLUSTER", b"REPLICATE", b"unknown"])
            .unwrap()
            .starts_with(b"-ERR ")
    );
    assert!(
        fixture
            .reply(&[b"CLUSTER", b"FAILOVER", b"unknown"])
            .unwrap()
            .starts_with(b"-ERR ")
    );
    {
        let state = fixture.cluster().state.lock().unwrap();
        assert_eq!(state.own.master.as_ref(), Some(&fixture.master));
        let manual = state.manual.as_ref().unwrap();
        assert_eq!(
            (manual.deadline, manual.master_offset),
            (deadline, Some(37))
        );
    }
    assert_eq!(fixture.image(), image);

    fixture.command(&[b"CLUSTER", b"REPLICATE", target.as_bytes()]);
    let state = fixture.cluster().state.lock().unwrap();
    assert_eq!(state.own.master.as_ref(), Some(target));
    assert!(state.manual.is_none());
    assert!(state.election.is_none());
}

#[test]
fn replicate_fences_published_routing_if_the_receiver_cannot_start() {
    let fixture = Fixture::new();
    let target = &fixture.voters[0];
    let error = crate::replication::follower::with_rejected_transport(|| {
        fixture.reply(&[b"CLUSTER", b"REPLICATE", target.as_bytes()])
    })
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("injected replica transport start rejection")
    );
    assert!(!fixture.waiters.follower.active());
    let state = fixture.cluster().state.lock().unwrap();
    assert_eq!(state.own.master.as_ref(), Some(target));
    assert!(state.fenced);
    assert!(!state.healthy(fixture.cluster().timeout));
}

#[test]
fn force_does_not_inherit_the_previous_manual_deadline() {
    let fixture = Fixture::new();
    fixture.command(&[b"CLUSTER", b"FAILOVER"]);
    // Expire the old attempt before the next background progress tick.
    {
        let mut state = fixture.cluster().state.lock().unwrap();
        state.manual.as_mut().unwrap().deadline = std::time::Instant::now();
    }
    let epoch = fixture.certified();
    fixture.cluster().progress().unwrap();
    fixture.assert_promoted(epoch);
}

#[test]
fn progress_does_not_promote_a_replacement_force_election() {
    let fixture = Fixture::new();
    let old_epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            assert_eq!(fixture.failover(b"FORCE"), old_epoch + 1);
            image = fixture.image();
        })
        .unwrap();
    fixture.assert_replica(old_epoch + 1, 0);
    assert_eq!(
        fixture.image(),
        image,
        "stale progress changed the durable replacement"
    );
    fixture.votes(old_epoch + 1);
    fixture.cluster().progress().unwrap();
    fixture.assert_promoted(old_epoch + 1);
}

#[test]
fn progress_does_not_consume_a_newer_certified_election() {
    let fixture = Fixture::new();
    let old_epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            assert_eq!(fixture.failover(b"FORCE"), old_epoch + 1);
            fixture.votes(old_epoch + 1);
            image = fixture.image();
        })
        .unwrap();
    // Even a valid new quorum belongs to a new decision, not to the old permit.
    fixture.assert_replica(old_epoch + 1, 2);
    assert_eq!(fixture.image(), image);
    fixture.cluster().progress().unwrap();
    fixture.assert_promoted(old_epoch + 1);
}

#[test]
fn progress_rechecks_current_voter_roles() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            fixture.transfer_second_voter_slots(true);
            assert_eq!(fixture.cluster().state.lock().unwrap().epoch, epoch);
            image = fixture.image();
        })
        .unwrap();
    fixture.assert_replica(epoch, 2);
    assert_eq!(fixture.image(), image);
}

#[test]
fn progress_rechecks_current_voter_slots() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            fixture.transfer_second_voter_slots(false);
            assert_eq!(fixture.cluster().state.lock().unwrap().epoch, epoch);
            image = fixture.image();
        })
        .unwrap();
    fixture.assert_replica(epoch, 2);
    assert_eq!(fixture.image(), image);
}

#[test]
fn progress_rechecks_current_quorum() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            let cluster = fixture.cluster();
            let mut state = cluster.state.lock().unwrap();
            for (id, slot) in [(5, 100), (6, 101)] {
                let mut arrival = node(id, slot..=slot);
                arrival.epoch = 2;
                assert!(state.observe(arrival));
            }
            cluster.save(&mut state).unwrap();
            assert_eq!(state.covered(), 16384);
            assert_eq!(
                state.epoch, epoch,
                "this oracle changes quorum, not the current epoch"
            );
            assert_eq!(state.quorum(), 3);
            assert!(owns(&state.nodes[&fixture.master], 0));
            drop(state);
            image = fixture.image();
        })
        .unwrap();
    fixture.assert_replica(epoch, 2);
    assert_eq!(fixture.image(), image);
}

#[test]
fn progress_rejects_an_election_older_than_current_epoch() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    let mut image = Vec::new();
    fixture
        .interleave_after_progress_decision(|| {
            let cluster = fixture.cluster();
            let mut state = cluster.state.lock().unwrap();
            // Equivalent to learning a newer global epoch through gossip.
            state.epoch = epoch + 1;
            cluster.save(&mut state).unwrap();
            drop(state);
            image = fixture.image();
        })
        .unwrap();
    fixture.assert_replica(epoch, 2);
    assert_eq!(fixture.cluster().state.lock().unwrap().epoch, epoch + 1);
    assert_eq!(fixture.image(), image);
}

#[test]
fn quorum_progress_promotes_and_persists_normal_election() {
    let fixture = Fixture::new();
    let epoch = fixture.certified();
    fixture.cluster().progress().unwrap();
    fixture.assert_promoted(epoch);
}

#[test]
fn force_requires_current_unique_quorum_votes() {
    let fixture = Fixture::new();
    let epoch = fixture.failover(b"FORCE");
    fixture.cluster().voted(&fixture.voters[0], epoch - 1);
    fixture.cluster().voted(&fixture.voters[1], epoch + 1);
    fixture.cluster().progress().unwrap();
    fixture.assert_replica(epoch, 0);
    fixture.cluster().voted(&fixture.voters[0], epoch);
    fixture.cluster().voted(&fixture.voters[0], epoch);
    fixture.cluster().progress().unwrap();
    fixture.assert_replica(epoch, 1);
    fixture.cluster().voted(&fixture.voters[1], epoch);
    fixture.cluster().progress().unwrap();
    fixture.assert_promoted(epoch);
}

#[test]
fn takeover_has_explicit_permission_without_quorum_votes() {
    let fixture = Fixture::new();
    assert!(fixture.cluster().state.lock().unwrap().election.is_none());
    let epoch = fixture.failover(b"TAKEOVER");
    fixture.assert_promoted(epoch);
}
