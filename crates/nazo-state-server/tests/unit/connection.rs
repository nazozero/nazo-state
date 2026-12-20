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
            &mut session::Delivery::new(
                &nazo_state::pubsub::PubSub::default(),
                &session::Waiters::default(),
            ),
            0,
            &mut turn,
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
    let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
    let db = Memory::new(8);
    let old = vec![b'x'; 4096];
    db.put(b"k", &old, None).unwrap();
    let get = b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n";
    connection.rx = get.repeat(17);
    connection.rx.extend_from_slice(b"*1\r\n$4\r\nPI");
    connection.buffered = true;

    assert!(connection.step(&db, 0).unwrap());
    assert_eq!(connection.decoder.start, 16 * get.len());
    assert!(connection.coalescing && connection.ready_work());
    db.put(b"k", b"new", None).unwrap();
    assert!(connection.step(&db, 0).unwrap());
    assert!(!connection.coalescing && !connection.ready_work());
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
    let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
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
    let mut connection = Connection::new(stream).unwrap();
    let db = Memory::new(8);
    connection.rx = b"\r\n".repeat(COMMAND_BUDGET * 2 + 1);
    connection
        .rx
        .extend_from_slice(b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n");
    connection.buffered = true;
    for turns in 1..=2 {
        assert!(connection.step(&db, 0).unwrap());
        assert_eq!(connection.decoder.start, turns * COMMAND_BUDGET * 2);
        assert!(connection.ready_work());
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
    assert!(!connection.ready_work());
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", feature = "search"))]
#[test]
fn connection_layout() {
    let bytes = if cfg!(feature = "cluster") {
        576
    } else if cfg!(feature = "replication") {
        568
    } else {
        520
    };
    assert_eq!(
        (
            size_of::<super::Connection>(),
            std::mem::align_of::<super::Connection>()
        ),
        (bytes + if cfg!(feature = "tls") { 16 } else { 0 }, 8)
    );
    assert_eq!(
        (
            size_of::<super::TurnState>(),
            std::mem::align_of::<super::TurnState>()
        ),
        (40, 8)
    );
}
