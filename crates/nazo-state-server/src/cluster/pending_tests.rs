use super::{Cluster, Node, State, slot};
use crate::{
    engine::{Engine, Memory},
    resp_codec::{Decoder, Frame, Limits, RespVersion},
    session::{Session, Waiters},
    transaction::test_support::{RejectScope, command, session},
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const KEY: &[u8] = b"{pending-slot}:value";

struct Fixture {
    waiters: Waiters,
    directory: PathBuf,
    own: String,
    peer: String,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-cluster-pending-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let node = |id: u8, epoch, assigned| Node {
            id: format!("{id:040x}"),
            shard_id: format!("{id:040x}"),
            address: ([127, 0, 0, 1], 6379 + u16::from(id)).into(),
            bus: 16379 + u16::from(id),
            epoch,
            offset: 0,
            slots: vec![assigned; 2048],
            last: Instant::now(),
            master: None,
            failed: false,
        };
        let own = node(1, 1, 255);
        let peer = node(2, 2, 0);
        let (own_id, peer_id) = (own.id.clone(), peer.id.clone());
        let mut waiters = Waiters::default();
        let cluster = Arc::new(Cluster {
            state: Mutex::new(State {
                own,
                internal_secret: [0; 40],
                nodes: [(peer.id.clone(), peer)].into(),
                seeds: BTreeSet::new(),
                importing: BTreeMap::new(),
                migrating: BTreeMap::new(),
                owners: vec![None; 16384],
                unclaimed: BTreeSet::new(),
                epoch: 2,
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
        waiters.cluster = Some(cluster);
        Self {
            waiters,
            directory,
            own: own_id,
            peer: peer_id,
        }
    }
    fn cluster(&self) -> &Cluster {
        self.waiters.cluster.as_deref().unwrap()
    }
    fn image(&self) -> Vec<u8> {
        std::fs::read(self.cluster().file.clone()).unwrap()
    }
    fn prepared(&self) -> usize {
        std::fs::read_dir(&self.directory)
            .unwrap()
            .filter(|entry| {
                entry
                    .as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("nodes.pending-")
            })
            .count()
    }
    fn owner(&self) -> String {
        self.cluster()
            .state
            .lock()
            .unwrap()
            .owner(slot(KEY))
            .unwrap()
            .id
            .clone()
    }
    fn set_config_path(&mut self, path: PathBuf) -> PathBuf {
        std::mem::replace(
            &mut Arc::get_mut(self.waiters.cluster.as_mut().unwrap())
                .unwrap()
                .file,
            path,
        )
    }
    fn transfer(&self, db: &impl Engine, out: &mut Vec<u8>) -> io::Result<()> {
        let target = slot(KEY).to_string();
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        for argument in [
            b"CLUSTER".as_slice(),
            b"SETSLOT",
            target.as_bytes(),
            b"NODE",
            self.peer.as_bytes(),
        ] {
            let start = bytes.len();
            bytes.extend_from_slice(argument);
            spans.push((start, bytes.len()));
        }
        assert!(self.cluster().command(
            db,
            crate::resp::Args::from_spans(&bytes, &spans),
            RespVersion::Resp2,
            out,
        )?);
        Ok(())
    }
    fn queue(&self, db: &impl Engine, connection: &mut Session) {
        let target = slot(KEY).to_string();
        let mut out = Vec::new();
        command(db, connection, &self.waiters, &[b"MULTI"], &mut out).unwrap();
        assert_eq!(out, b"+OK\r\n");
        for args in [
            &[b"DEL".as_slice(), KEY][..],
            &[
                b"CLUSTER",
                b"SETSLOT",
                target.as_bytes(),
                b"NODE",
                self.peer.as_bytes(),
            ],
            &[
                b"TRIMSLOTS",
                b"RANGES",
                b"1",
                target.as_bytes(),
                target.as_bytes(),
            ],
            &[b"CLUSTER", b"NODES"],
        ] {
            out.clear();
            command(db, connection, &self.waiters, args, &mut out).unwrap();
            assert_eq!(out, b"+QUEUED\r\n");
        }
    }
    fn assert_prepared(&self, previous: &[u8]) {
        let cluster = self.cluster();
        let source = cluster.state_source();
        assert_eq!(
            source.lock().unwrap().owner(slot(KEY)).unwrap().id,
            self.peer
        );
        assert!(
            cluster.state.try_lock().is_err(),
            "gossip must not observe the draft"
        );
        assert_eq!(self.image(), previous);
        assert_eq!(self.prepared(), 1);
        let bytes = [b"GET".as_slice(), KEY].concat();
        let spans = [(0, 3), (3, bytes.len())];
        let args = crate::resp::Args::from_spans(&bytes, &spans);
        let mut out = Vec::new();
        cluster.route_scoped(
            args,
            false,
            false,
            super::RouteKeys::command(args),
            &mut out,
        );
        assert_eq!(
            out,
            format!("-MOVED {} 127.0.0.1:6381\r\n", slot(KEY)).as_bytes()
        );
    }
    fn assert_search_fenced(&self, store: &impl Engine) {
        use crate::{cluster::RouteKeys, resp::Args, search_cluster};
        let expected = b"-CLUSTERDOWN The cluster is down\r\n";
        let query = Args::from_spans(b"Ft.Searchidx*", &[(0, 9), (9, 12), (12, 13)]);
        let create = Args::from_spans(
            b"FT.CREATEidxSCHEMAfTEXT",
            &[(0, 9), (9, 12), (12, 18), (18, 19), (19, 23)],
        );
        let exec = Args::from_spans(b"EXEC", &[(0, 4)]);
        let ping = Args::from_spans(b"PING", &[(0, 4)]);
        let cluster = self.cluster();
        assert!(cluster.search_topology().is_none());
        let mut out = Vec::new();
        cluster.route(ping, false, false, RouteKeys::command(ping), &mut out);
        assert!(out.is_empty());
        for args in [query, create] {
            out.clear();
            cluster.route(args, false, false, RouteKeys::command(args), &mut out);
            assert_eq!(out, expected);
            out.clear();
            let mut queued = RouteKeys::command(ping);
            queued.append(RouteKeys::command(args));
            cluster.route(exec, false, false, queued, &mut out);
            assert_eq!(out, expected);
            out.clear();
            cluster.route_scoped(args, false, false, RouteKeys::command(args), &mut out);
            assert_eq!(out, expected);
            out.clear();
            if search_cluster::query::command(args.at(0)) {
                search_cluster::query::local(
                    store,
                    0,
                    args,
                    RespVersion::Resp3,
                    1000,
                    &self.waiters,
                    &mut out,
                )
                .unwrap();
            } else {
                search_cluster::local(store, 0, args, &self.waiters, &mut out).unwrap();
            }
            let (reply, consumed) = Decoder::default()
                .decode(&out, RespVersion::Resp2, Limits::default())
                .unwrap()
                .unwrap();
            assert_eq!(consumed, out.len());
            assert_eq!(
                reply,
                Frame::Array(vec![Frame::Bulk(expected), Frame::NullBulk])
            );
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.waiters.cluster.take();
        std::fs::remove_dir_all(&self.directory).unwrap();
    }
}
fn store() -> Memory {
    let store = Memory::new(4);
    Engine::put(
        &store,
        KEY,
        &nazo_state::native::encode_string(b"retained"),
        None,
    )
    .unwrap();
    store
}

#[test]
fn cluster_offset_reads_the_published_prefix_while_history_is_held() {
    let fixture = Fixture::new();
    let store = store();
    fixture.waiters.primary.enable(&store).unwrap();
    Engine::put(
        &store,
        KEY,
        &nazo_state::native::encode_string(b"changed"),
        None,
    )
    .unwrap();
    let mut history = fixture.waiters.primary.lock_if_active().unwrap();
    let expected = fixture.waiters.primary.capture(&mut history, &store);
    assert!(expected > 0);
    let cluster = fixture.waiters.cluster.as_ref().unwrap().clone();
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || send.send(cluster.offset()).unwrap());
    let observed = receive.recv_timeout(Duration::from_secs(2));
    // Release before joining even on failure, so a regressed mutex read fails
    // this assertion instead of parking the entire test runner indefinitely.
    drop(history);
    worker.join().unwrap();
    assert_eq!(observed.unwrap(), expected);
}

#[test]
fn unchanged_role_keeps_metadata_on_the_captured_view() {
    let fixture = Fixture::new();
    let store = store();
    let role = fixture.waiters.follower.role_view();
    store
        .command_scope(|_| {
            let pending = super::Pending::begin(fixture.cluster(), role)?;
            let mut out = Vec::new();
            // A slot-only transaction must not fall back to locking the live
            // follower from inside its storage scope for either metadata API.
            assert!(fixture.cluster().scoped_role(&mut out));
            assert_eq!(out, b"*3\r\n$6\r\nmaster\r\n:0\r\n*0\r\n");
            let info = fixture.cluster().scoped_replication_info().unwrap();
            assert!(info.contains("role:master\r\n"));
            drop(pending);
            Ok((Vec::new(), ()))
        })
        .unwrap();
}

#[test]
fn rejected_exec_keeps_keys_routing_and_configuration_unpublished() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let fixture = Fixture::new();
        let store = store();
        let previous = fixture.image();
        let inspected = Cell::new(false);
        let inspect = || {
            fixture.assert_prepared(&previous);
            inspected.set(true);
            Err(io::Error::other("test rejected scope commit"))
        };
        let gate = RejectScope {
            inner: &store,
            before_commit: &inspect,
        };
        let mut connection = session(&fixture.waiters);
        connection.version = version;
        fixture.queue(&gate, &mut connection);
        let mut out = b"+previous reply\r\n".to_vec();
        let error = command(
            &gate,
            &mut connection,
            &fixture.waiters,
            &[b"EXEC"],
            &mut out,
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "test rejected scope commit");
        assert!(inspected.get());
        assert_eq!(out, b"+previous reply\r\n");
        assert_eq!(fixture.owner(), fixture.own);
        assert_eq!(fixture.image(), previous);
        assert_eq!(fixture.prepared(), 0);
        assert!(!fixture.cluster().state.lock().unwrap().fenced);
        Engine::get(&store, KEY, |value| {
            assert_eq!(value, Some(b"retained".as_slice()))
        })
        .unwrap();
    }
}

#[test]
fn committed_exec_shares_draft_with_metadata_and_nested_trim() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let fixture = Fixture::new();
        let store = store();
        let previous = fixture.image();
        let inspect = || {
            fixture.assert_prepared(&previous);
            Ok(())
        };
        let gate = RejectScope {
            inner: &store,
            before_commit: &inspect,
        };
        let mut connection = session(&fixture.waiters);
        connection.version = version;
        fixture.queue(&gate, &mut connection);
        let mut out = Vec::new();
        command(
            &gate,
            &mut connection,
            &fixture.waiters,
            &[b"EXEC"],
            &mut out,
        )
        .unwrap();
        let (Frame::Array(reply), consumed) = Decoder::default()
            .decode(&out, version, Limits::default())
            .unwrap()
            .unwrap()
        else {
            panic!("expected an EXEC array");
        };
        assert_eq!(consumed, out.len());
        assert_eq!(reply.len(), 4);
        assert_eq!(
            reply[..3],
            [
                Frame::Integer(1),
                Frame::Simple(b"OK"),
                Frame::Simple(b"OK")
            ]
        );
        let nodes = match (version, &reply[3]) {
            (RespVersion::Resp2, Frame::Bulk(nodes)) => *nodes,
            (RespVersion::Resp3, Frame::Verbatim { format, data }) => {
                assert_eq!(**format, *b"txt");
                *data
            }
            _ => panic!("expected protocol-specific CLUSTER NODES text"),
        };
        let peer = std::str::from_utf8(nodes)
            .unwrap()
            .lines()
            .find(|line| line.starts_with(&fixture.peer))
            .unwrap();
        assert!(
            peer.ends_with(&format!(" connected {}", slot(KEY))),
            "{peer}"
        );
        assert_eq!(fixture.owner(), fixture.peer);
        let saved: serde_json::Value = serde_json::from_slice(&fixture.image()).unwrap();
        let peer = saved["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == fixture.peer)
            .unwrap();
        assert!(
            peer["slots"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!(slot(KEY)))
        );
        assert_eq!(fixture.prepared(), 0);
        Engine::get(&store, KEY, |value| assert!(value.is_none())).unwrap();
    }
}

#[test]
fn failed_configuration_publication_fences_committed_keyspace() {
    let fixture = Fixture::new();
    let store = store();
    assert_eq!(fixture.cluster().search_topology().unwrap().shards.len(), 1);
    let previous = fixture.image();
    let inspect = || {
        fixture.assert_prepared(&previous);
        let target = &fixture.cluster().file;
        std::fs::rename(target, fixture.directory.join("previous.conf"))?;
        std::fs::create_dir(target)?;
        Ok(())
    };
    let gate = RejectScope {
        inner: &store,
        before_commit: &inspect,
    };
    let mut connection = session(&fixture.waiters);
    fixture.queue(&gate, &mut connection);
    let mut out = Vec::new();
    assert!(
        command(
            &gate,
            &mut connection,
            &fixture.waiters,
            &[b"EXEC"],
            &mut out
        )
        .is_err()
    );
    assert!(out.is_empty());
    assert!(fixture.cluster().state.lock().unwrap().fenced);
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_fenced(&store, &fixture.waiters);
    assert_eq!(fixture.owner(), fixture.own);
    assert_eq!(
        std::fs::read(fixture.directory.join("previous.conf")).unwrap(),
        previous
    );
    assert_eq!(fixture.prepared(), 0);
    Engine::get(&store, KEY, |value| assert!(value.is_none())).unwrap();
}

#[test]
fn shared_configuration_prepare_failure_fences_routing() {
    let mut fixture = Fixture::new();
    let store = Memory::new(4);
    let previous = fixture.image();
    // A missing configuration parent rejects the real create_new call, before
    // rename is possible. Preserve the last committed image for comparison.
    let missing = fixture.directory.join("missing-parent").join("nodes.conf");
    let original = fixture.set_config_path(missing);
    let mut out = Vec::new();
    let error = fixture.transfer(&store, &mut out).unwrap_err();
    fixture.set_config_path(original);
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(
        out.is_empty(),
        "a failed save must not acknowledge the transfer"
    );
    assert_eq!(fixture.image(), previous);
    assert_eq!(fixture.prepared(), 0);
    assert_eq!(fixture.owner(), fixture.peer);
    assert!(
        fixture.cluster().routing_fenced(),
        "shared routing changed before the configuration image could be prepared"
    );
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_fenced(&store, &fixture.waiters);
    assert!(
        fixture
            .cluster()
            .save(&mut fixture.cluster().state.lock().unwrap())
            .is_err(),
        "repairing the path must not silently resume unpublished routing"
    );
}

#[test]
fn shared_configuration_rename_failure_fences_routing() {
    let fixture = Fixture::new();
    let store = Memory::new(4);
    let previous = fixture.image();
    let target = fixture.cluster().file.clone();
    let saved = fixture.directory.join("previous.conf");
    std::fs::rename(&target, &saved).unwrap();
    std::fs::create_dir(&target).unwrap();
    let mut out = Vec::new();
    assert!(fixture.transfer(&store, &mut out).is_err());
    // The prepared file could not replace a directory. Restoring the last
    // committed path must leave the failed shared-state transition fenced.
    std::fs::remove_dir(&target).unwrap();
    std::fs::rename(&saved, &target).unwrap();
    assert!(
        out.is_empty(),
        "a failed save must not acknowledge the transfer"
    );
    assert_eq!(fixture.image(), previous);
    assert_eq!(fixture.prepared(), 0);
    assert_eq!(fixture.owner(), fixture.peer);
    assert!(
        fixture.cluster().routing_fenced(),
        "shared routing changed even though rename did not publish its image"
    );
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_fenced(&store, &fixture.waiters);
}

#[test]
fn private_configuration_prepare_failure_preserves_live_routing() {
    let mut fixture = Fixture::new();
    let store = store();
    let previous = fixture.image();
    let missing = fixture.directory.join("missing-parent").join("nodes.conf");
    let original = fixture.set_config_path(missing);
    let mut connection = session(&fixture.waiters);
    fixture.queue(&store, &mut connection);
    let mut out = Vec::new();
    let error = command(
        &store,
        &mut connection,
        &fixture.waiters,
        &[b"EXEC"],
        &mut out,
    )
    .unwrap_err();
    fixture.set_config_path(original);
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(out.is_empty());
    assert_eq!(fixture.image(), previous);
    assert_eq!(fixture.prepared(), 0);
    assert_eq!(fixture.owner(), fixture.own);
    assert!(!fixture.cluster().routing_fenced());
    Engine::get(&store, KEY, |value| {
        assert_eq!(value, Some(b"retained".as_slice()))
    })
    .unwrap();
}

#[test]
fn shared_configuration_save_publishes_before_success() {
    let fixture = Fixture::new();
    let store = Memory::new(4);
    let previous = fixture.image();
    let mut out = Vec::new();
    fixture.transfer(&store, &mut out).unwrap();
    assert_eq!(out, crate::resp::OK);
    assert_ne!(fixture.image(), previous);
    assert_eq!(fixture.prepared(), 0);
    assert_eq!(fixture.owner(), fixture.peer);
    assert!(!fixture.cluster().routing_fenced());
    let saved: serde_json::Value = serde_json::from_slice(&fixture.image()).unwrap();
    let peer = saved["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == fixture.peer)
        .unwrap();
    assert!(
        peer["slots"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(slot(KEY)))
    );
}

#[test]
fn watched_abort_does_not_prepare_cluster_configuration() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let fixture = Fixture::new();
        let store = store();
        let previous = fixture.image();
        let mut connection = session(&fixture.waiters);
        connection.version = version;
        let mut out = Vec::new();
        command(
            &store,
            &mut connection,
            &fixture.waiters,
            &[b"WATCH", KEY],
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"+OK\r\n");
        fixture.queue(&store, &mut connection);
        Engine::put(&store, KEY, b"changed", None).unwrap();
        out.clear();
        command(
            &store,
            &mut connection,
            &fixture.waiters,
            &[b"EXEC"],
            &mut out,
        )
        .unwrap();
        assert_eq!(
            out,
            if version == RespVersion::Resp2 {
                b"*-1\r\n".as_slice()
            } else {
                b"_\r\n".as_slice()
            }
        );
        assert_eq!(fixture.owner(), fixture.own);
        assert_eq!(fixture.image(), previous);
        assert_eq!(fixture.prepared(), 0);
    }
}

#[test]
fn rejected_durable_exec_reopens_with_original_key_and_slot_owner() {
    let fixture = Fixture::new();
    let directory = fixture.directory.join("native");
    let previous = fixture.image();
    {
        let native = nazo_state::DurableStore::open_with_shards(&directory, 1).unwrap();
        let store = crate::engine::Persisted::borrowed(&native);
        Engine::put(&store, KEY, b"retained", None).unwrap();
        let inspect = || {
            fixture.assert_prepared(&previous);
            Err(io::Error::other("test rejected scope commit"))
        };
        let gate = RejectScope {
            inner: &store,
            before_commit: &inspect,
        };
        let mut connection = session(&fixture.waiters);
        fixture.queue(&gate, &mut connection);
        let mut out = Vec::new();
        assert!(
            command(
                &gate,
                &mut connection,
                &fixture.waiters,
                &[b"EXEC"],
                &mut out
            )
            .is_err()
        );
        assert!(out.is_empty());
    }
    let recovered = nazo_state::DurableStore::open_with_shards(&directory, 1).unwrap();
    recovered
        .read(KEY, |value| assert_eq!(value, Some(b"retained".as_slice())))
        .unwrap();
    assert_eq!(fixture.owner(), fixture.own);
    assert_eq!(fixture.image(), previous);
    assert_eq!(fixture.prepared(), 0);
}

#[cfg(feature = "timeseries")]
#[test]
fn checked_timeseries_topology_observes_shared_and_private_save_failure() {
    let mut fixture = Fixture::new();
    let memory = Memory::new(4);
    assert!(fixture.cluster().checked_timeseries_topology().is_some());
    let original = fixture.set_config_path(fixture.directory.join("missing").join("nodes.conf"));
    let mut out = Vec::new();
    assert!(fixture.transfer(&memory, &mut out).is_err());
    fixture.set_config_path(original);
    assert!(fixture.cluster().checked_timeseries_topology().is_none());

    // A private draft rejected before the native commit has not changed the
    // published topology and must not disable the committed TimeSeries view.
    let mut fixture = Fixture::new();
    let memory = store();
    let original = fixture.set_config_path(fixture.directory.join("missing").join("nodes.conf"));
    let mut connection = session(&fixture.waiters);
    fixture.queue(&memory, &mut connection);
    out.clear();
    assert!(
        command(
            &memory,
            &mut connection,
            &fixture.waiters,
            &[b"EXEC"],
            &mut out,
        )
        .is_err()
    );
    fixture.set_config_path(original);
    assert!(fixture.cluster().checked_timeseries_topology().is_some());
}
