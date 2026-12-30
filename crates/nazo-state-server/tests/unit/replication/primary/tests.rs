//! Drive the real downstream launcher and attach path through each exit.
use super::*;
use crate::engine::Memory;
use std::{
    cell::Cell,
    io::{BufRead, BufReader},
    net::TcpListener,
    sync::{Weak, mpsc},
    time::Instant,
};

thread_local! {
    static REJECT_NEXT: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn reject_if_armed() -> io::Result<()> {
    if REJECT_NEXT.replace(false) {
        Err(io::Error::other(
            "injected downstream worker spawn rejection",
        ))
    } else {
        Ok(())
    }
}

fn rejecting<R>(run: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REJECT_NEXT.set(false);
        }
    }
    assert!(!REJECT_NEXT.replace(true));
    let _reset = Reset;
    run()
}

fn peer(record: Arc<crate::client::Record>) -> Arc<Peer> {
    Arc::new(Peer {
        ip: b"127.0.0.1".to_vec(),
        port: 1,
        client: record,
        online: AtomicBool::new(true),
        feedback: Mutex::new(Feedback {
            ack: Some(73),
            last_ack: Instant::now(),
        }),
    })
}

fn registered(primary: &Primary, token: u64) -> Arc<Peer> {
    let peer = peer(crate::client::Record::new(token as i64));
    assert!(
        primary
            .replicas
            .lock()
            .unwrap()
            .insert(token, peer.clone())
            .is_none()
    );
    peer
}

fn assert_released(
    primary: Arc<Primary>,
    weak_peer: Weak<Peer>,
    record: Arc<crate::client::Record>,
) {
    assert_eq!(primary.workers.load(Ordering::Relaxed), 0);
    let unregistered = primary.replicas.lock().unwrap().is_empty();
    let observed = (
        unregistered,
        primary.acked(73),
        weak_peer.upgrade().is_none(),
        record.closed.load(Ordering::Acquire),
    );
    // The original launcher leaks only its registration on unwind. Clean that
    // registration before asserting, so its negative result leaks no fixture.
    primary.disconnect_replicas();
    let weak_primary = Arc::downgrade(&primary);
    let weak_record = Arc::downgrade(&record);
    drop(primary);
    drop(record);
    assert!(
        weak_primary.upgrade().is_none(),
        "worker retained its primary"
    );
    assert!(
        weak_record.upgrade().is_none(),
        "worker retained its client"
    );
    assert_eq!(
        observed,
        (true, 0, true, true),
        "retired peer remains registered, acknowledged or open"
    );
}

#[test]
fn normal_worker_exit_releases_registration_ack_and_client() {
    let primary = Arc::new(Primary::default());
    let feedback = registered(&primary, 1);
    let weak_peer = Arc::downgrade(&feedback);
    let record = feedback.client.clone();
    let (started, ready) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    let worker = spawn_peer(&primary, 1, move || {
        let _feedback = feedback;
        started.send(()).unwrap();
        let _ = released.recv();
    })
    .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let while_live = primary.acked(73);
    release.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(while_live, 1);
    assert_released(primary, weak_peer, record);
}

#[test]
fn spawn_failure_releases_registration_ack_and_client() {
    let primary = Arc::new(Primary::default());
    let feedback = registered(&primary, 1);
    let weak_peer = Arc::downgrade(&feedback);
    let record = feedback.client.clone();
    let ran = Arc::new(AtomicBool::new(false));
    let child = ran.clone();
    let result = rejecting(|| {
        spawn_peer(&primary, 1, move || {
            let _feedback = feedback;
            child.store(true, Ordering::Release);
        })
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Other);
    assert!(!ran.load(Ordering::Acquire));
    assert_released(primary, weak_peer, record);
}

#[test]
fn worker_unwind_releases_registration_ack_and_client() {
    let primary = Arc::new(Primary::default());
    let feedback = registered(&primary, 1);
    let weak_peer = Arc::downgrade(&feedback);
    let record = feedback.client.clone();
    assert_eq!(primary.acked(73), 1);
    let worker = spawn_peer(&primary, 1, move || {
        let _feedback = feedback;
        panic!("downstream worker unwind oracle");
    })
    .unwrap();
    assert!(worker.join().is_err());
    assert_released(primary, weak_peer, record);
}

fn sockets() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let remote =
        TcpStream::connect_timeout(&listener.local_addr().unwrap(), Duration::from_secs(3))
            .unwrap();
    remote
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let (local, _) = listener.accept().unwrap();
    #[cfg(feature = "tls")]
    let local = TcpStream::accept(local).unwrap();
    (local, remote)
}

fn full_attach(
    primary: &Arc<Primary>,
    db: &impl Engine,
    socket: &TcpStream,
    rdb_only: bool,
    record: Arc<crate::client::Record>,
) -> io::Result<()> {
    primary.attach(
        db,
        socket,
        1,
        Args::from_spans(b"PSYNC?-1", &[(0, 5), (5, 6), (6, 8)]),
        Options {
            rdb_only,
            ..Default::default()
        },
        None,
        record,
    )
}

fn await_closed(record: &crate::client::Record) {
    let until = Instant::now() + Duration::from_secs(5);
    while !record.closed.load(Ordering::Acquire) && Instant::now() < until {
        thread::park_timeout(Duration::from_millis(1));
    }
    assert!(
        record.closed.load(Ordering::Acquire),
        "worker did not release its client"
    );
}

// Insert a host publication after attach's preflight, before the snapshot
// acquires storage. The existing key observer sees the real publication.
struct LateWrite {
    store: Memory,
    key: &'static [u8],
}
impl Engine for LateWrite {
    const ATOMIC_COMMANDS: bool = true;

    fn command_scope<R>(
        &self,
        run: impl FnOnce(&dyn nazo_state::TransactionRead) -> io::Result<crate::engine::ScopeEdits<R>>,
    ) -> io::Result<R> {
        Engine::put(&self.store, self.key, b"[[],[],[],1]", None)?;
        Engine::command_scope(&self.store, run)
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&self.store, key, read)
    }
    crate::test_engine::forward_mutations_and_reads!(store);
}

#[test]
fn full_sync_publishes_late_writes_even_if_the_snapshot_codec_fails() {
    for codec_error in [false, true] {
        let primary = Arc::new(Primary::default());
        let db = LateWrite {
            store: Memory::new(1),
            key: b"late",
        };
        if codec_error {
            // Service-private metadata cannot be emitted as a logical key.
            Engine::put(&db.store, b"\xffprivate", b"opaque", None).unwrap();
        }
        primary.enable(&db.store).unwrap();
        let (id, before) = primary.failover_cursor(&db.store);
        drop(registered(&primary, 99));
        let (local, mut remote) = sockets();
        let record = crate::client::Record::new(100);
        let result = full_attach(&primary, &db, &local, true, record);
        let history = primary.state.lock().unwrap();
        assert_eq!(history.id, id);
        assert!(history.offset > before);
        assert_eq!(primary.offset(), history.offset);
        assert_eq!(primary.acked(73), 1);
        if codec_error {
            assert_eq!(
                result.unwrap_err().to_string(),
                "unsupported service metadata in replication snapshot"
            );
        } else {
            result.unwrap();
            let mut initial = Vec::new();
            remote.read_to_end(&mut initial).unwrap();
            assert!(
                initial.starts_with(format!("+FULLRESYNC {id} {}\r\n", history.offset).as_bytes())
            );
        }
    }
}

#[test]
fn full_sync_invalidates_old_history_on_an_unrepresentable_late_write() {
    let primary = Arc::new(Primary::default());
    let db = LateWrite {
        store: Memory::new(1),
        key: nazo_state::native::catalog::SEARCH,
    };
    primary.enable(&db.store).unwrap();
    Engine::put(&db.store, b"seed", b"accepted", None).unwrap();
    let (id, before) = primary.failover_cursor(&db.store);
    assert!(before > 0);
    drop(registered(&primary, 99));
    let (local, _remote) = sockets();
    let record = crate::client::Record::new(100);
    let error = full_attach(&primary, &db, &local, true, record).unwrap_err();
    assert_eq!(error.to_string(), "unjournaled Search catalog publication");
    let history = primary.state.lock().unwrap();
    assert_ne!(history.id, id);
    assert_eq!(primary.identity(), history.id);
    assert_eq!((history.offset, primary.offset()), (0, 0));
    assert!(history.backlog.is_empty());
    assert_eq!(primary.acked(73), 0);
}

#[test]
fn attach_counts_one_shot_and_draining_workers_until_they_exit() {
    let primary = Arc::new(Primary::default());
    let db = Memory::new(1);
    // Model all but the last occupied slot without starting 63 OS threads.
    primary
        .workers
        .store(MAX_REPLICA_WORKERS - 1, Ordering::Relaxed);
    let (release, wait) = mpsc::channel();
    let worker = spawn_peer(&primary, 1, move || {
        let _ = wait.recv();
    })
    .unwrap();
    primary.disconnect_replicas();
    let (local, mut remote) = sockets();
    let record = crate::client::Record::new(100);
    for rdb_only in [false, true] {
        let error = full_attach(&primary, &db, &local, rdb_only, record.clone()).unwrap_err();
        assert_eq!(error.to_string(), "replica connection limit exceeded");
        assert!(primary.replicas.lock().unwrap().is_empty());
        assert!(!record.closed.load(Ordering::Acquire));
    }
    release.send(()).unwrap();
    worker.join().unwrap();
    assert_eq!(
        primary.workers.load(Ordering::Relaxed),
        MAX_REPLICA_WORKERS - 1
    );
    full_attach(&primary, &db, &local, true, record.clone()).unwrap();
    let mut initial = Vec::new();
    remote.read_to_end(&mut initial).unwrap();
    await_closed(&record);
    assert!(initial.starts_with(b"+FULLRESYNC "));
    assert!(initial.windows(9).any(|bytes| bytes == b"REDIS0017"));
    assert!(primary.replicas.lock().unwrap().is_empty());
    assert_eq!(primary.acked(0), 0);
}

#[test]
fn partial_rdb_only_stays_registered_until_its_transport_exits() {
    let primary = Arc::new(Primary::default());
    let db = Memory::new(1);
    primary.enable(&db).unwrap();
    let (id, offset) = primary.failover_cursor(&db);
    let requested = (offset + 1).to_string();
    let mut request = Vec::new();
    wire(
        &mut request,
        &[b"PSYNC", id.as_bytes(), requested.as_bytes()],
    );
    let mut decoder = resp::Decoder::default();
    decoder.parse(&request).unwrap().unwrap();
    let (local, remote) = sockets();
    let record = crate::client::Record::new(101);
    primary
        .attach(
            &db,
            &local,
            1,
            decoder.command(&request),
            Options {
                rdb_only: true,
                ..Default::default()
            },
            None,
            record.clone(),
        )
        .unwrap();
    let mut remote = BufReader::new(remote);
    let mut header = String::new();
    remote.read_line(&mut header).unwrap();
    let live = primary.replicas.lock().unwrap().len();
    drop(remote);
    await_closed(&record);
    assert_eq!(header, "+CONTINUE\r\n");
    assert_eq!(live, 1);
    assert!(primary.replicas.lock().unwrap().is_empty());
}
