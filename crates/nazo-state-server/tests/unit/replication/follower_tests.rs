//! Actual FULLRESYNC traffic with deterministic storage and role boundaries.
use super::*;
use crate::engine::{LiveRowVisitor, Memory};
use nazo_state::{Change, EntryRef, TransactionEdit, TransactionRead};
#[cfg(feature = "cluster")]
use std::cell::Cell;
use std::{
    net::TcpListener,
    sync::mpsc::{self, Receiver, Sender},
};

#[path = "follower_fullsync_admission_tests.rs"]
mod fullsync_admission_tests;

#[cfg(feature = "cluster")]
thread_local! {
    static REJECT_TRANSPORT: Cell<bool> = const { Cell::new(false) };
}

#[cfg(feature = "cluster")]
pub(super) fn reject_transport_if_armed() -> io::Result<()> {
    if REJECT_TRANSPORT.replace(false) {
        Err(io::Error::other(
            "injected replica transport start rejection",
        ))
    } else {
        Ok(())
    }
}

#[cfg(feature = "cluster")]
pub(super) fn with_rejected_transport<R>(run: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REJECT_TRANSPORT.set(false);
        }
    }
    assert!(!REJECT_TRANSPORT.replace(true));
    let _reset = Reset;
    run()
}

struct SnapshotSignal {
    store: Memory,
    entered: Sender<()>,
}
impl Engine for SnapshotSignal {
    const ATOMIC_COMMANDS: bool = true;
    fn replace_snapshot_with_publish(
        &self,
        entries: Vec<nazo_state::SnapshotEntry>,
        published: impl FnOnce(),
    ) -> io::Result<()> {
        self.entered.send(()).unwrap();
        self.store.replace_snapshot_with_publish(entries, published)
    }
    fn observe_keys(&self, observer: &Arc<nazo_state::KeyObserver>) -> io::Result<()> {
        Engine::observe_keys(&self.store, observer)
    }
    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Vec<(Vec<u8>, TransactionEdit)>, R)>,
    ) -> io::Result<R> {
        Engine::command_scope(&self.store, run)
    }
    fn visit_live_rows(&self, visit: &mut LiveRowVisitor<'_>) -> io::Result<()> {
        Engine::visit_live_rows(&self.store, visit)
    }
    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&self.store, key, read)
    }
    fn entry<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> R,
    ) -> io::Result<R> {
        Engine::entry(&self.store, key, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&self.store, key, edit)
    }
    fn put(&self, key: &[u8], value: &[u8], deadline: Option<Instant>) -> io::Result<()> {
        Engine::put(&self.store, key, value, deadline)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&self.store, key)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&self.store, entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&self.store, keys)
    }
    fn expire(&self, key: &[u8], deadline: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&self.store, key, deadline)
    }
    fn expire_if(
        &self,
        key: &[u8],
        deadline: Option<Instant>,
        condition: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&self.store, key, deadline, condition)
    }
    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&self.store)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&self.store, keys, read)
    }
}

fn request(reader: &mut BufReader<std::net::TcpStream>) -> Vec<Vec<u8>> {
    let count = line(reader)
        .unwrap()
        .strip_prefix('*')
        .unwrap()
        .parse()
        .unwrap();
    (0..count)
        .map(|_| {
            let length = line(reader)
                .unwrap()
                .strip_prefix('$')
                .unwrap()
                .parse()
                .unwrap();
            let mut word = vec![0; length];
            reader.read_exact(&mut word).unwrap();
            let mut end = [0; 2];
            reader.read_exact(&mut end).unwrap();
            assert_eq!(end, *b"\r\n");
            word
        })
        .collect()
}

fn upstream(snapshot: Vec<u8>) -> (SocketAddr, Receiver<()>, Sender<()>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let (sent, received) = mpsc::channel();
    let (finish, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(socket);
        for expected in [b"PING".as_slice(), b"REPLCONF", b"REPLCONF"] {
            assert_eq!(request(&mut reader)[0], expected);
            reader.get_mut().write_all(b"+OK\r\n").unwrap();
        }
        assert_eq!(request(&mut reader)[0], b"PSYNC");
        write!(
            reader.get_mut(),
            "+FULLRESYNC {} 0\r\n${}\r\n",
            "1".repeat(40),
            snapshot.len()
        )
        .unwrap();
        reader.get_mut().write_all(&snapshot).unwrap();
        sent.send(()).unwrap();
        let ack = request(&mut reader);
        assert_eq!(ack, [b"REPLCONF".to_vec(), b"ACK".to_vec(), b"0".to_vec()]);
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    (address, received, finish, worker)
}

fn full_sync_keeps_metadata_reachable(active: bool) {
    let source = Memory::new(4);
    Engine::put(&source, b"incoming", b"committed", None).unwrap();
    let snapshot = Engine::command_scope(&source, |read| {
        Ok((Vec::new(), crate::rdb::snapshot(read)?))
    })
    .unwrap();
    let (address, sent, finish, upstream) = upstream(snapshot);
    let (entered, entering) = mpsc::channel();
    let db = Arc::new(SnapshotSignal {
        store: Memory::new(4),
        entered,
    });
    let shared = Arc::new(Waiters::default());
    shared.follower.state.lock().unwrap().upstream = Some(address);
    shared.follower.active.store(true, Ordering::Release);
    if active {
        shared.primary.enable(&*db).unwrap();
    }
    let history = shared.primary.lock_if_active();
    let mut receiver = None;
    let mut metadata = None;
    let observed = Engine::command_scope(&db.store, |_| {
        let incoming = db.clone();
        let waiters = shared.clone();
        receiver = Some(thread::spawn(move || {
            receive(&*incoming, &waiters, address, 0, 0)
        }));
        sent.recv_timeout(Duration::from_secs(2)).unwrap();
        if active {
            // The wire snapshot has arrived, but the receiver cannot install
            // while this owner retains history. Give its lock attempt a turn.
            assert!(entering.recv_timeout(Duration::from_millis(100)).is_err());
        } else {
            // This signal is inside the real RDB install, immediately before
            // acquiring the native store that this command scope owns.
            entering.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        let (send, result) = mpsc::channel();
        let view_db = db.clone();
        let view_waiters = shared.clone();
        metadata = Some(thread::spawn(move || {
            let mut role = Vec::new();
            assert!(
                view_waiters
                    .follower
                    .command(Args::from_spans(b"ROLE", &[(0, 4)]), &mut role)
            );
            let mut info = Vec::new();
            crate::session::info::run(
                &*view_db,
                &view_waiters,
                Args::from_spans(b"INFOreplication", &[(0, 4), (4, 15)]),
                RespVersion::Resp2,
                &mut info,
            )
            .unwrap();
            send.send((role, info)).unwrap();
        }));
        // Always release native storage and history on timeout before joining
        // workers; the old lock order must fail, never hang the test runner.
        Ok((Vec::new(), result.recv_timeout(Duration::from_secs(2))))
    })
    .unwrap();
    drop(history);
    if active {
        entering.recv_timeout(Duration::from_secs(2)).unwrap();
    }
    finish.send(()).unwrap();
    upstream.join().unwrap();
    assert!(receiver.unwrap().join().unwrap().is_err());
    metadata.unwrap().join().unwrap();
    let (role, info) = observed.expect("role metadata waited for incoming storage or history");
    assert!(role.ends_with(b":-1\r\n"));
    assert!(String::from_utf8(info).unwrap().contains("role:slave\r\n"));
    assert_eq!(
        Engine::get(&db.store, b"incoming", |row| row.map(<[u8]>::to_vec)).unwrap(),
        Some(b"committed".to_vec())
    );
    assert_eq!(shared.follower.role_view().offset(), 0);
}

#[test]
fn full_sync_does_not_hold_metadata_while_waiting_for_active_history() {
    full_sync_keeps_metadata_reachable(true);
}

#[test]
fn full_sync_does_not_hold_metadata_while_waiting_for_storage_without_history() {
    full_sync_keeps_metadata_reachable(false);
}

#[test]
fn configure_keeps_the_previous_metadata_visible_until_storage_role_changes() {
    let follower = Arc::new(Follower::default());
    let address = ([127, 0, 0, 1], 1).into();
    {
        let mut state = follower.state.lock().unwrap();
        state.upstream = Some(address);
        state.connected = true;
        state.offset = 73;
    }
    follower.active.store(true, Ordering::Release);
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Mutex::new(released);
    assert!(
        follower
            .set_role
            .set(Box::new(move |replica| {
                assert!(!replica);
                entered.send(()).unwrap();
                released
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap();
            }))
            .is_ok()
    );
    let configuring = follower.clone();
    let worker = thread::spawn(move || configuring.configure(None));
    entering.recv_timeout(Duration::from_secs(2)).unwrap();
    let view = follower.clone();
    let (send, result) = mpsc::channel();
    let reader = thread::spawn(move || send.send(view.role_view()).unwrap());
    let previous = result.recv_timeout(Duration::from_secs(2));
    release.send(()).unwrap();
    worker.join().unwrap().unwrap();
    reader.join().unwrap();
    let previous = previous.expect("role metadata waited for expiry role transition");
    assert_eq!(previous.upstream(), Some(address));
    assert_eq!(previous.offset(), 73);
    assert!(previous.connected);
    assert_eq!(follower.role_view().upstream(), None);
    assert!(!follower.active());
}

fn admitted_write_role_order(verb: &'static [u8], transaction: bool) -> Vec<&'static str> {
    use crate::{client::pause::Admission, transaction::test_support};

    let db = Arc::new(Memory::new(1));
    let shared = Arc::new(Waiters::default());
    let order = Arc::new(Mutex::new(Vec::new()));
    assert!(shared.follower.start.set(Box::new(|_, _| Ok(()))).is_ok());
    let role_db = db.clone();
    let role_order = order.clone();
    assert!(
        shared
            .follower
            .set_role
            .set(Box::new(move |replica| {
                Engine::set_replica_mode(&*role_db, replica);
                if replica {
                    role_order.lock().unwrap().push("role");
                }
            }))
            .is_ok()
    );

    let writer = test_support::session(&shared);
    let writing = Args::from_spans(b"SETkeyvalue", &[(0, 3), (3, 6), (6, 11)]);
    let activity =
        shared
            .clients
            .admit_command(&writer.record, writer.pause_barrier(writing), || {
                writer.pause_classification(writing)
            });
    assert!(matches!(activity, Admission::Active { .. }));
    assert!(!shared.follower.active());

    let role_db = db.clone();
    let role_waiters = shared.clone();
    let (completed, completion) = mpsc::channel();
    let role_worker = thread::spawn(move || {
        let mut session = test_support::session(&role_waiters);
        if transaction {
            let mut queued = Vec::new();
            test_support::command(
                &*role_db,
                &mut session,
                &role_waiters,
                &[b"MULTI"],
                &mut queued,
            )
            .unwrap();
            assert_eq!(queued, b"+OK\r\n");
            queued.clear();
            test_support::command(
                &*role_db,
                &mut session,
                &role_waiters,
                &[verb, b"127.0.0.1", b"1"],
                &mut queued,
            )
            .unwrap();
            assert_eq!(queued, b"+QUEUED\r\n");
        }
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        let role_words = [verb, b"127.0.0.1".as_slice(), b"1".as_slice()];
        let exec_words = [b"EXEC".as_slice()];
        let words = if transaction {
            &exec_words[..]
        } else {
            &role_words[..]
        };
        for word in words {
            let start = bytes.len();
            bytes.extend_from_slice(word);
            spans.push((start, bytes.len()));
        }
        let args = Args::from_spans(&bytes, &spans);
        let record = session.record.clone();
        let _admission =
            role_waiters
                .clients
                .admit_command(&record, session.pause_barrier(args), || {
                    session.pause_classification(args)
                });
        assert!(matches!(
            _admission,
            Admission::Active { .. } | Admission::Exclusive { .. }
        ));
        let mut reply = Vec::new();
        if transaction {
            test_support::command(
                &*role_db,
                &mut session,
                &role_waiters,
                &[b"EXEC"],
                &mut reply,
            )
            .unwrap();
        } else {
            assert!(role_waiters.follower.command(args, &mut reply));
        }
        completed.send(reply).unwrap();
    });

    // Wait for an actual closed admission boundary, or for the old code to
    // finish the role command while this admitted writer still owns activity.
    // Neither branch uses elapsed time as evidence of the ordering.
    let until = Instant::now() + Duration::from_secs(5);
    let early = loop {
        match completion.try_recv() {
            Ok(reply) => break Some(Ok(reply)),
            Err(mpsc::TryRecvError::Disconnected) => break Some(Err(())),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if shared.clients.pause_active() || Instant::now() >= until {
            break None;
        }
        thread::yield_now();
    };
    let boundary_observed = early.is_some() || shared.clients.pause_active();
    let write = Engine::put(
        &*db,
        b"key",
        &nazo_state::native::encode_string(b"value"),
        None,
    );
    order.lock().unwrap().push("write");
    drop(activity);
    let reply = early.unwrap_or_else(|| {
        completion
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| ())
    });
    role_worker.join().unwrap();
    write.unwrap();
    let role = shared.follower.role_view();
    shared.follower.configure(None).unwrap();
    assert!(
        boundary_observed,
        "role worker never reached admission or completion"
    );
    assert_eq!(
        reply.unwrap(),
        if transaction {
            b"*1\r\n+OK\r\n".as_slice()
        } else {
            b"+OK\r\n"
        },
    );
    assert_eq!(role.upstream(), Some(([127, 0, 0, 1], 1).into()));
    order.lock().unwrap().clone()
}

#[test]
fn direct_role_changes_wait_for_an_admitted_write_to_publish() {
    let orders =
        [b"REPLICAOF".as_slice(), b"SLAVEOF"].map(|verb| admitted_write_role_order(verb, false));
    assert!(
        orders.iter().all(|order| order == &["write", "role"]),
        "role publication overtook an admitted native write: {orders:?}"
    );
}

#[test]
fn exec_role_changes_wait_for_an_admitted_write_to_publish() {
    let orders =
        [b"REPLICAOF".as_slice(), b"SLAVEOF"].map(|verb| admitted_write_role_order(verb, true));
    assert!(
        orders.iter().all(|order| order == &["write", "role"]),
        "EXEC role publication overtook an admitted native write: {orders:?}"
    );
}

#[test]
fn ordinary_reads_keep_nonexclusive_replication_admission() {
    let session = Session::default();
    for args in [
        Args::from_spans(b"GETkey", &[(0, 3), (3, 6)]),
        Args::from_spans(b"INFOreplication", &[(0, 4), (4, 15)]),
    ] {
        assert!(matches!(
            session.pause_barrier(args),
            crate::client::pause::Barrier::None
        ));
    }
}

#[cfg(feature = "search")]
#[test]
fn catalog_replay_requires_internal_names_and_replay_context() {
    fn rewrite(verb: &[u8]) -> Option<Vec<u8>> {
        replay_search(Args::Borrowed(&[verb, b"idx"]))
    }
    assert_eq!(rewrite(b"_FT.CREATE"), None);
    {
        let _guard = crate::replay::Replay::enter();
        for verb in [
            "CREATE",
            "_CREATEIFNX",
            "ALTER",
            "_ALTERIFNX",
            "ALIASADD",
            "_ALIASADDIFNX",
            "ALIASDEL",
            "_ALIASDELIFX",
            "ALIASUPDATE",
            "SYNUPDATE",
            "DICTADD",
            "DICTDEL",
            "DROPINDEX",
            "DROP",
            "_DROPINDEXIFX",
            "_DROPIFX",
        ] {
            let public = format!("Ft.{}", verb.to_ascii_lowercase());
            assert_eq!(rewrite(public.as_bytes()), None);
            let internal = format!("_{public}");
            let len = public.len();
            let expected = format!("*2\r\n${len}\r\n{public}\r\n$3\r\nidx\r\n");
            assert_eq!(rewrite(internal.as_bytes()).unwrap(), expected.as_bytes());
            if let Some(out) = crate::replication::effects::catalog_replay_name(public.as_bytes()) {
                assert!(rewrite(out).is_some());
            }
        }
        for other in [
            b"_FT.SEARCH".as_slice(),
            b"_FT._LOCAL",
            b"__FT.CREATE",
            b"_FT.CREATE\0",
        ] {
            assert_eq!(rewrite(other), None);
        }
    }
    assert_eq!(rewrite(b"_FT.CREATE"), None);
}
