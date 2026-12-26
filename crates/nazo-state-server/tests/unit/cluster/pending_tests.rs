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
            links: Default::default(),
            migration: Default::default(),
            state: Mutex::new(State {
                own,
                internal_secret: [0; 40],
                nodes: [(peer.id.clone(), peer)].into(),
                seeds: BTreeSet::new(),
                released_task: None,
                forgotten: BTreeMap::new(),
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
    #[cfg(feature = "search")]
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
        assert!(cluster.query_topology().is_none());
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
    #[cfg(feature = "timeseries")]
    let mut fixture = fixture;
    let store = store();
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, false);
    #[cfg(feature = "search")]
    assert_eq!(fixture.cluster().query_topology().unwrap().shards.len(), 1);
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
    #[cfg(feature = "search")]
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, true);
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
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, false);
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
    #[cfg(feature = "search")]
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, true);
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
    #[cfg(feature = "timeseries")]
    let mut fixture = fixture;
    let store = Memory::new(4);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, false);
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
    #[cfg(feature = "search")]
    fixture.assert_search_fenced(&store);
    #[cfg(feature = "timeseries")]
    crate::timeseries_cluster::fence_tests::assert_routes(&store, &mut fixture.waiters, true);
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
        let store = crate::engine::PersistedView::borrowed(&native);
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

// SAVECONFIG rewrites an already published image. Its direct I/O failure must
// not poison unchanged routing; transactional publication keeps its separate
// native-commit boundary. These tests intentionally call the real Session
// handlers and the real filesystem, without a production injection hook.
mod save_current {
    use super::*;
    use crate::{resp::Args, session::Delivery};

    #[cfg(feature = "search")]
    const DOC: &[u8] = b"{pending-slot}:doc:one";
    #[cfg(feature = "search")]
    const PREFIX: &[u8] = b"{pending-slot}:doc:";
    #[cfg(feature = "search")]
    const INDEX: &[u8] = b"saved-index";
    const PRIOR_REPLY: &[u8] = b"+previous reply\r\n";

    fn arguments(parts: &[&[u8]]) -> (Vec<u8>, Vec<(usize, usize)>) {
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        for part in parts {
            let start = bytes.len();
            bytes.extend_from_slice(part);
            spans.push((start, bytes.len()));
        }
        (bytes, spans)
    }

    // Use Session admission, live routing, transaction dispatch and the
    // ordinary control handler. The older test_support::command deliberately
    // accepts only MULTI/EXEC/queued commands, so cannot test a direct SAVE.
    fn direct(
        db: &impl Engine,
        connection: &mut Session,
        waiters: &Waiters,
        parts: &[&[u8]],
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let (bytes, spans) = arguments(parts);
        let args = Args::from_spans(&bytes, &spans);
        if !connection.authorize(&waiters.acl, args, out) {
            return Ok(());
        }
        let _authority = connection.authority_scope();
        if let Some(cluster) = &waiters.cluster {
            let before = out.len();
            let route = cluster.route(
                args,
                connection.asking(),
                connection.readonly(),
                connection.route_keys(args),
                out,
            );
            assert!(matches!(route, crate::cluster::Route::Local));
            connection.restore_asking(false);
            if out.len() != before {
                connection.reject_routing(args.at(0).eq_ignore_ascii_case(b"EXEC"));
                return Ok(());
            }
        }
        let mut delivery = Delivery::new(&waiters.channels, waiters);
        if let Some(result) = connection.transaction(db, args, out, &mut delivery, 0, false) {
            return result;
        }
        if !connection.control(db, args, out, &mut delivery, 0, false)? {
            let named = crate::database::Database::new(db, connection.db).with_waiters(waiters);
            crate::engine::execute_version(&named, args, out, connection.version)?;
        }
        Ok(())
    }

    #[cfg(feature = "search")]
    fn seed_search(fixture: &Fixture, db: &impl Engine) {
        let mut connection = session(&fixture.waiters);
        let mut out = Vec::new();
        direct(
            db,
            &mut connection,
            &fixture.waiters,
            &[b"HSET", DOC, b"body", b"fruit"],
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b":1\r\n");
        out.clear();
        direct(
            db,
            &mut connection,
            &fixture.waiters,
            &[
                b"FT.CREATE",
                INDEX,
                b"PREFIX",
                b"1",
                PREFIX,
                b"SCHEMA",
                b"body",
                b"TEXT",
            ],
            &mut out,
        )
        .unwrap();
        assert_eq!(out, crate::resp::OK);
    }

    fn assert_routing_unchanged(fixture: &Fixture, before: &State) {
        let actual = fixture.cluster().state.lock().unwrap();
        assert_eq!(actual.owners, before.owners);
        assert_eq!(actual.unclaimed, before.unclaimed);
        assert_eq!(actual.importing, before.importing);
        assert_eq!(actual.migrating, before.migrating);
        assert_eq!(actual.epoch, before.epoch);
        assert_eq!(actual.voted_epoch, before.voted_epoch);
        assert_eq!(actual.nodes.len(), before.nodes.len());
        for (actual, before) in actual.nodes().zip(before.nodes()) {
            assert_eq!(
                (
                    &actual.id,
                    &actual.shard_id,
                    actual.address,
                    actual.bus,
                    actual.epoch,
                    &actual.master,
                    &actual.slots,
                    actual.failed,
                ),
                (
                    &before.id,
                    &before.shard_id,
                    before.address,
                    before.bus,
                    before.epoch,
                    &before.master,
                    &before.slots,
                    before.failed,
                )
            );
        }
        // offset/last are observational runtime fields, not the saved routing
        // image. CLUSTER's ordinary handler may refresh its current offset.
    }

    fn assert_available(fixture: &Fixture, db: &impl Engine, expected: &[u8]) {
        assert!(!fixture.cluster().routing_fenced());
        #[cfg(feature = "search")]
        {
            let topology = fixture.cluster().query_topology().unwrap();
            assert_eq!(topology.own, fixture.own);
            assert_eq!(topology.shards.len(), 1);
            assert_eq!(topology.shards[0].id, fixture.own);
        }
        let mut connection = session(&fixture.waiters);
        let mut out = Vec::new();
        direct(
            db,
            &mut connection,
            &fixture.waiters,
            &[b"GET", KEY],
            &mut out,
        )
        .unwrap();
        let (reply, consumed) = Decoder::default()
            .decode(&out, RespVersion::Resp2, Limits::default())
            .unwrap()
            .unwrap();
        assert_eq!(consumed, out.len());
        assert_eq!(reply, Frame::Bulk(expected));
        #[cfg(feature = "search")]
        {
            out.clear();
            let query = [b"FT.SEARCH".as_slice(), INDEX, b"fruit", b"NOCONTENT"];
            direct(db, &mut connection, &fixture.waiters, &query, &mut out).unwrap();
            let (reply, consumed) = Decoder::default()
                .decode(&out, RespVersion::Resp2, Limits::default())
                .unwrap()
                .unwrap();
            assert_eq!(consumed, out.len());
            assert_eq!(
                reply,
                Frame::Array(vec![Frame::Integer(1), Frame::Bulk(DOC)])
            );

            // The RPC handler has its own fencing boundary. Check a real native
            // shard result as well as the Session's keyless Search admission.
            out.clear();
            let (bytes, spans) = arguments(&query);
            let _authority = connection.authority_scope();
            crate::search_cluster::query::local(
                db,
                0,
                Args::from_spans(&bytes, &spans),
                RespVersion::Resp2,
                5000,
                &fixture.waiters,
                &mut out,
            )
            .unwrap();
            let (Frame::Array(envelope), consumed) = Decoder::default()
                .decode(&out, RespVersion::Resp2, Limits::default())
                .unwrap()
                .unwrap()
            else {
                panic!("expected a Search shard envelope");
            };
            assert_eq!(consumed, out.len());
            assert_eq!(envelope.len(), 2);
            let Frame::Bulk(body) = &envelope[0] else {
                panic!("expected the native shard result");
            };
            let (Frame::Array(fields), consumed) = Decoder::default()
                .decode(body, RespVersion::Resp2, Limits::default())
                .unwrap()
                .unwrap()
            else {
                panic!("expected a Search candidate batch");
            };
            assert_eq!(consumed, body.len());
            assert_eq!(fields.len(), 3);
            assert_eq!(fields[0], Frame::Integer(1));
            assert_eq!(fields[1], Frame::Integer(0));
            let Frame::Array(rows) = &fields[2] else {
                panic!("expected native Search candidates");
            };
            assert_eq!(rows.len(), 1);
            let Frame::Array(row) = &rows[0] else {
                panic!("expected one native Search candidate");
            };
            assert_eq!(row[0], Frame::Bulk(DOC));
        }
    }

    fn queue_save(fixture: &Fixture, db: &impl Engine, connection: &mut Session, write: bool) {
        let mut out = Vec::new();
        direct(db, connection, &fixture.waiters, &[b"MULTI"], &mut out).unwrap();
        assert_eq!(out, crate::resp::OK);
        if write {
            out.clear();
            direct(
                db,
                connection,
                &fixture.waiters,
                &[b"SET", KEY, b"changed"],
                &mut out,
            )
            .unwrap();
            assert_eq!(out, b"+QUEUED\r\n");
        }
        out.clear();
        direct(
            db,
            connection,
            &fixture.waiters,
            &[b"CLUSTER", b"SAVECONFIG"],
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"+QUEUED\r\n");
    }

    fn assert_exec_ok(out: &[u8], version: RespVersion, write: bool) {
        let (Frame::Array(replies), consumed) = Decoder::default()
            .decode(out, version, Limits::default())
            .unwrap()
            .unwrap()
        else {
            panic!("expected an EXEC array");
        };
        assert_eq!(consumed, out.len());
        assert_eq!(replies.len(), 1 + usize::from(write));
        for reply in replies {
            assert_eq!(reply, Frame::Simple(b"OK"));
        }
    }

    fn assert_save_prepared(fixture: &Fixture, previous: &[u8]) {
        assert_eq!(fixture.image(), previous);
        assert_eq!(fixture.prepared(), 1);
        assert!(fixture.cluster().state.try_lock().is_err());
        let source = fixture.cluster().state_source();
        assert_eq!(
            source.lock().unwrap().owner(slot(KEY)).unwrap().id,
            fixture.own
        );
    }

    #[test]
    fn direct_saveconfig_prepare_failure_keeps_service_and_can_retry() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut fixture = Fixture::new();
            let db = store();
            #[cfg(feature = "search")]
            seed_search(&fixture, &db);
            assert_available(&fixture, &db, b"retained");
            let previous = fixture.image();
            let routing = fixture.cluster().state.lock().unwrap().clone();
            let missing = fixture.directory.join("missing-parent").join("nodes.conf");
            let original = fixture.set_config_path(missing);
            let mut connection = session(&fixture.waiters);
            connection.version = version;
            let mut out = PRIOR_REPLY.to_vec();
            let error = direct(
                &db,
                &mut connection,
                &fixture.waiters,
                &[b"CLUSTER", b"SAVECONFIG"],
                &mut out,
            )
            .unwrap_err();
            fixture.set_config_path(original);
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert_eq!(out, PRIOR_REPLY);
            assert_eq!(fixture.image(), previous);
            assert_eq!(fixture.prepared(), 0);
            assert_routing_unchanged(&fixture, &routing);
            assert_available(&fixture, &db, b"retained");
            out.clear();
            direct(
                &db,
                &mut connection,
                &fixture.waiters,
                &[b"CLUSTER", b"SAVECONFIG"],
                &mut out,
            )
            .unwrap();
            assert_eq!(out, crate::resp::OK);
            assert_eq!(fixture.image(), previous);
            assert_eq!(fixture.prepared(), 0);
            assert_routing_unchanged(&fixture, &routing);
            assert_available(&fixture, &db, b"retained");
        }
    }

    #[test]
    fn direct_saveconfig_rename_failure_keeps_service_and_can_retry() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let fixture = Fixture::new();
            let db = store();
            #[cfg(feature = "search")]
            seed_search(&fixture, &db);
            assert_available(&fixture, &db, b"retained");
            let previous = fixture.image();
            let routing = fixture.cluster().state.lock().unwrap().clone();
            let target = fixture.cluster().file.clone();
            let saved = fixture.directory.join("previous.conf");
            std::fs::rename(&target, &saved).unwrap();
            std::fs::create_dir(&target).unwrap();
            let mut connection = session(&fixture.waiters);
            connection.version = version;
            let mut out = PRIOR_REPLY.to_vec();
            assert!(
                direct(
                    &db,
                    &mut connection,
                    &fixture.waiters,
                    &[b"CLUSTER", b"SAVECONFIG"],
                    &mut out,
                )
                .is_err()
            );
            assert_eq!(out, PRIOR_REPLY);
            assert_eq!(std::fs::read(&saved).unwrap(), previous);
            std::fs::remove_dir(&target).unwrap();
            std::fs::rename(&saved, &target).unwrap();
            assert_eq!(fixture.prepared(), 0);
            assert_routing_unchanged(&fixture, &routing);
            assert_available(&fixture, &db, b"retained");
            out.clear();
            direct(
                &db,
                &mut connection,
                &fixture.waiters,
                &[b"CLUSTER", b"SAVECONFIG"],
                &mut out,
            )
            .unwrap();
            assert_eq!(out, crate::resp::OK);
            assert_eq!(fixture.image(), previous);
            assert_eq!(fixture.prepared(), 0);
            assert_routing_unchanged(&fixture, &routing);
            assert_available(&fixture, &db, b"retained");
        }
    }

    #[test]
    fn direct_saveconfig_success_keeps_routing_and_native_search() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let fixture = Fixture::new();
            let db = store();
            #[cfg(feature = "search")]
            seed_search(&fixture, &db);
            let previous = fixture.image();
            let routing = fixture.cluster().state.lock().unwrap().clone();
            let mut connection = session(&fixture.waiters);
            connection.version = version;
            let mut out = Vec::new();
            direct(
                &db,
                &mut connection,
                &fixture.waiters,
                &[b"CLUSTER", b"SAVECONFIG"],
                &mut out,
            )
            .unwrap();
            assert_eq!(out, crate::resp::OK);
            assert_eq!(fixture.image(), previous);
            assert_eq!(fixture.prepared(), 0);
            assert_routing_unchanged(&fixture, &routing);
            assert_available(&fixture, &db, b"retained");
        }
    }

    #[test]
    fn saveconfig_cannot_clear_an_existing_mutation_fence() {
        let mut fixture = Fixture::new();
        let db = Memory::new(4);
        let previous = fixture.image();
        let missing = fixture.directory.join("missing-parent").join("nodes.conf");
        let original = fixture.set_config_path(missing);
        let mut out = Vec::new();
        assert!(fixture.transfer(&db, &mut out).is_err());
        fixture.set_config_path(original);
        assert!(out.is_empty());
        assert!(fixture.cluster().routing_fenced());
        assert_eq!(fixture.owner(), fixture.peer);
        let mut connection = session(&fixture.waiters);
        for exec in [false, true] {
            if exec {
                queue_save(&fixture, &db, &mut connection, false);
            }
            out = PRIOR_REPLY.to_vec();
            let parts = if exec {
                &[b"EXEC".as_slice()][..]
            } else {
                &[b"CLUSTER".as_slice(), b"SAVECONFIG"][..]
            };
            let error =
                direct(&db, &mut connection, &fixture.waiters, parts, &mut out).unwrap_err();
            assert_eq!(
                error.to_string(),
                "cluster configuration publication failed; reopen the server"
            );
            assert_eq!(out, PRIOR_REPLY);
            assert_eq!(fixture.image(), previous);
            assert_eq!(fixture.prepared(), 0);
            assert_eq!(fixture.owner(), fixture.peer);
            assert!(fixture.cluster().routing_fenced());
            #[cfg(feature = "search")]
            fixture.assert_search_fenced(&db);
        }
    }

    #[test]
    fn exec_saveconfig_prepare_failure_rolls_back_writes_and_can_retry() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            for write in [false, true] {
                let mut fixture = Fixture::new();
                let db = store();
                #[cfg(feature = "search")]
                seed_search(&fixture, &db);
                let previous = fixture.image();
                let routing = fixture.cluster().state.lock().unwrap().clone();
                let missing = fixture.directory.join("missing-parent").join("nodes.conf");
                let original = fixture.set_config_path(missing);
                let inspected = Cell::new(false);
                let inspect = || {
                    inspected.set(true);
                    Ok(())
                };
                let gate = RejectScope {
                    inner: &db,
                    before_commit: &inspect,
                };
                let mut connection = session(&fixture.waiters);
                connection.version = version;
                queue_save(&fixture, &gate, &mut connection, write);
                let mut out = PRIOR_REPLY.to_vec();
                let error = direct(
                    &gate,
                    &mut connection,
                    &fixture.waiters,
                    &[b"EXEC"],
                    &mut out,
                )
                .unwrap_err();
                fixture.set_config_path(original);
                assert_eq!(error.kind(), io::ErrorKind::NotFound);
                assert!(!inspected.get(), "native commit must not be attempted");
                assert_eq!(out, PRIOR_REPLY);
                assert_eq!(fixture.image(), previous);
                assert_eq!(fixture.prepared(), 0);
                assert_routing_unchanged(&fixture, &routing);
                assert_available(&fixture, &db, b"retained");
                queue_save(&fixture, &db, &mut connection, write);
                out.clear();
                direct(&db, &mut connection, &fixture.waiters, &[b"EXEC"], &mut out).unwrap();
                assert_exec_ok(&out, version, write);
                assert_eq!(fixture.image(), previous);
                assert_eq!(fixture.prepared(), 0);
                assert_routing_unchanged(&fixture, &routing);
                assert_available(&fixture, &db, if write { b"changed" } else { b"retained" });
            }
        }
    }

    #[test]
    fn exec_saveconfig_storage_rejection_discards_the_prepared_image() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            for write in [false, true] {
                let fixture = Fixture::new();
                let db = store();
                #[cfg(feature = "search")]
                seed_search(&fixture, &db);
                let previous = fixture.image();
                let routing = fixture.cluster().state.lock().unwrap().clone();
                let inspected = Cell::new(false);
                let inspect = || {
                    assert_save_prepared(&fixture, &previous);
                    inspected.set(true);
                    Err(io::Error::other("test rejected SAVECONFIG scope"))
                };
                let gate = RejectScope {
                    inner: &db,
                    before_commit: &inspect,
                };
                let mut connection = session(&fixture.waiters);
                connection.version = version;
                queue_save(&fixture, &gate, &mut connection, write);
                let mut out = PRIOR_REPLY.to_vec();
                let error = direct(
                    &gate,
                    &mut connection,
                    &fixture.waiters,
                    &[b"EXEC"],
                    &mut out,
                )
                .unwrap_err();
                assert_eq!(error.to_string(), "test rejected SAVECONFIG scope");
                assert!(inspected.get());
                assert_eq!(out, PRIOR_REPLY);
                assert_eq!(fixture.image(), previous);
                assert_eq!(fixture.prepared(), 0);
                assert_routing_unchanged(&fixture, &routing);
                assert_available(&fixture, &db, b"retained");
            }
        }
    }

    #[test]
    fn exec_saveconfig_success_respects_the_prepared_commit_boundary() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            for write in [false, true] {
                let fixture = Fixture::new();
                let db = store();
                #[cfg(feature = "search")]
                seed_search(&fixture, &db);
                let previous = fixture.image();
                let routing = fixture.cluster().state.lock().unwrap().clone();
                let inspected = Cell::new(false);
                let inspect = || {
                    assert_save_prepared(&fixture, &previous);
                    inspected.set(true);
                    Ok(())
                };
                let gate = RejectScope {
                    inner: &db,
                    before_commit: &inspect,
                };
                let mut connection = session(&fixture.waiters);
                connection.version = version;
                queue_save(&fixture, &gate, &mut connection, write);
                let mut out = Vec::new();
                direct(
                    &gate,
                    &mut connection,
                    &fixture.waiters,
                    &[b"EXEC"],
                    &mut out,
                )
                .unwrap();
                assert!(inspected.get());
                assert_exec_ok(&out, version, write);
                assert_eq!(fixture.image(), previous);
                assert_eq!(fixture.prepared(), 0);
                assert_routing_unchanged(&fixture, &routing);
                assert_available(&fixture, &db, if write { b"changed" } else { b"retained" });
            }
        }
    }

    #[test]
    fn exec_saveconfig_postcommit_publish_failure_keeps_existing_fence() {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            for write in [false, true] {
                let fixture = Fixture::new();
                let db = store();
                #[cfg(feature = "search")]
                seed_search(&fixture, &db);
                let previous = fixture.image();
                let routing = fixture.cluster().state.lock().unwrap().clone();
                let target = fixture.cluster().file.clone();
                let saved = fixture.directory.join("previous.conf");
                let inspected = Cell::new(false);
                let inspect = || {
                    assert_save_prepared(&fixture, &previous);
                    std::fs::rename(&target, &saved)?;
                    std::fs::create_dir(&target)?;
                    inspected.set(true);
                    Ok(())
                };
                let gate = RejectScope {
                    inner: &db,
                    before_commit: &inspect,
                };
                let mut connection = session(&fixture.waiters);
                connection.version = version;
                queue_save(&fixture, &gate, &mut connection, write);
                let mut out = PRIOR_REPLY.to_vec();
                assert!(
                    direct(
                        &gate,
                        &mut connection,
                        &fixture.waiters,
                        &[b"EXEC"],
                        &mut out,
                    )
                    .is_err()
                );
                assert!(inspected.get());
                assert_eq!(out, PRIOR_REPLY);
                assert_eq!(std::fs::read(&saved).unwrap(), previous);
                std::fs::remove_dir(&target).unwrap();
                std::fs::rename(&saved, &target).unwrap();
                assert_eq!(fixture.image(), previous);
                assert_eq!(fixture.prepared(), 0);
                assert_routing_unchanged(&fixture, &routing);
                Engine::get(&db, KEY, |value| {
                    let expected = if write {
                        b"changed".as_slice()
                    } else {
                        b"retained"
                    };
                    assert_eq!(value, Some(expected));
                })
                .unwrap();
                // Pending publication follows native commit even for a SAVE-
                // only EXEC. This control intentionally preserves its current
                // conservative fail-closed contract; no pending policy change
                // is hidden inside the direct-save correction.
                assert!(fixture.cluster().routing_fenced());
                #[cfg(feature = "search")]
                fixture.assert_search_fenced(&db);
                out = PRIOR_REPLY.to_vec();
                assert!(
                    direct(
                        &db,
                        &mut connection,
                        &fixture.waiters,
                        &[b"CLUSTER", b"SAVECONFIG"],
                        &mut out,
                    )
                    .is_err()
                );
                assert_eq!(out, PRIOR_REPLY);
                assert!(fixture.cluster().routing_fenced());
            }
        }
    }
}

#[test]
fn restore_requires_saved_identity_and_election_state() {
    let fixture = Fixture::new();
    let file = &fixture.cluster().file;
    let restore = || State::restore(file, ([127, 0, 0, 1], 6380).into(), 16380);
    let original: serde_json::Value = serde_json::from_slice(&fixture.image()).unwrap();
    assert_eq!(restore().unwrap().own.id, fixture.own);
    for (path, field) in [
        ("", "self"),
        ("", "voted_epoch"),
        ("/nodes/0", "shard_id"),
        ("/nodes/0", "epoch"),
        ("/nodes/0", "master"),
    ] {
        let mut image = original.clone();
        image
            .pointer_mut(path)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field)
            .unwrap();
        let bytes = serde_json::to_vec(&image).unwrap();
        std::fs::write(file, &bytes).unwrap();
        assert!(restore().is_err(), "{field}");
        assert_eq!(fixture.image(), bytes);
    }
}

#[test]
fn replica_reset_prepares_before_deleting_keys_and_discards_rejected_drafts() {
    let mut fixture = Fixture::new();
    let db = store();
    {
        let cluster = fixture.cluster();
        let mut state = cluster.state.lock().unwrap();
        state.own.master = Some(fixture.peer.clone());
        cluster.save(&mut state).unwrap();
    }
    let before = fixture.image();
    let mut out = Vec::new();
    let missing = fixture.directory.join("missing-parent").join("nodes.conf");
    let original = fixture.set_config_path(missing);
    let error = fixture
        .cluster()
        .reset(&db, Some(b"HARD"), &mut out)
        .unwrap_err();
    fixture.set_config_path(original);
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    let gate = RejectScope {
        inner: &db,
        before_commit: &|| {
            assert_eq!(fixture.prepared(), 1);
            assert_eq!(fixture.image(), before);
            Err(io::Error::other("rejected reset"))
        },
    };
    let error = fixture.cluster().reset(&gate, None, &mut out).unwrap_err();
    assert_eq!(error.to_string(), "rejected reset");
    assert!(out.is_empty());
    assert_eq!(fixture.prepared(), 0);
    assert_eq!(fixture.image(), before);
    assert!(!fixture.cluster().routing_fenced());
    assert_eq!(
        fixture.cluster().state.lock().unwrap().own.master.as_ref(),
        Some(&fixture.peer)
    );
    Engine::get(&db, KEY, |value| {
        assert_eq!(value, Some(b"retained".as_slice()))
    })
    .unwrap();
}

#[test]
fn reset_refuses_primary_keys_and_flushes_a_replica_before_restoring_as_primary() {
    let fixture = Fixture::new();
    let cluster = fixture.cluster();
    let db = store();
    let before = fixture.image();
    let mut out = Vec::new();
    cluster.reset(&db, Some(b"HARD"), &mut out).unwrap();
    assert!(out.starts_with(b"-ERR CLUSTER RESET"));
    assert_eq!(fixture.image(), before);
    let own = {
        let mut state = cluster.state.lock().unwrap();
        state.own.master = Some(fixture.peer.clone());
        state.voted_epoch = 1;
        cluster.save(&mut state).unwrap();
        state.own.clone()
    };
    out.clear();
    cluster.forget(fixture.peer.as_bytes(), &mut out).unwrap();
    assert_eq!(out, b"-ERR Can't forget my master!\r\n");
    out.clear();
    cluster.reset(&db, None, &mut out).unwrap();
    assert_eq!(out, crate::resp::OK);
    Engine::get(&db, KEY, |value| assert!(value.is_none())).unwrap();
    let soft = State::restore(&cluster.file, own.address, own.bus).unwrap();
    assert_eq!(soft.own.id, own.id);
    assert_eq!(soft.own.shard_id, own.shard_id);
    assert_eq!((soft.epoch, soft.voted_epoch, soft.own.epoch), (2, 1, 1));
    assert!(soft.own.master.is_none() && soft.nodes.is_empty());
    assert!(soft.own.slots.iter().all(|byte| *byte == 0));
    out.clear();
    cluster.reset(&db, Some(b"HARD"), &mut out).unwrap();
    assert_eq!(out, crate::resp::OK);
    let hard = State::restore(&cluster.file, own.address, own.bus).unwrap();
    assert_ne!(hard.own.id, own.id);
    assert_ne!(hard.own.shard_id, own.shard_id);
    assert_eq!((hard.epoch, hard.voted_epoch, hard.own.epoch), (0, 0, 0));
}

#[test]
fn cancel_migration_before_snapshot_never_publishes_the_target_slot() {
    use crate::resp::Args;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    let fixture = Fixture::new();
    let cluster = fixture.waiters.cluster.as_ref().unwrap();
    let db = Arc::new(store());
    cluster.bind_migration(&db);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    {
        let mut state = cluster.state.lock().unwrap();
        state.nodes.get_mut(&fixture.peer).unwrap().bus = listener.local_addr().unwrap().port();
        state.assign_slot(42, &fixture.peer);
        cluster.save(&mut state).unwrap();
    }
    let before = fixture.image();
    let call = |args: &[&[u8]]| {
        let mut out = Vec::new();
        cluster
            .migration_command(Args::Borrowed(args), RespVersion::Resp2, &mut out)
            .unwrap();
        out
    };
    let import = &[b"CLUSTER".as_slice(), b"MIGRATION", b"IMPORT", b"42", b"42"];
    let reply = call(import);
    assert!(reply.starts_with(b"$40\r\n"), "{reply:?}");
    let id = &reply[5..45];
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    peer.read_exact(&mut [0; 170]).unwrap();
    assert!(call(import).starts_with(b"-ERR Another migration"));
    let cancel = &[b"CLUSTER".as_slice(), b"MIGRATION", b"CANCEL", b"ID", id];
    assert_eq!(call(cancel), b":1\r\n");
    assert_eq!(call(cancel), b":0\r\n");
    peer.write_all(&0u32.to_be_bytes()).unwrap();
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    let status = call(&[b"CLUSTER", b"MIGRATION", b"STATUS", b"ID", id]);
    assert!(String::from_utf8(status).unwrap().contains("canceled"));
    assert_eq!(fixture.image(), before);
}

#[cfg(feature = "lua")]
#[test]
fn eval_family_routes_only_declared_keys_and_keeps_write_variants_off_read_replicas() {
    use super::RouteKeys;
    use crate::resp::Args;

    for (verb, writes) in [
        (b"EVAL".as_slice(), true),
        (b"EVALSHA", true),
        (b"EVAL_RO", false),
        (b"EVALSHA_RO", false),
    ] {
        let args = [
            verb,
            b"script",
            b"2",
            b"{owned}:a",
            b"{owned}:b",
            b"{else}:not-a-key",
        ];
        let keys = RouteKeys::command(Args::Borrowed(&args));
        assert_eq!(keys.names, &[b"{owned}:a".as_slice(), b"{owned}:b"]);
        assert_eq!(keys.checked, 2);
        assert_eq!(keys.writes, writes, "{verb:?}");
    }
}
