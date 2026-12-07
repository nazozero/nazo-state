
#[cfg(test)]
mod receive_experiment {
    use super::*;

    fn put(key: &[u8], value: &[u8]) -> Vec<u8> {
        let mut wire = b"*3\r\n".to_vec();
        for part in [b"SET".as_slice(), key, value] {
            write!(wire, "${}\r\n", part.len()).unwrap();
            wire.extend_from_slice(part);
            wire.extend_from_slice(b"\r\n");
        }
        wire
    }

    fn queued(socket: &TcpStream) -> usize {
        let mut queued: libc::c_int = 0;
        assert_eq!(unsafe { libc::ioctl(socket.as_raw_fd(), libc::FIONREAD, &mut queued) }, 0);
        queued as usize
    }

    fn feed(peer: &mut TcpStream, conn: &mut Connection, db: &Memory, bytes: &[u8]) -> usize {
        peer.write_all(bytes).unwrap();
        let start = Instant::now();
        while queued(&conn.socket) < bytes.len() {
            assert!(start.elapsed() < Duration::from_secs(5), "loopback input did not arrive");
            std::thread::yield_now();
        }
        let mut turns = 0;
        while queued(&conn.socket) != 0 || conn.ready_work() {
            turns += 1;
            assert!(turns <= 100);
            assert!(conn.step(db, libc::POLLIN).unwrap());
        }
        turns
    }

    #[test]
    fn known_bulk_and_following_frame() {
        for capacity in [64 * 1024, 512 * 1024, 1024 * 1024, 2 * 1024 * 1024] {
            for extra in [0usize, 4096, 24 * 1024] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
                peer.set_nodelay(true).unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut conn = Connection::new(listener.accept().unwrap().0).unwrap();
                let db = Memory::new(1);
                // Obtain the starting Vec capacity with a complete, acknowledged SET.
                let warm = vec![7; capacity / 2 + 128];
                for chunk in put(b"warm", &warm).chunks(8192) {
                    feed(&mut peer, &mut conn, &db, chunk);
                }
                let mut ack = [0u8; 5];
                peer.read_exact(&mut ack).unwrap();
                assert_eq!(&ack,b"+OK\r\n");
                assert_eq!(conn.rx.capacity(), capacity);
                let value = (0..capacity-128).map(|i| (i%251) as u8).collect::<Vec<_>>();
                let first = put(b"a", &value);
                let cut = capacity - RECEIVE;
                let other = vec![0xab; extra];
                let next = if extra == 0 { vec![] } else { put(b"b", &other) };
                for chunk in first[..cut].chunks(8192) {
                    feed(&mut peer, &mut conn, &db, chunk);
                }
                assert_eq!(conn.rx.len(),cut);
                let capacity_at_cut = conn.rx.capacity();
                let turns = feed(&mut peer, &mut conn, &db, &[&first[cut..], next.as_slice()].concat());
                db.get(b"a", |v| assert_eq!(v,Some(value.as_slice()))).unwrap();
                if extra != 0 {
                    db.get(b"b", |v| assert_eq!(v,Some(other.as_slice()))).unwrap();
                }
                let mut ack = vec![0;5 * (1 + usize::from(extra != 0))];
                peer.read_exact(&mut ack).unwrap();
                assert_eq!(ack, b"+OK\r\n".repeat(1+usize::from(extra!=0)));
                println!("RX,{capacity},{extra},{capacity_at_cut},{turns},{}", conn.rx.capacity());
            }
        }
    }
}
