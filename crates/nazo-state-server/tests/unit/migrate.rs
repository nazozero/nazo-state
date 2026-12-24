use super::receive;

#[test]
fn restore_acknowledgements_survive_rejection_and_disconnect() {
    let mut input = &b"+OK\r\n-ERR first\r\n+OK\r\n-ERR later\r\n"[..];
    let mut acknowledged = Vec::new();
    let result = receive(&mut input, false, true, 4, |i| acknowledged.push(i));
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
    });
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
    let mut dump = crate::rdb::object_at(b"v", b"k", false, crate::rdb::ObjectBudget::UNBOUNDED)?;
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

#[test]
fn invalid_acknowledgement_preserves_unconfirmed_source_keys_without_retry() -> std::io::Result<()>
{
    use crate::engine::Memory;
    use std::{io::Write, net::TcpListener, thread};
    for (response, first_deleted) in [
        (b"+QUEUED\r\n+OK\r\n+OK\r\n+OK\r\n".as_slice(), false),
        (b"+OK\r\n+ok\r\n+OK\r\n+OK\r\n", false),
        (b"+OK\r\n+OK\r\n+OK extra\r\n+OK\r\n", false),
        (b"+OK\r\n+OK\r\n+QUEUED\r\n+OK\r\n", false),
        (b"+OK\r\n+OK\r\n+\r\n+OK\r\n", false),
        (b"+OK\r\n+OK\r\n+OK\r\n:1\r\n", true),
    ] {
        let db = Memory::new(2);
        db.put(b"first", b"a", None)?;
        db.put(b"second", b"b", None)?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port().to_string();
        thread::scope(|scope| -> std::io::Result<()> {
            let peer = scope.spawn(|| -> std::io::Result<_> {
                let (mut socket, _) = listener.accept()?;
                socket.write_all(response)?;
                Ok(socket)
            });
            let mut out = Vec::new();
            super::run(
                &db,
                super::Args::Borrowed(&[
                    b"MIGRATE",
                    b"127.0.0.1",
                    port.as_bytes(),
                    b"",
                    b"0",
                    b"200",
                    b"AUTH",
                    b"pass",
                    b"KEYS",
                    b"first",
                    b"second",
                ]),
                &mut out,
            )?;
            let _socket = peer.join().unwrap()?;
            assert!(out.starts_with(b"-IOERR"));
            listener.set_nonblocking(true)?;
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            Ok(())
        })?;
        assert_eq!(
            db.get_owned(b"first").as_deref(),
            (!first_deleted).then_some(b"a".as_slice())
        );
        assert_eq!(db.get_owned(b"second").as_deref(), Some(b"b".as_slice()));
    }
    Ok(())
}

#[test]
fn key_planning_and_execution_skip_credentials_named_keys() {
    use super::Args;
    use crate::engine::Memory;
    let args: &[&[u8]] = &[
        b"MIGRATE",
        b"localhost",
        b"1",
        b"",
        b"0",
        b"1",
        b"AUTH2",
        b"KEYS",
        b"KEYS",
        b"AUTH",
        b"KEYS",
        b"KEYS",
        b"one",
        b"two",
    ];
    let mut command = vec![b"COMMAND".as_slice(), b"GETKEYS"];
    command.extend_from_slice(args);
    assert_eq!(super::keys(Args::Borrowed(&command), 2), [b"one", b"two"]);
    let mut out = Vec::new();
    super::run(&Memory::new(2), Args::Borrowed(args), &mut out).unwrap();
    assert_eq!(out, b"+NOKEY\r\n");
    let incomplete: &[&[u8]] = &[
        b"MIGRATE", b"h", b"1", b"k", b"invalid", b"1", b"AUTH2", b"KEYS",
    ];
    assert_eq!(super::keys(Args::Borrowed(incomplete), 0), [b"k"]);
    out.clear();
    super::run(&Memory::new(2), Args::Borrowed(incomplete), &mut out).unwrap();
    assert_eq!(out, b"-ERR syntax error\r\n");
}
