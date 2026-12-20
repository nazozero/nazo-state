use super::receive;

#[test]
fn restore_acknowledgements_survive_rejection_and_disconnect() {
    let mut input = &b"+OK\r\n-ERR first\r\n+OK\r\n-ERR later\r\n"[..];
    let mut acknowledged = Vec::new();
    let result = receive(&mut input, false, true, 4, |i| acknowledged.push(i)).unwrap();
    assert_eq!(acknowledged, [1]);
    assert_eq!(result.replies, 3);
    assert_eq!(result.rejected.as_deref(), Some(b"ERR first".as_slice()));
    assert!(result.read_failed.is_some());
}

#[test]
fn setup_rejection_suppresses_source_deletion() {
    let mut input = &b"-ERR auth\r\n-ERR select\r\n+OK\r\n"[..];
    let result = receive(&mut input, true, true, 1, |_| {
        panic!("unexpected acknowledgement")
    })
    .unwrap();
    assert_eq!(result.replies, 1);
    assert_eq!(result.rejected.as_deref(), Some(b"ERR auth".as_slice()));
    assert!(result.read_failed.is_none());
}

#[test]
fn cached_socket_uses_new_timeout_and_preserves_restore_frames() -> std::io::Result<()> {
    use super::{Cache, Cached, Duration, EntryRef, Instant, Read, Transfer};
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let host = b"127.0.0.1";
    let port = listener.local_addr()?.port().to_string();
    let socket = super::connect(host, port.as_bytes(), Duration::from_secs(3))?;
    let (mut peer, _) = listener.accept()?;
    peer.set_read_timeout(Some(Duration::from_secs(5)))?;
    let cache = Cache::default();
    cache.put(Cached {
        host: host.to_vec(),
        port: port.as_bytes().to_vec(),
        socket,
        database: Some(1),
        used: Instant::now(),
    });
    let mut cached = cache.take(host, port.as_bytes()).unwrap();
    let timeout = Duration::from_secs(1);
    super::configure_timeouts(&cached.socket, timeout)?;
    assert_eq!(cached.socket.read_timeout()?, Some(timeout));
    assert_eq!(cached.socket.write_timeout()?, Some(timeout));

    let row = Transfer {
        key: b"k",
        index: 0,
        entry: EntryRef {
            allocated_bytes: 0,
            no_evict: false,
            access_word: 0,
            access: None,
            value: b"v",
            expires_at: None,
        },
    };
    let mut dump = crate::rdb::object_at(b"v", b"k", false)?;
    dump.extend_from_slice(&17_u16.to_le_bytes());
    dump.extend_from_slice(&crate::rdb::crc64(&dump).to_le_bytes());
    for (cluster, verb) in [(false, "RESTORE"), (true, "RESTORE-ASKING")] {
        for replace in [false, true] {
            super::send_commands(
                &mut cached.socket,
                None,
                None,
                std::slice::from_ref(&row),
                Instant::now(),
                replace,
                cluster,
            )?;
            let mut expected = format!(
                "*{}\r\n${}\r\n{verb}\r\n$1\r\nk\r\n$1\r\n0\r\n${}\r\n",
                if replace { 5 } else { 4 },
                verb.len(),
                dump.len()
            )
            .into_bytes();
            expected.extend_from_slice(&dump);
            expected.extend_from_slice(b"\r\n");
            if replace {
                expected.extend_from_slice(b"$7\r\nREPLACE\r\n");
            }
            let mut received = vec![0; expected.len()];
            peer.read_exact(&mut received)?;
            assert_eq!(received, expected);
        }
    }
    Ok(())
}
