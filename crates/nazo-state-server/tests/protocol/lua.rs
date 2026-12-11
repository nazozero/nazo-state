use super::{Directory, RespVersion, Server, expect, frame, hello, message};
use std::io::{Read, Write};
use std::net::Shutdown;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn cold_concurrent_lua_dispatches_and_unused_lua_both_allow_shutdown() {
    for used in [false, true] {
        let directory = Directory::new();
        for storage in [None, Some(directory.0.as_path())] {
            let mut server = Server::start_mode(storage, Some("write"));
            let mut control = server.connect();
            expect(
                &mut control,
                &[&[b"SET", b"cold-counter", b"0"], &[b"PING"]],
                b"+OK\r\n+PONG\r\n",
            );
            if used {
                // No preceding Lua command or FUNCTION LOAD has started or
                // prepared a worker before these simultaneous first calls.
                let peers: Vec<_> = (0..4).map(|_| server.connect()).collect();
                let mut replies = std::thread::scope(|scope| {
                    // Drop unsent gates before scope joins if a later spawn
                    // fails; existing workers can then leave their wait.
                    let mut starts = Vec::new();
                    let mut joins = Vec::new();
                    for mut socket in peers {
                        let (start, ready) = mpsc::channel();
                        starts.push(start);
                        joins.push(scope.spawn(move || {
                            if ready.recv().is_err() {
                                return Vec::new();
                            }
                            socket
                                .write_all(&frame(&[
                                    b"EVAL",
                                    b"return redis.call('INCR', KEYS[1])",
                                    b"1",
                                    b"cold-counter",
                                ]))
                                .unwrap();
                            message(&mut socket, RespVersion::Resp2)
                        }));
                    }
                    for start in starts {
                        start.send(()).unwrap();
                    }
                    joins
                        .into_iter()
                        .map(|join| join.join().unwrap())
                        .collect::<Vec<_>>()
                });
                replies.sort();
                assert_eq!(
                    replies,
                    [b":1\r\n", b":2\r\n", b":3\r\n", b":4\r\n"].map(Vec::from)
                );
                expect(&mut control, &[&[b"GET", b"cold-counter"]], b"$1\r\n4\r\n");
            }
            control
                .write_all(&frame(&[b"SHUTDOWN", b"NOSAVE"]))
                .unwrap();
            let mut reply = Vec::new();
            control.read_to_end(&mut reply).unwrap();
            assert!(reply.is_empty());
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(status) = server.child.try_wait().unwrap() {
                    assert!(status.success());
                    break;
                }
                assert!(Instant::now() < deadline, "server did not finish shutdown");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

#[test]
fn lua_worker_handoffs_preserve_pipeline_order_and_reused_connections() {
    let directory = Directory::new();
    for storage in [None, Some(directory.0.as_path())] {
        // Write mode has one reactor, so several ready connections can hand
        // work to the same Lua owner before that reactor drains completions.
        let server = Server::start_mode(storage, Some("write"));
        expect(
            &mut server.connect(),
            &[&[
                b"FUNCTION",
                b"LOAD",
                b"#!lua name=handoff\nredis.register_function('handoff', function(keys, args) return redis.call('INCR', keys[1]) end)",
            ]],
            b"$7\r\nhandoff\r\n",
        );
        for (protocol, version) in [RespVersion::Resp2, RespVersion::Resp3]
            .into_iter()
            .enumerate()
        {
            let peers: Vec<_> = (0..4)
                .map(|_| {
                    let mut socket = server.connect();
                    hello(&mut socket, version);
                    socket
                })
                .collect();
            std::thread::scope(|scope| {
                let mut starts = Vec::new();
                for (id, mut socket) in peers.into_iter().enumerate() {
                    let server = &server;
                    let (start, ready) = mpsc::channel();
                    starts.push(start);
                    scope.spawn(move || {
                        let key = format!("handoff-{protocol}-{id}");
                        if ready.recv().is_err() {
                            return;
                        }
                        for turn in 0..8 {
                            let first = 2 * turn + 1;
                            let second = first + 1;
                            let marker = format!("{id}:{turn}");
                            let expected = format!(
                                ":{first}\r\n:{second}\r\n-ERR handoff\r\n${}\r\n{second}\r\n${}\r\n{marker}\r\n",
                                second.to_string().len(),
                                marker.len(),
                            );
                            expect(
                                &mut socket,
                                &[
                                    &[b"EVAL", b"return redis.call('INCR', KEYS[1])", b"1", key.as_bytes()],
                                    &[b"FCALL", b"handoff", b"1", key.as_bytes()],
                                    &[b"EVAL", b"return redis.error_reply('ERR handoff')", b"0"],
                                    &[b"GET", key.as_bytes()],
                                    &[b"PING", marker.as_bytes()],
                                ],
                                expected.as_bytes(),
                            );
                            if turn == 3 {
                                expect(&mut socket, &[&[b"QUIT"]], b"+OK\r\n");
                                assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                                socket = server.connect();
                                hello(&mut socket, version);
                            }
                        }
                        expect(&mut socket, &[&[b"QUIT"]], b"+OK\r\n");
                        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
                    });
                }
                // All peers exist before any gate opens. On a spawn panic,
                // these senders drop before the scope joins waiting peers.
                for start in starts {
                    start.send(()).unwrap();
                }
            });
        }
    }
}

#[test]
fn lua_worker_cancellation_and_closed_peer_leave_later_dispatches_live() {
    let directory = Directory::new();
    for storage in [None, Some(directory.0.as_path())] {
        let server = Server::start_mode(storage, Some("write"));
        let mut control = server.connect();
        expect(
            &mut control,
            &[&[b"CONFIG", b"SET", b"lua-time-limit", b"10"]],
            b"+OK\r\n",
        );
        let mut script = server.connect();
        script
            .write_all(
                &[
                    frame(&[b"EVAL", b"while true do end", b"0"]),
                    frame(&[b"PING", b"survived"]),
                ]
                .concat(),
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            control.write_all(&frame(&[b"SCRIPT", b"KILL"])).unwrap();
            let reply = message(&mut control, RespVersion::Resp2);
            if reply == b"+OK\r\n" {
                break;
            }
            assert!(reply.starts_with(b"-NOTBUSY") && Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            message(&mut script, RespVersion::Resp2).starts_with(b"-ERR Script killed by user")
        );
        assert_eq!(
            message(&mut script, RespVersion::Resp2),
            b"$8\r\nsurvived\r\n"
        );
        expect(&mut script, &[&[b"EVAL", b"return 7", b"0"]], b":7\r\n");

        script
            .write_all(&frame(&[b"EVAL", b"while true do end", b"0"]))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            control.write_all(&frame(&[b"PING"])).unwrap();
            let reply = message(&mut control, RespVersion::Resp2);
            if reply.starts_with(b"-BUSY") {
                break;
            }
            assert_eq!(reply, b"+PONG\r\n");
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        // The command is known to be running before its connection closes.
        // Its failed delivery must still retire the outstanding handoff.
        script.shutdown(Shutdown::Both).unwrap();
        drop(script);
        expect(&mut control, &[&[b"SCRIPT", b"KILL"]], b"+OK\r\n");
        // KILL acknowledges cancellation before the worker necessarily exits.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            control.write_all(&frame(&[b"PING"])).unwrap();
            let reply = message(&mut control, RespVersion::Resp2);
            if reply == b"+PONG\r\n" {
                break;
            }
            assert!(reply.starts_with(b"-BUSY") && Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        expect(
            &mut server.connect(),
            &[&[b"EVAL", b"return 42", b"0"], &[b"PING"]],
            b":42\r\n+PONG\r\n",
        );
    }
}
