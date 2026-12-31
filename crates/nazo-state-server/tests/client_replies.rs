use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::time::{Duration, Instant};

fn wait_until_blocked(client: &mut nazo_state_server::EmbeddedConnection<'_, '_>, id: &[u8]) {
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        let list = client.command(&[b"CLIENT", b"LIST", b"ID", id]).unwrap();
        if list.windows(8).any(|field| field == b"flags=b ") {
            return;
        }
        assert!(
            Instant::now() < until,
            "client never entered a blocked state"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn embedded_pause_releases_postponed_writes_and_rejects_forced_unblock() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut control = runtime.connect(RespVersion::Resp3);
    assert_eq!(
        control
            .command(&[b"CLIENT", b"PAUSE", b"1000", b"WRITE"])
            .unwrap(),
        b"+OK\r\n"
    );
    std::thread::scope(|scope| {
        let (id_sent, id_received) = std::sync::mpsc::channel();
        let runtime = &runtime;
        let writer = scope.spawn(move || {
            let mut client = runtime.connect(RespVersion::Resp2);
            let id = client.command(&[b"CLIENT", b"ID"]).unwrap();
            id_sent.send(id[1..id.len() - 2].to_vec()).unwrap();
            client.command(&[b"SET", b"paused", b"written"]).unwrap()
        });
        let id = id_received.recv().unwrap();
        wait_until_blocked(&mut control, &id);
        assert_eq!(control.command(&[b"GET", b"paused"]).unwrap(), b"_\r\n");
        assert_eq!(
            control.command(&[b"CLIENT", b"UNBLOCK", &id]).unwrap(),
            b":0\r\n"
        );
        assert_eq!(
            control.command(&[b"CLIENT", b"UNPAUSE"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(writer.join().unwrap(), b"+OK\r\n");
    });
    assert_eq!(
        control.command(&[b"GET", b"paused"]).unwrap(),
        b"$7\r\nwritten\r\n"
    );
}

#[test]
fn embedded_pause_does_not_wait_for_a_dormant_blocked_command() {
    for (version, expected) in [
        (RespVersion::Resp2, b"*-1\r\n".as_slice()),
        (RespVersion::Resp3, b"_\r\n"),
    ] {
        let store = ByteStore::new(2);
        let runtime = EmbeddedCommands::memory(&store);
        let mut control = runtime.connect(RespVersion::Resp2);
        std::thread::scope(|scope| {
            let (id_sent, id_received) = std::sync::mpsc::channel();
            let runtime = &runtime;
            let reader = scope.spawn(move || {
                let mut client = runtime.connect(version);
                let id = client.command(&[b"CLIENT", b"ID"]).unwrap();
                id_sent.send(id[1..id.len() - 2].to_vec()).unwrap();
                client.command(&[b"BLPOP", b"waiting", b"2"]).unwrap()
            });
            let id = id_received.recv().unwrap();
            wait_until_blocked(&mut control, &id);
            let at = Instant::now();
            assert_eq!(
                control
                    .command(&[b"CLIENT", b"PAUSE", b"1000", b"WRITE"])
                    .unwrap(),
                b"+OK\r\n"
            );
            assert!(
                at.elapsed() < Duration::from_secs(1),
                "pause waited for the blocking command's two-second timeout"
            );
            assert_eq!(
                control
                    .command(&[b"CLIENT", b"UNBLOCK", &id, b"TIMEOUT"])
                    .unwrap(),
                b":1\r\n"
            );
            assert_eq!(reader.join().unwrap(), expected);
            assert_eq!(
                control.command(&[b"CLIENT", b"UNPAUSE"]).unwrap(),
                b"+OK\r\n"
            );
        });
    }
}

#[test]
fn embedded_reply_state_keeps_pushes_and_advances_skip_after_exec() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp3);
    let mut peer = runtime.connect(RespVersion::Resp2);
    assert!(
        client
            .command(&[b"CLIENT", b"REPLY", b"OFF"])
            .unwrap()
            .is_empty()
    );
    assert!(
        client
            .command(&[b"SET", b"key", b"value"])
            .unwrap()
            .is_empty()
    );
    assert_eq!(peer.command(&[b"GET", b"key"]).unwrap(), b"$5\r\nvalue\r\n");
    assert!(
        client
            .command(&[b"SUBSCRIBE", b"channel"])
            .unwrap()
            .starts_with(b">3\r\n")
    );
    assert_eq!(
        peer.command(&[b"PUBLISH", b"channel", b"message"]).unwrap(),
        b":1\r\n"
    );
    assert!(client.drain_pushes().unwrap().starts_with(b">3\r\n"));
    assert_eq!(client.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for request in [
        &[b"CLIENT".as_slice(), b"REPLY", b"SKIP"][..],
        &[b"PING".as_slice()][..],
        &[b"PING".as_slice()][..],
    ] {
        assert_eq!(client.command(request).unwrap(), b"+QUEUED\r\n");
    }
    // Redis retains the EXEC array length even when CLIENT REPLY itself emits
    // no element, and applies SKIP to the next top-level command.
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"*3\r\n+PONG\r\n+PONG\r\n"
    );
    assert!(client.command(&[b"PING"]).unwrap().is_empty());
    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert!(
        client
            .command(&[b"CLIENT", b"REPLY", b"SKIP"])
            .unwrap()
            .is_empty()
    );
    assert!(
        client
            .command(&[b"BLPOP", b"missing", b"0.001"])
            .unwrap()
            .is_empty()
    );
    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
}

#[test]
fn deferred_replies_keep_their_position_and_protocol_across_hello() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let list: &[&[u8]] = &[b"MODULE", b"LIST"];
    let before = client.command(list).unwrap();
    client.command(&[b"MULTI"]).unwrap();
    client.command(list).unwrap();
    client.command(&[b"HELLO", b"3"]).unwrap();
    client.command(list).unwrap();
    client.command(&[b"PING"]).unwrap();
    let reply = client.command(&[b"EXEC"]).unwrap();
    let after = client.command(list).unwrap();
    assert!(
        reply.starts_with(&[b"*4\r\n".as_slice(), &before, b"%"].concat()),
        "{reply:?}"
    );
    assert!(reply.ends_with(&[after.as_slice(), b"+PONG\r\n"].concat()));

    client.command(&[b"MULTI"]).unwrap();
    client.command(&[b"CLIENT", b"REPLY", b"OFF"]).unwrap();
    client.command(list).unwrap();
    client.command(&[b"CLIENT", b"REPLY", b"ON"]).unwrap();
    client.command(&[b"PING"]).unwrap();
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"*4\r\n+OK\r\n+PONG\r\n"
    );
}

#[test]
fn discarded_or_conflicted_exec_does_not_run_client_kill() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut peer = runtime.connect(RespVersion::Resp2);
    let line = peer.command(&[b"CLIENT", b"ID"]).unwrap();
    let id = &line[1..line.len() - 2];
    let kill = &[b"CLIENT".as_slice(), b"KILL", b"ID", id];
    for discard in [true, false] {
        client.command(&[b"WATCH", b"k"]).unwrap();
        client.command(&[b"MULTI"]).unwrap();
        assert_eq!(client.command(kill).unwrap(), b"+QUEUED\r\n");
        if discard {
            assert_eq!(client.command(&[b"DISCARD"]).unwrap(), b"+OK\r\n");
        } else {
            peer.command(&[b"SET", b"k", b"value"]).unwrap();
            assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*-1\r\n");
        }
        assert_eq!(peer.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    }
    assert_eq!(client.command(kill).unwrap(), b":1\r\n");
}
