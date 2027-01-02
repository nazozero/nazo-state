use super::*;

impl Connection {
    fn step<E: Engine>(&mut self, db: &E, events: i16) -> io::Result<bool> {
        let mut turn = TurnState {
            membarrier: client::pause::membarrier_enabled(),
            ..TurnState::default()
        };
        self.step_with_session(
            db,
            events,
            &mut session::Delivery::new(&session::Waiters::default()),
            0,
            &mut turn,
            #[cfg(all(target_os = "linux", feature = "io-uring", feature = "replication"))]
            None,
        )
    }
}

#[test]
fn owned_prefix_yields_once_and_flushes_before_waiting_for_input() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut connection = Connection::<TcpStream>::new(listener.accept().unwrap().0).unwrap();
    let db = Memory::new(8);
    let old = vec![b'x'; 4096];
    db.put(b"k", &old, None).unwrap();
    let get = b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n";
    connection.rx = get.repeat(17);
    connection.rx.extend_from_slice(b"*1\r\n$4\r\nPI");
    connection.buffered = true;

    assert!(connection.step(&db, 0).unwrap());
    assert_eq!(connection.decoder.start, 16 * get.len());
    assert!(connection.coalescing && connection.readiness(true).1);
    db.put(b"k", b"new", None).unwrap();
    assert!(connection.step(&db, 0).unwrap());
    assert!(!connection.coalescing && !connection.readiness(true).1);
    assert!(connection.partial.is_some());

    let mut expected = Vec::new();
    for _ in 0..16 {
        resp::bulk(&mut expected, Some(&old));
    }
    resp::bulk(&mut expected, Some(b"new"));
    let mut bytes = vec![0; expected.len()];
    reader.read_exact(&mut bytes).unwrap();
    assert_eq!(bytes, expected);
}
#[test]
fn receiving_compacts_a_consumed_prefix_while_a_large_frame_is_pending() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let mut connection = Connection::<TcpStream>::new(listener.accept().unwrap().0).unwrap();
    connection.rx.resize(1024 * 1024, 0);
    connection.decoder.consumed(connection.rx.len());
    let prefix = b"*1\r\n$8388608\r\nhello";
    connection.rx.extend_from_slice(prefix);
    assert!(connection.decoder.parse(&connection.rx).unwrap().is_none());
    connection.receive().unwrap();
    assert_eq!(connection.rx, prefix);
    assert!(connection.decoder.parse(&connection.rx).unwrap().is_none());
}

#[test]
fn empty_lines_yield_after_each_command_budget() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let (stream, _) = listener.accept().unwrap();
    let mut connection = Connection::<TcpStream>::new(stream).unwrap();
    let db = Memory::new(8);
    connection.rx = b"\r\n".repeat(COMMAND_BUDGET * 2 + 1);
    connection
        .rx
        .extend_from_slice(b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n");
    connection.buffered = true;
    for turns in 1..=2 {
        assert!(connection.step(&db, 0).unwrap());
        assert_eq!(connection.decoder.start, turns * COMMAND_BUDGET * 2);
        assert!(connection.readiness(true).1);
        assert!(!db.get(b"k", |v| v.is_some()).unwrap());
    }
    assert!(connection.step(&db, 0).unwrap());
    let mut response = [0; 5];
    peer.read_exact(&mut response).unwrap();
    assert_eq!(&response, b"+OK\r\n");
    assert_eq!(
        db.get(b"k", |v| v.map(<[u8]>::to_vec)).unwrap(),
        Some(b"v".to_vec())
    );
    assert!(!connection.readiness(true).1);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn connection_layout() {
    assert_eq!(
        (
            size_of::<super::Connection>(),
            std::mem::align_of::<super::Connection>()
        ),
        (448, 8)
    );
    assert_eq!(
        (
            size_of::<super::TurnState>(),
            std::mem::align_of::<super::TurnState>()
        ),
        (40, 8)
    );
}

#[test]
fn wal_wait_suppresses_replies_and_disarms_spurious_readiness() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let mut conn = Connection::<TcpStream>::new(listener.accept().unwrap().0).unwrap();
    conn.tx.extend_from_slice(b"+OK\r\n");
    conn.buffered = true;
    conn.wal_wait = WalWait::Pending;
    assert_eq!(conn.interests(), native_io::READ);
    assert!(!conn.readiness(true).1);
    conn.wal_wait = WalWait::Parked;
    assert_eq!(conn.interests(), 0);
    assert!(!conn.readiness(true).1);
    conn.wal_wait = WalWait::Idle;
    assert_eq!(conn.interests(), native_io::WRITE);
    conn.tx.clear();
    assert!(conn.readiness(true).1);
}

#[test]
fn idle_buffer_reclamation_respects_activity_partial_frame_and_inflight_send() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let mut conn = Connection::<TcpStream>::new(listener.accept().unwrap().0).unwrap();

    // Active connection with empty oversized buffers must NOT be reclaimed.
    conn.rx.reserve(IDLE_RETAIN_BUFFER * 2);
    conn.tx.reserve(IDLE_RETAIN_BUFFER * 2);
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS - 1);
    assert!(conn.rx.capacity() > IDLE_RETAIN_BUFFER);
    assert!(conn.tx.capacity() > IDLE_RETAIN_BUFFER);

    // Partial frame in rx must NOT be reclaimed even when idle_ms >= IDLE_RECLAIM_MS.
    conn.rx.extend_from_slice(b"*1\r\n$4\r\nPI");
    conn.partial = Some(Instant::now());
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS * 2);
    assert!(conn.rx.capacity() > IDLE_RETAIN_BUFFER);
    assert!(conn.tx.capacity() > IDLE_RETAIN_BUFFER);
    conn.rx.clear();
    conn.partial = None;

    // Pending/in-flight tx or coalescing/wal_wait must NOT be reclaimed.
    conn.tx.extend_from_slice(b"+OK\r\n");
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS * 2);
    assert!(conn.tx.capacity() > IDLE_RETAIN_BUFFER);
    conn.tx.clear();
    conn.wal_wait = WalWait::Pending;
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS * 2);
    assert!(conn.rx.capacity() > IDLE_RETAIN_BUFFER);
    conn.wal_wait = WalWait::Idle;
    conn.coalescing = true;
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS * 2);
    assert!(conn.rx.capacity() > IDLE_RETAIN_BUFFER);
    conn.coalescing = false;

    // Truly idle connection with empty buffers IS reclaimed.
    conn.reclaim_idle_buffers(IDLE_RECLAIM_MS);
    assert_eq!(conn.rx.capacity(), 0);
    assert_eq!(conn.tx.capacity(), 0);
}
