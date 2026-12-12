//! Shared parent/candidate oracles. Real loopback transports, production worker
//! caches, public management commands, and the production observation appliers.
use super::*;
use crate::{
    resp::{self, Args},
    resp_codec::{self, Frame, Limits, RespVersion},
    sentinel::{CONFIG, Options},
};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

const NAME: &str = "group";
const PEER_ID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LEADER: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn isolated(name: &str, run: impl FnOnce()) {
    const KEY: &str = "NAZO_SENTINEL_INCARNATION_ORACLE";
    if std::env::var(KEY).as_deref() == Ok(name) {
        run();
        return;
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("sentinel::monitor::incarnation_tests::{name}"),
            "--nocapture",
        ])
        .env(KEY, name)
        .env("RUST_TEST_THREADS", "1")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "isolated Sentinel oracle {name}: {status}"
    );
}

#[derive(Clone, Default, Debug)]
struct Observations {
    accepted: usize,
    active: BTreeMap<usize, String>,
    closed: BTreeSet<usize>,
    info: Vec<(usize, String)>,
    quorum: usize,
    rejected: usize,
}

struct Shared {
    observations: Mutex<Observations>,
    subscriptions: Mutex<BTreeMap<usize, TcpStream>>,
    replica: Mutex<Option<Address>>,
    stop: AtomicBool,
}

struct Connection {
    id: usize,
    user: String,
    shared: Arc<Shared>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        {
            let mut observed = self
                .shared
                .observations
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            observed.active.remove(&self.id);
            observed.closed.insert(self.id);
        }
        self.shared
            .subscriptions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

struct Node {
    address: Address,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

fn request(
    socket: &mut TcpStream,
    input: &mut Vec<u8>,
    decoder: &mut resp_codec::Decoder,
    stop: &AtomicBool,
) -> io::Result<Option<Vec<Vec<u8>>>> {
    while !stop.load(Ordering::Acquire) {
        if let Some((frame, consumed)) = decoder
            .decode(
                input,
                RespVersion::Resp2,
                Limits {
                    max_frame: 64 * 1024,
                    max_bulk: 64 * 1024,
                    max_items: 64,
                },
            )
            .map_err(io::Error::other)?
        {
            let Frame::Array(words) = frame else {
                return Err(io::Error::other("expected command array"));
            };
            let words = words
                .into_iter()
                .map(|word| match word {
                    Frame::Bulk(value) => Ok(value.to_vec()),
                    _ => Err(io::Error::other("expected command bulk argument")),
                })
                .collect::<io::Result<Vec<_>>>()?;
            input.drain(..consumed);
            return Ok(Some(words));
        }
        let mut bytes = [0; 4096];
        match socket.read(&mut bytes) {
            Ok(0) => return Ok(None),
            Ok(n) => input.extend_from_slice(&bytes[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

fn command_name(base: &str, user: &str) -> String {
    if user == "anonymous" {
        base.into()
    } else {
        format!("{base}_{}", user.to_ascii_uppercase())
    }
}

fn serve(mut socket: TcpStream, id: usize, shared: Arc<Shared>) {
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    socket.set_nodelay(true).unwrap();
    let mut connection = Connection {
        id,
        user: "anonymous".into(),
        shared: shared.clone(),
    };
    let mut input = Vec::new();
    let mut decoder = resp_codec::Decoder::default();
    while let Ok(Some(words)) = request(&mut socket, &mut input, &mut decoder, &shared.stop) {
        let mut reply = Vec::new();
        let mut subscribed = false;
        if words.len() == 3
            && words[0] == b"AUTH"
            && matches!(words[1].as_slice(), b"alpha" | b"beta")
            && words[2] == [words[1].as_slice(), b"-pass"].concat()
        {
            connection.user = String::from_utf8(words[1].clone()).unwrap();
            shared
                .observations
                .lock()
                .unwrap()
                .active
                .insert(id, connection.user.clone());
            reply.extend_from_slice(b"+OK\r\n");
        } else if words.len() == 1 && words[0] == command_name("PING", &connection.user).as_bytes()
        {
            reply.extend_from_slice(b"+PONG\r\n");
        } else if words.len() == 1 && words[0] == command_name("INFO", &connection.user).as_bytes()
        {
            shared
                .observations
                .lock()
                .unwrap()
                .info
                .push((id, connection.user.clone()));
            let mut info = format!(
                "role:master\r\nrun_id:5555555555555555555555555555555555555555\r\nauth_context:{}\r\nconnection_id:{id}\r\n",
                connection.user
            );
            if let Some(replica) = shared.replica.lock().unwrap().as_ref() {
                info.push_str(&format!(
                    "slave0:ip={},port={},state=online,offset=7\r\n",
                    replica.host, replica.port
                ));
            }
            resp::bulk(&mut reply, Some(info.as_bytes()));
        } else if words.len() == 3
            && words[0] == command_name("PUBLISH", &connection.user).as_bytes()
        {
            resp::int(&mut reply, 0);
        } else if words.len() == 2 && words[0] == b"SUBSCRIBE" && words[1] == b"__sentinel__:hello"
        {
            reply.extend_from_slice(b"*3\r\n");
            resp::bulk(&mut reply, Some(b"subscribe"));
            resp::bulk(&mut reply, Some(b"__sentinel__:hello"));
            resp::int(&mut reply, 1);
            subscribed = true;
        } else if words.len() == 6
            && words[0] == b"SENTINEL"
            && words[1] == b"IS-MASTER-DOWN-BY-ADDR"
        {
            shared.observations.lock().unwrap().quorum += 1;
            reply.extend_from_slice(b"*3\r\n:1\r\n");
            resp::bulk(&mut reply, Some(LEADER.as_bytes()));
            resp::int(&mut reply, 19);
        } else {
            shared.observations.lock().unwrap().rejected += 1;
            reply.extend_from_slice(b"-ERR wrong oracle authentication or command rename\r\n");
        }
        if subscribed {
            // Publish the subscription handle before acknowledging it, while
            // holding the same mutex used by broadcast. Thus a completed
            // subscribe cannot race a test broadcast before registration.
            let mut subscriptions = shared.subscriptions.lock().unwrap();
            subscriptions.insert(id, socket.try_clone().unwrap());
            if socket.write_all(&reply).is_err() {
                return;
            }
        } else if socket.write_all(&reply).is_err() {
            return;
        }
    }
}

impl Node {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let shared = Arc::new(Shared {
            observations: Mutex::new(Observations::default()),
            subscriptions: Mutex::new(BTreeMap::new()),
            replica: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let child = shared.clone();
        let worker = thread::spawn(move || {
            let mut connections = Vec::new();
            while !child.stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((socket, _)) => {
                        let id = {
                            let mut observed = child.observations.lock().unwrap();
                            observed.accepted += 1;
                            let id = observed.accepted;
                            observed.active.insert(id, "anonymous".into());
                            id
                        };
                        let shared = child.clone();
                        connections.push(thread::spawn(move || serve(socket, id, shared)));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => panic!("loopback accept: {e}"),
                }
            }
            for connection in connections {
                connection.join().unwrap();
            }
        });
        Self {
            address: Address::new(address.ip().to_string(), address.port()).unwrap(),
            shared,
            worker: Some(worker),
        }
    }

    fn observations(&self) -> Observations {
        self.shared.observations.lock().unwrap().clone()
    }

    fn broadcast(&self, raw: &[u8]) {
        assert!(
            wait_until(|| !self.shared.subscriptions.lock().unwrap().is_empty()),
            "real subscription was never established"
        );
        let mut frame = b"*3\r\n".to_vec();
        resp::bulk(&mut frame, Some(b"message"));
        resp::bulk(&mut frame, Some(b"__sentinel__:hello"));
        resp::bulk(&mut frame, Some(raw));
        let mut delivered = 0;
        for socket in self.shared.subscriptions.lock().unwrap().values_mut() {
            delivered += usize::from(socket.write_all(&frame).is_ok());
        }
        assert!(
            delivered > 0,
            "HELLO must traverse a real live subscription socket"
        );
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn wait_until(mut predicate: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

fn call(this: &Sentinel, words: &[&str], expected: &[u8]) {
    let mut bytes = Vec::new();
    let spans = words
        .iter()
        .map(|word| {
            let begin = bytes.len();
            bytes.extend_from_slice(word.as_bytes());
            (begin, bytes.len())
        })
        .collect::<Vec<_>>();
    let mut reply = Vec::new();
    assert!(this.command(
        Args::from_spans(&bytes, &spans),
        RespVersion::Resp2,
        &mut reply
    ));
    assert_eq!(reply, expected, "real management command {words:?}");
}

struct Harness {
    worker: Worker,
    sentinel: Sentinel,
    node: Node,
    voter: Node,
    directory: PathBuf,
}
impl Harness {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!(
            "nazo-sentinel-incarnation-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("state.json");
        assert!(
            CONFIG
                .set(Options {
                    file: file.clone(),
                    deny_scripts: true
                })
                .is_ok()
        );
        let sentinel = Sentinel {
            state: Mutex::new(State {
                id: "a".repeat(40),
                ..State::default()
            }),
            address: "127.0.0.1:26379".parse().unwrap(),
            channels: Default::default(),
            scripts: Default::default(),
            lifecycle: Default::default(),
            unsynced: AtomicBool::new(false),
            _file_lock: File::create(file.with_extension("lock")).unwrap(),
        };
        sentinel.save(&sentinel.state.lock().unwrap()).unwrap();
        let harness = Self {
            worker: Worker::default(),
            sentinel,
            node: Node::new(),
            voter: Node::new(),
            directory,
        };
        harness.periods("60000");
        harness.monitor(NAME, "alpha");
        harness
    }

    fn periods(&self, period: &str) {
        call(
            &self.sentinel,
            &[
                "SENTINEL",
                "DEBUG",
                "PING-PERIOD",
                period,
                "INFO-PERIOD",
                period,
                "PUBLISH-PERIOD",
                "60000",
                "ASK-PERIOD",
                "60000",
            ],
            b"+OK\r\n",
        );
    }
    fn monitor(&self, name: &str, user: &str) {
        call(
            &self.sentinel,
            &[
                "SENTINEL",
                "MONITOR",
                name,
                "127.0.0.1",
                &self.node.address.port.to_string(),
                "1",
            ],
            b"+OK\r\n",
        );
        call(
            &self.sentinel,
            &[
                "SENTINEL",
                "SET",
                name,
                "down-after-milliseconds",
                "60000",
                "auth-user",
                user,
                "auth-pass",
                &format!("{user}-pass"),
                "rename-command",
                "PING",
                &command_name("PING", user),
                "rename-command",
                "INFO",
                &command_name("INFO", user),
                "rename-command",
                "PUBLISH",
                &command_name("PUBLISH", user),
            ],
            b"+OK\r\n",
        );
    }
    fn remove(&self, name: &str) {
        call(&self.sentinel, &["SENTINEL", "REMOVE", name], b"+OK\r\n");
    }
    fn recreate(&self, name: &str, user: &str) {
        self.remove(name);
        self.monitor(name, user);
    }
    fn snapshot(&self) -> State {
        self.sentinel.state.lock().unwrap().clone()
    }
    fn saved(&self) -> Vec<u8> {
        fs::read(self.directory.join("state.json")).unwrap()
    }
    fn round(&mut self) {
        let state = self.snapshot();
        self.worker.round(&self.sentinel, &state);
    }

    fn observe_node(&mut self, name: &str) -> (State, Master, NodeObservation) {
        let state = self.snapshot();
        let master = state.masters[name].clone();
        let group = self.worker.group(name, &master);
        let observed = observe_node(
            &self.sentinel,
            &state,
            name,
            &master,
            &master.node,
            group.node_peer(&master, &master.node),
        );
        (state, master, observed)
    }
    fn observe_quorum(&mut self, name: &str) -> (State, Master, QuorumObservation) {
        let state = self.snapshot();
        let master = state.masters[name].clone();
        let group = self.worker.group(name, &master);
        let observed = observe_quorum(
            &self.sentinel.lifecycle,
            &state,
            &master,
            &mut group.peers,
            &mut BTreeSet::new(),
        );
        (state, master, observed)
    }
    fn hello(&self, name: &str, id: &str, epoch: u64, config: u64) -> String {
        format!(
            "127.0.0.1,{},{id},{epoch},{name},127.0.0.1,{},{}",
            self.voter.address.port, self.node.address.port, config
        )
    }
    fn publish(&self, raw: &str) {
        call(
            &self.sentinel,
            &["PUBLISH", "__sentinel__:hello", raw],
            b":1\r\n",
        );
    }
    fn subscription_message(&mut self, owner: &str, raw: &str) -> (State, Vec<u8>) {
        let state = self.snapshot();
        let master = state.masters[owner].clone();
        self.node.broadcast(raw.as_bytes());
        let lifecycle = &self.sentinel.lifecycle;
        let peer = self
            .worker
            .group(owner, &master)
            .node_peer(&master, &master.node);
        let mut matched = None;
        assert!(
            wait_until(|| {
                for value in peer
                    .subscription
                    .as_mut()
                    .expect("production poll made this subscription")
                    .messages(lifecycle)
                    .unwrap()
                {
                    if value == raw.as_bytes() {
                        matched = Some(value);
                    }
                }
                matched.is_some()
            }),
            "no matching real subscription frame"
        );
        (state, matched.unwrap())
    }
    fn positive_node(&mut self, user: &str) {
        self.periods("1");
        thread::sleep(Duration::from_millis(2));
        let (state, master, observed) = self.observe_node(NAME);
        assert_eq!(observed.health, Some(true));
        assert!(
            observed
                .answer
                .as_ref()
                .is_some_and(|info| info.contains(&format!("auth_context:{user}\r\n")))
        );
        apply_node_observation(
            &self.sentinel,
            &state,
            NAME,
            &master,
            &master.node,
            observed,
        );
        let current = self.snapshot();
        assert!(!current.masters[NAME].node.disconnected);
        assert!(
            current.masters[NAME]
                .node
                .info
                .as_ref()
                .unwrap()
                .contains(&format!("auth_context:{user}\r\n"))
        );
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        drop(std::mem::take(&mut self.worker));
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn peer_unobserved(state: &State) -> bool {
    let peer = &state.masters[NAME].sentinels[PEER_ID];
    peer.last_ok.is_none() && peer.disconnected && peer.leader.is_empty() && peer.leader_epoch == 0
}

#[test]
fn stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor() {
    isolated(
        "stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor",
        || {
            let mut h = Harness::new();
            let mut checks = Vec::new();

            // The I/O completes before management: no test sleeps inside the
            // production socket's 20..200 ms timeout to force the interleaving.
            *h.node.shared.replica.lock().unwrap() = Some(h.voter.address.clone());
            let (old_state, old_master, observed) = h.observe_node(NAME);
            assert_eq!(observed.health, Some(true));
            assert!(
                observed
                    .answer
                    .as_ref()
                    .unwrap()
                    .contains("auth_context:alpha\r\n")
            );
            assert!(observed.answer.as_ref().unwrap().contains("slave0:"));
            *h.node.shared.replica.lock().unwrap() = None;
            h.recreate(NAME, "beta");
            let before = h.saved();
            apply_node_observation(
                &h.sentinel,
                &old_state,
                NAME,
                &old_master,
                &old_master.node,
                observed,
            );
            let current = h.snapshot();
            checks.push((
                "stale node health/INFO/discovery and persistence",
                current.masters[NAME].node.info.is_none()
                    && current.masters[NAME].node.disconnected
                    && current.masters[NAME].node.last_ok.is_none()
                    && current.masters[NAME].replicas.is_empty()
                    && h.saved() == before,
            ));
            checks.push((
                "old peer cannot read a new owner's HELLO for publication",
                h.sentinel
                    .hello_message_for_monitor(NAME, Some(&old_master))
                    .is_none(),
            ));
            h.positive_node("beta");

            // A real peer may reannounce after re-add. An old quorum result with
            // the same peer ID/address must not initialize that new peer instance.
            h.recreate(NAME, "alpha");
            h.publish(&h.hello(NAME, PEER_ID, 0, 0));
            let (_, control_master, control) = h.observe_quorum(NAME);
            assert!(
                control
                    .replies
                    .iter()
                    .any(|(id, good, leader, epoch)| id == PEER_ID
                        && *good
                        && leader == LEADER
                        && *epoch == 19)
            );
            apply_quorum_observation(&h.sentinel, NAME, &control_master, control);
            assert_eq!(h.snapshot().masters[NAME].sentinels[PEER_ID].leader, LEADER);
            let (_, old_master, observed) = h.observe_quorum(NAME);
            h.recreate(NAME, "beta");
            h.publish(&h.hello(NAME, PEER_ID, 0, 0));
            assert!(peer_unobserved(&h.snapshot()));
            apply_quorum_observation(&h.sentinel, NAME, &old_master, observed);
            checks.push((
                "old quorum result cannot populate a new monitor peer",
                peer_unobserved(&h.snapshot()),
            ));

            // Also test the entry fence: rereading new state must not launder an
            // old group's ownership into a fresh RPC and apparently matching reply.
            h.recreate(NAME, "beta");
            h.publish(&h.hello(NAME, PEER_ID, 0, 0));
            let requests = h.voter.observations().quorum;
            let group = h.worker.group(NAME, &old_master);
            check_quorum(
                &h.sentinel,
                NAME,
                &old_master,
                &mut group.peers,
                &mut BTreeSet::new(),
            );
            checks.push((
                "old group cannot reread the new monitor for a quorum RPC",
                h.voter.observations().quorum == requests && peer_unobserved(&h.snapshot()),
            ));

            // Read the old subscription through the actual wire decoder, recreate
            // its owner, then call exactly the production HELLO application entry.
            h.recreate(NAME, "alpha");
            h.positive_node("alpha");
            let raw = h.hello(NAME, PEER_ID, 73, 42);
            let (old_state, message) = h.subscription_message(NAME, &raw);
            h.recreate(NAME, "beta");
            let before = h.saved();
            h.sentinel.hello_from_monitor(&old_state, NAME, &message);
            checks.push((
                "old subscription cannot update replacement owner",
                h.saved() == before
                    && h.snapshot().masters[NAME].sentinels.is_empty()
                    && h.snapshot().masters[NAME].config_epoch == 0,
            ));
            h.publish(&raw);
            assert_eq!(
                h.snapshot().masters[NAME].config_epoch,
                42,
                "external HELLO protocol remains available"
            );

            // Preserve existing cross-name routing while fencing a replacement
            // payload target even when the subscription's source owner is unchanged.
            h.monitor("other", "alpha");
            h.positive_node("beta");
            let raw = h.hello("other", PEER_ID, 74, 43);
            let (old_state, message) = h.subscription_message(NAME, &raw);
            h.recreate("other", "alpha");
            let before = h.saved();
            h.sentinel.hello_from_monitor(&old_state, NAME, &message);
            checks.push((
                "subscription cannot update a replacement payload target",
                h.saved() == before && h.snapshot().masters["other"].config_epoch == 0,
            ));
            let fresh = h.hello("other", PEER_ID, 75, 44);
            let (state, message) = h.subscription_message(NAME, &fresh);
            h.sentinel.hello_from_monitor(&state, NAME, &message);
            assert_eq!(
                h.snapshot().masters["other"].config_epoch,
                44,
                "live cross-name HELLO routing remains valid"
            );

            let serialized: serde_json::Value = serde_json::from_slice(&h.saved()).unwrap();
            assert!(serialized.get("incarnation_counter").is_none());
            assert!(
                serialized["masters"][NAME].get("incarnation").is_none(),
                "identity is process-local, not a disk schema change"
            );
            assert_eq!(h.node.observations().rejected, 0);
            assert_eq!(h.voter.observations().rejected, 0);
            for (case, passed) in &checks {
                println!("incarnation oracle: {case}: {passed}");
            }
            assert!(
                checks.iter().all(|(_, passed)| *passed),
                "stale lifecycle observations crossed ownership: {checks:?}"
            );
        },
    );
}

fn active_for(observed: &Observations, user: &str) -> BTreeSet<usize> {
    observed
        .active
        .iter()
        .filter_map(|(id, name)| (name == user).then_some(*id))
        .collect()
}

#[test]
fn remove_readd_between_snapshots_replaces_same_auth_peers_and_timers() {
    isolated(
        "remove_readd_between_snapshots_replaces_same_auth_peers_and_timers",
        || {
            let mut h = Harness::new();
            h.monitor("stable", "beta");
            h.round();
            let old = h.node.observations();
            let old_alpha = active_for(&old, "alpha");
            let stable_beta = active_for(&old, "beta");
            assert_eq!(old_alpha.len(), 2);
            assert_eq!(stable_beta.len(), 2);
            assert_eq!(old.accepted, 4);
            assert_eq!(
                old.info.iter().filter(|(_, user)| user == "alpha").count(),
                1
            );
            let old_command = old.info.iter().find(|(_, user)| user == "alpha").unwrap().0;

            // Both snapshots contain NAME. The production Worker never observes an
            // absent name; auth, rename and address are deliberately identical.
            h.recreate(NAME, "alpha");
            assert!(h.snapshot().masters[NAME].node.info.is_none());
            h.round();
            let current = h.snapshot();
            let fresh_info = current.masters[NAME]
                .node
                .info
                .as_ref()
                .is_some_and(|info| {
                    info.contains("auth_context:alpha\r\n")
                        && !info.contains(&format!("connection_id:{old_command}\r\n"))
                });
            let closed = if fresh_info {
                wait_until(|| old_alpha.is_subset(&h.node.observations().closed))
            } else {
                false
            };
            let changed = h.node.observations();
            let new_alpha = active_for(&changed, "alpha");
            let replaced = fresh_info
                && closed
                && changed.accepted == 6
                && new_alpha.len() == 2
                && old_alpha.is_disjoint(&new_alpha)
                && active_for(&changed, "beta") == stable_beta;
            println!(
                "same-auth ABA: fresh_info={fresh_info} closed={closed} old={old:?} next={changed:?}"
            );

            // A replacement may allocate once, but stable rounds must reuse both
            // current pairs; clearing the cache every round is not a valid fix.
            h.periods("1");
            for _ in 0..3 {
                thread::sleep(Duration::from_millis(2));
                h.round();
            }
            let reused = h.node.observations();
            assert_eq!(
                reused.accepted, changed.accepted,
                "stable monitor transports must be reused"
            );
            assert_eq!(
                active_for(&reused, "beta"),
                stable_beta,
                "another name's transports must remain independent"
            );
            assert!(reused.info.len() >= changed.info.len() + 6);
            assert_eq!(reused.rejected, 0);
            h.remove(NAME);
            h.remove("stable");
            h.round();
            assert!(
                wait_until(|| h.node.observations().active.is_empty()),
                "removed identities must release their sockets"
            );
            assert!(
                h.worker.groups.is_empty(),
                "removed identity groups must shrink"
            );
            assert!(
                replaced,
                "same-auth REMOVE/re-add reused the removed owner's transport or timers"
            );
        },
    );
}
