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
    db: &Memory,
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

#[test]
fn attach_keeps_64_peer_limit_and_full_rdb_only_is_unregistered() {
    let primary = Arc::new(Primary::default());
    let db = Memory::new(1);
    for token in 0..64 {
        drop(registered(&primary, token));
    }
    let (local, mut remote) = sockets();
    let record = crate::client::Record::new(100);
    for rdb_only in [false, true] {
        let error = full_attach(&primary, &db, &local, rdb_only, record.clone()).unwrap_err();
        assert_eq!(error.to_string(), "replica connection limit exceeded");
        assert_eq!(primary.replicas.lock().unwrap().len(), 64);
        assert!(!record.closed.load(Ordering::Acquire));
    }
    primary.disconnect_replicas();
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
