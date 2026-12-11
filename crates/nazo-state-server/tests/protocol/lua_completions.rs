use super::{Directory, Frame, Limits, RespVersion, Server, decode, expect, frame, hello, message};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const INCREMENT: &[u8] = b"local n=redis.call('INCR',KEYS[1]);return {n,redis.call('GET',KEYS[1])}";
const LIBRARY: &[u8] = b"#!lua name=owned\nredis.register_function('owned',function(keys,args) local n=redis.call('INCR',keys[1]);return {n,redis.call('GET',keys[1])} end)";
const SHARED: &[u8] = b"local n=redis.call('INCR',KEYS[1]);redis.call('INCR',KEYS[1]);return n";

fn integer(socket: &mut std::net::TcpStream, version: RespVersion) -> i64 {
    let raw = message(socket, version);
    match decode(&raw, version, Limits::default()).unwrap().unwrap().0 {
        Frame::Integer(value) => value,
        other => panic!("expected integer response, got {other:?}"),
    }
}

fn close(mut socket: std::net::TcpStream) {
    expect(&mut socket, &[&[b"QUIT"]], b"+OK\r\n");
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
}

fn shutdown_normally(mut server: Server, version: RespVersion) {
    let mut control = server.connect();
    hello(&mut control, version);
    control.write_all(&frame(&[b"SHUTDOWN", b"NOW"])).unwrap();
    assert_eq!(
        control.read(&mut [0]).unwrap(),
        0,
        "SHUTDOWN must close without a reply"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = server.child.try_wait().unwrap() {
            assert_eq!(status.code(), Some(0), "server did not exit normally");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "normal server shutdown did not finish"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    // The successful child is already reaped before the common fixture drops.
    // Only an earlier test failure leaves a live process for its kill fallback.
}

fn normal_traffic(server: &Server, version: RespVersion) {
    let mut control = server.connect();
    hello(&mut control, version);
    // Exercise ordinary traffic before the first Lua completion exists.
    expect(
        &mut control,
        &[
            &[b"SET", b"ordinary", b"before"],
            &[b"GET", b"ordinary"],
            &[b"PING"],
        ],
        b"+OK\r\n$6\r\nbefore\r\n+PONG\r\n",
    );
    expect(
        &mut control,
        &[&[b"FUNCTION", b"LOAD", LIBRARY]],
        b"$5\r\nowned\r\n",
    );
    control
        .write_all(&frame(&[b"SCRIPT", b"LOAD", INCREMENT]))
        .unwrap();
    let loaded = message(&mut control, version);
    let sha = match decode(&loaded, version, Limits::default())
        .unwrap()
        .unwrap()
        .0
    {
        Frame::Bulk(value) => value.to_vec(),
        other => panic!("expected script SHA, got {other:?}"),
    };
    assert_eq!(sha.len(), 40);

    for round in 0..4 {
        let mut clients = (0..4)
            .map(|_| {
                let mut connection = server.connect();
                hello(&mut connection, version);
                connection
            })
            .collect::<Vec<_>>();
        // Submit every connection before consuming replies. This is normal
        // overlapping traffic, not a claim about an unobserved batch size.
        for (index, client) in clients.iter_mut().enumerate() {
            let key = format!("owned/{index}");
            let commands: &[&[&[u8]]] = &[
                &[b"EVAL", INCREMENT, b"1", key.as_bytes()],
                &[b"PING"],
                &[b"EVALSHA", &sha, b"1", key.as_bytes()],
                &[b"FCALL", b"owned", b"1", key.as_bytes()],
                &[b"GET", key.as_bytes()],
            ];
            let packet = commands
                .iter()
                .flat_map(|command| frame(command))
                .collect::<Vec<_>>();
            client.write_all(&packet).unwrap();
        }
        for client in &mut clients {
            let first = round * 3 + 1;
            let mut expected = Vec::new();
            for offset in 0..3 {
                let value = first + offset;
                expected.extend_from_slice(
                    format!(
                        "*2\r\n:{value}\r\n${}\r\n{value}\r\n",
                        value.to_string().len()
                    )
                    .as_bytes(),
                );
                if offset == 0 {
                    expected.extend_from_slice(b"+PONG\r\n");
                }
            }
            let last = first + 2;
            expected
                .extend_from_slice(format!("${}\r\n{last}\r\n", last.to_string().len()).as_bytes());
            let mut actual = vec![0; expected.len()];
            client.read_exact(&mut actual).unwrap();
            assert_eq!(actual, expected);
        }
        for client in &mut clients {
            client
                .write_all(&frame(&[b"EVAL", SHARED, b"1", b"shared"]))
                .unwrap();
        }
        let mut values = clients
            .iter_mut()
            .map(|client| integer(client, version))
            .collect::<Vec<_>>();
        values.sort_unstable();
        assert_eq!(
            values,
            (0..4)
                .map(|n| (round * 8 + n * 2 + 1) as i64)
                .collect::<Vec<_>>()
        );
        for client in clients {
            close(client);
        }
        // The preceding normal QUITs finish before fresh sockets are admitted
        // in the next round. No connection or permit is forcibly discarded.
        let last = round * 3 + 3;
        expect(
            &mut control,
            &[&[b"GET", b"owned/0"], &[b"PING"]],
            format!("${}\r\n{last}\r\n+PONG\r\n", last.to_string().len()).as_bytes(),
        );
    }
    expect(&mut control, &[&[b"GET", b"shared"]], b"$2\r\n32\r\n");
    close(control);
}

#[test]
fn eager_completion_ownership_preserves_normal_tcp_replies_and_reopen() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for mode in [None, Some("write"), Some("sync")] {
            let directory = Directory::new();
            let path = mode.map(|_| directory.0.as_path());
            let server = Server::start_mode(path, mode);
            normal_traffic(&server, version);
            shutdown_normally(server, version);
            if path.is_some() {
                let reopened = Server::start_mode(path, mode);
                let mut control = reopened.connect();
                hello(&mut control, version);
                expect(
                    &mut control,
                    &[&[
                        b"MGET", b"owned/0", b"owned/1", b"owned/2", b"owned/3", b"shared",
                    ]],
                    b"*5\r\n$2\r\n12\r\n$2\r\n12\r\n$2\r\n12\r\n$2\r\n12\r\n$2\r\n32\r\n",
                );
                expect(
                    &mut control,
                    &[&[b"FCALL", b"owned", b"1", b"owned/0"]],
                    b"*2\r\n:13\r\n$2\r\n13\r\n",
                );
                close(control);
                shutdown_normally(reopened, version);
            }
        }
    }
}
