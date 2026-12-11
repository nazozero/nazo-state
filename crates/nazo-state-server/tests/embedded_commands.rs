use nazo_state::{ByteStore, DatabaseId};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn probabilistic_capability_applies_to_embedded_command_and_request_on_every_store() {
    fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
        let mut connection = runtime.connect(version);
        let commands: &[&[&[u8]]] = &[
            &[b"BF.ADD", b"bloom", b"a"],
            &[b"CF.ADD", b"cuckoo", b"a"],
            &[b"CMS.INITBYDIM", b"count", b"16", b"3"],
            &[b"TOPK.RESERVE", b"top", b"3"],
            &[b"TDIGEST.CREATE", b"digest"],
        ];
        let yes: &[u8] = if version == RespVersion::Resp2 {
            b":1\r\n"
        } else {
            b"#t\r\n"
        };
        for (index, command) in commands.iter().enumerate() {
            let reply = connection.command(command).unwrap();
            if cfg!(feature = "probabilistic") {
                assert_eq!(reply, if index < 2 { yes } else { b"+OK\r\n" });
            } else {
                assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
            }
        }
        let borrowed = connection
            .request(b"*3\r\n$6\r\nBF.ADD\r\n$4\r\nwire\r\n$1\r\nb\r\n")
            .unwrap();
        if cfg!(feature = "probabilistic") {
            assert_eq!(borrowed, yes);
            assert_eq!(
                connection.command(&[b"BF.EXISTS", b"bloom", b"a"]).unwrap(),
                yes
            );
            assert_eq!(
                connection.command(&[b"CF.COUNT", b"cuckoo", b"a"]).unwrap(),
                b":1\r\n"
            );
            assert_eq!(
                connection
                    .command(&[b"CMS.INCRBY", b"count", b"a", b"5"])
                    .unwrap(),
                b"*1\r\n:5\r\n"
            );
            assert_eq!(
                connection.command(&[b"TOPK.ADD", b"top", b"a"]).unwrap(),
                if version == RespVersion::Resp2 {
                    b"*1\r\n$-1\r\n".as_slice()
                } else {
                    b"*1\r\n_\r\n"
                }
            );
            assert_eq!(
                connection
                    .command(&[b"TDIGEST.ADD", b"digest", b"1", b"2"])
                    .unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                connection.command(&[b"TDIGEST.MAX", b"digest"]).unwrap(),
                if version == RespVersion::Resp2 {
                    b"$1\r\n2\r\n".as_slice()
                } else {
                    b",2\r\n"
                }
            );
        } else {
            assert!(
                borrowed.starts_with(b"-ERR unknown command"),
                "{borrowed:?}"
            );
            assert_eq!(
                connection
                    .command(&[
                        b"EXISTS", b"bloom", b"cuckoo", b"count", b"top", b"digest", b"wire"
                    ])
                    .unwrap(),
                b":0\r\n"
            );
        }
        assert_eq!(
            connection
                .command(&[b"PFADD", b"ordinary-hll", b"a"])
                .unwrap(),
            b":1\r\n"
        );
        assert_eq!(
            connection.command(&[b"PFCOUNT", b"ordinary-hll"]).unwrap(),
            b":1\r\n"
        );
    }
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&memory), version);
        let directory = std::env::temp_dir().join(format!(
            "nazo-probabilistic-capability-{}-{version:?}",
            std::process::id(),
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
        drop((write, sync));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn timeseries_capability_applies_to_embedded_command_and_request_on_every_store() {
    fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
        let mut connection = runtime.connect(version);
        let direct = connection
            .command(&[b"TS.ADD", b"series", b"1", b"2"])
            .unwrap();
        let borrowed = connection
            .request(b"*4\r\n$6\r\nTS.ADD\r\n$6\r\nseries\r\n$1\r\n2\r\n$1\r\n4\r\n")
            .unwrap();
        if cfg!(feature = "timeseries") {
            assert_eq!(direct, b":1\r\n");
            assert_eq!(borrowed, b":2\r\n");
            assert_eq!(
                connection
                    .command(&[b"TS.RANGE", b"series", b"-", b"+"])
                    .unwrap(),
                if version == RespVersion::Resp2 {
                    b"*2\r\n*2\r\n:1\r\n+2\r\n*2\r\n:2\r\n+4\r\n"
                } else {
                    b"*2\r\n*2\r\n:1\r\n,2\r\n*2\r\n:2\r\n,4\r\n"
                }
            );
        } else {
            assert!(direct.starts_with(b"-ERR unknown command"), "{direct:?}");
            assert!(
                borrowed.starts_with(b"-ERR unknown command"),
                "{borrowed:?}"
            );
            assert_eq!(
                connection.command(&[b"EXISTS", b"series"]).unwrap(),
                b":0\r\n"
            );
        }
        // Ordinary native values still share this database and request path.
        assert_eq!(
            connection.command(&[b"SET", b"ordinary", b"ok"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            connection.command(&[b"GET", b"ordinary"]).unwrap(),
            b"$2\r\nok\r\n"
        );
    }
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&memory), version);
        let directory = std::env::temp_dir().join(format!(
            "nazo-timeseries-capability-{}-{version:?}",
            std::process::id(),
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
        drop((write, sync));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn vector_capability_applies_to_embedded_command_and_request_on_every_store() {
    fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
        let mut connection = runtime.connect(version);
        let args: &[&[u8]] = &[b"VADD", b"vector", b"VALUES", b"2", b"1", b"0", b"a"];
        let direct = connection.command(args).unwrap();
        let wire = b"*7\r\n$4\r\nVADD\r\n$6\r\nvector\r\n$6\r\nVALUES\r\n$1\r\n2\r\n$1\r\n0\r\n$1\r\n1\r\n$1\r\nb\r\n";
        let borrowed = connection.request(wire).unwrap();
        if cfg!(feature = "vector") {
            let yes: &[u8] = match version {
                RespVersion::Resp2 => b":1\r\n",
                RespVersion::Resp3 => b"#t\r\n",
            };
            assert_eq!(direct, yes);
            assert_eq!(borrowed, yes);
            assert_eq!(
                connection.command(&[b"VCARD", b"vector"]).unwrap(),
                b":2\r\n"
            );
        } else {
            assert!(direct.starts_with(b"-ERR unknown command"), "{direct:?}");
            assert!(
                borrowed.starts_with(b"-ERR unknown command"),
                "{borrowed:?}"
            );
            assert_eq!(
                connection.command(&[b"EXISTS", b"vector"]).unwrap(),
                b":0\r\n"
            );
        }
        assert_eq!(
            connection.command(&[b"SET", b"k", b"ok"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            connection
                .request(b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n")
                .unwrap(),
            b"$2\r\nok\r\n"
        );
    }

    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&memory), version);
        let directory = std::env::temp_dir().join(format!(
            "nazo-vector-capability-{}-{version:?}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
        drop((write, sync));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn native_and_command_clients_use_the_same_bytes_and_script_libraries() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut session = runtime.connect(RespVersion::Resp3);
    let mut peer = runtime.connect(RespVersion::Resp2);
    let id = u64::MAX.to_string();
    assert_eq!(
        session.command(&[b"SELECT", id.as_bytes()]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        session
            .request(b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$3\r\nv\0x\r\n")
            .unwrap(),
        b"+OK\r\n"
    );
    DatabaseId(u64::MAX).with_key(b"k", |key| {
        assert_eq!(store.get_owned(key).unwrap(), b"v\0x")
    });
    assert_eq!(peer.command(&[b"GET", b"k"]).unwrap(), b"$-1\r\n");
    #[cfg(feature = "lua")]
    {
        assert_eq!(
            session
                .command(&[b"EVAL", b"return redis.call('GET',KEYS[1])", b"1", b"k"])
                .unwrap(),
            b"$3\r\nv\0x\r\n"
        );
        assert_eq!(session.command(&[b"FUNCTION",b"LOAD",b"#!lua name=echo\nredis.register_function('echo',function(keys,args) return args[1] end)"]).unwrap(),b"$4\r\necho\r\n");
        assert_eq!(
            peer.command(&[b"FCALL", b"echo", b"0", b"t"]).unwrap(),
            b"$1\r\nt\r\n"
        );
    }
    assert_eq!(session.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        session.command(&[b"GETEX", b"k", b"EX", b"10"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(session.command(&[b"PTTL", b"k"]).unwrap(), b"+QUEUED\r\n");
    assert_eq!(
        session.command(&[b"EXEC"]).unwrap(),
        b"*2\r\n$3\r\nv\0x\r\n:10000\r\n"
    );
}

#[test]
fn a_blocked_embedded_client_wakes_after_a_peer_push() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    std::thread::scope(|s| {
        let pop = s.spawn(|| {
            service
                .connect(RespVersion::Resp2)
                .command(&[b"BLPOP", b"work", b"2"])
                .unwrap()
        });
        let mut push = service.connect(RespVersion::Resp2);
        assert_eq!(push.command(&[b"RPUSH", b"work", b"x"]).unwrap(), b":1\r\n");
        assert_eq!(pop.join().unwrap(), b"*2\r\n$4\r\nwork\r\n$1\r\nx\r\n");
    });
}

#[test]
#[cfg(feature = "lua")]
fn exec_loads_calls_and_removes_a_shared_library_with_computed_eval_keys() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    let function=b"#!lua name=counters\nlocal calls=0;redis.register_function('calls',function(keys,args) calls=calls+1; return calls end)";
    assert_eq!(conn.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for args in [
        &[b"SET".as_slice(), b"seq", b"0"][..],
        &[
            b"EVAL",
            b"redis.call('INCR',KEYS[1]); return redis.call('INCR',ARGV[1])",
            b"1",
            b"seq",
            b"computed",
        ],
        &[b"FUNCTION", b"LOAD", function],
        &[b"FCALL", b"calls", b"0"],
        &[b"FCALL", b"calls", b"0"],
    ] {
        assert_eq!(conn.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        conn.command(&[b"EXEC"]).unwrap(),
        b"*5\r\n+OK\r\n:1\r\n$8\r\ncounters\r\n:1\r\n:2\r\n"
    );
    assert_eq!(
        conn.command(&[b"MGET", b"seq", b"computed"]).unwrap(),
        b"*2\r\n$1\r\n1\r\n$1\r\n1\r\n"
    );
    let mut peer = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        peer.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":3\r\n"
    );
    assert_eq!(
        peer.command(&[
            b"FUNCTION",
            b"LOAD",
            b"#!lua name=other\nredis.register_function('other',function() return 1 end)"
        ])
        .unwrap(),
        b"$5\r\nother\r\n"
    );
    assert_eq!(
        conn.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":4\r\n"
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"LOAD", b"REPLACE", function])
            .unwrap(),
        b"$8\r\ncounters\r\n"
    );
    assert_eq!(
        peer.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":1\r\n"
    );
}

#[test]
#[cfg(feature = "lua")]
fn another_embedded_connection_can_cancel_a_read_only_script() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    std::thread::scope(|scope| {
        runtime
            .connect(RespVersion::Resp2)
            .command(&[b"CONFIG", b"SET", b"lua-time-limit", b"10"])
            .unwrap();
        let script = scope.spawn(|| {
            runtime
                .connect(RespVersion::Resp2)
                .command(&[b"EVAL", b"local n=0; while true do n=n+1 end", b"0"])
                .unwrap()
        });
        let mut control = runtime.connect(RespVersion::Resp2);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let reply = control.command(&[b"SCRIPT", b"KILL"]).unwrap();
            if reply == b"+OK\r\n" {
                break;
            }
            assert!(reply.starts_with(b"-NOTBUSY") && std::time::Instant::now() < end);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            script
                .join()
                .unwrap()
                .starts_with(b"-ERR Script killed by user")
        );
        assert_eq!(control.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    });
}

#[test]
fn wire_and_binary_commands_accept_the_same_wide_and_streamed_requests() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp3);
    assert_eq!(
        conn.request(b"*?\r\n$4\r\nECHO\r\n$?\r\n;2\r\nhi\r\n;0\r\n.\r\n")
            .unwrap(),
        b"$2\r\nhi\r\n"
    );
    let mut args = vec![b"LPUSH".as_slice(), b"many".as_slice()];
    args.extend((0..200).map(|_| b"value".as_slice()));
    assert_eq!(conn.command(&args).unwrap(), b":200\r\n");
}

#[test]
#[cfg(feature = "lua")]
fn computed_keys_execute_once_after_an_earlier_function_capture() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    conn.command(&[b"FUNCTION",b"LOAD",b"#!lua name=counter\nlocal n=0;redis.register_function('count',function() n=n+1; return n end)"]).unwrap();
    assert_eq!(conn.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    conn.command(&[b"FCALL", b"count", b"0"]).unwrap();
    conn.command(&[
        b"EVAL",
        b"return redis.call('GET',ARGV[1])",
        b"0",
        b"computed",
    ])
    .unwrap();
    let reply = conn.command(&[b"EXEC"]).unwrap();
    assert_eq!(reply, b"*2\r\n:1\r\n$-1\r\n");
    assert_eq!(
        conn.command(&[b"FCALL", b"count", b"0"]).unwrap(),
        b":2\r\n"
    );
}

#[test]
#[cfg(feature = "lua")]
fn function_captures_and_many_computed_keys_advance_once_under_concurrent_calls() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut setup = runtime.connect(RespVersion::Resp2);
    let library = b"#!lua name=dynamic\nlocal calls=0; redis.register_function('dynamic',function(keys,args) calls=calls+1; for i=1,96 do redis.call('INCR',args[1]..i) end; return calls end)";
    assert_eq!(
        setup.command(&[b"FUNCTION", b"LOAD", library]).unwrap(),
        b"$7\r\ndynamic\r\n"
    );
    let mut replies = std::thread::scope(|scope| {
        let workers = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let mut client = runtime.connect(RespVersion::Resp2);
                    (0..8)
                        .map(|_| {
                            let reply = client
                                .command(&[b"FCALL", b"dynamic", b"0", b"derived:"])
                                .unwrap();
                            assert_eq!(
                                reply.first(),
                                Some(&b':'),
                                "{}",
                                String::from_utf8_lossy(&reply)
                            );
                            std::str::from_utf8(&reply[1..reply.len() - 2])
                                .unwrap()
                                .parse::<usize>()
                                .unwrap()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    replies.sort_unstable();
    assert_eq!(replies, (1..=32).collect::<Vec<_>>());
    for n in 1..=96 {
        assert_eq!(
            setup
                .command(&[b"GET", format!("derived:{n}").as_bytes()])
                .unwrap(),
            b"$2\r\n32\r\n"
        );
    }
}

#[test]
#[cfg(feature = "lua")]
fn scripts_select_temporarily_and_accept_wide_command_arguments() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp3);
    let script = b"redis.call('SELECT',2); redis.call('SET',ARGV[1],'selected'); return redis.call('GET',ARGV[1])";
    assert_eq!(
        client
            .command(&[b"EVAL", script, b"0", b"dynamic"])
            .unwrap(),
        b"$8\r\nselected\r\n"
    );
    assert_eq!(client.command(&[b"GET", b"dynamic"]).unwrap(), b"_\r\n");
    assert_eq!(client.command(&[b"SELECT", b"2"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        client.command(&[b"GET", b"dynamic"]).unwrap(),
        b"$8\r\nselected\r\n"
    );
    let wide = b"local args={'RPUSH','wide'}; for i=1,200 do args[#args+1]=i end; return redis.call(unpack(args))";
    assert_eq!(client.command(&[b"EVAL", wide, b"0"]).unwrap(), b":200\r\n");
    assert_eq!(client.command(&[b"LLEN", b"wide"]).unwrap(), b":200\r\n");
}

#[path = "support/family_contract.rs"]
mod family_contract;

#[test]
fn family_arity_errors_transactions_lua_and_catalog_keep_their_embedded_contract() {
    fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
        for borrowed in [false, true] {
            let mut connection = runtime.connect(version);
            family_contract::check(version, |arguments| {
                if borrowed {
                    connection
                        .request(&family_contract::frame(arguments))
                        .unwrap()
                } else {
                    connection.command(arguments).unwrap()
                }
            });
        }
    }
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&store), version);
        let directory = std::env::temp_dir().join(format!(
            "nazo-family-contract-{}-{version:?}",
            std::process::id(),
        ));
        std::fs::create_dir(&directory).unwrap();
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
        drop((write, sync));
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
#[cfg(feature = "lua")]
fn cold_shared_embedded_lua_preserves_command_request_and_reopen_contracts() {
    use nazo_state_server::EmbeddedConnection;
    use std::io::Write;
    use std::sync::Barrier;

    fn send(connection: &mut EmbeddedConnection<'_, '_>, request: bool, args: &[&[u8]]) -> Vec<u8> {
        if !request {
            return connection.command(args).unwrap();
        }
        let mut frame = Vec::new();
        write!(frame, "*{}\r\n", args.len()).unwrap();
        for arg in args {
            write!(frame, "${}\r\n", arg.len()).unwrap();
            frame.extend_from_slice(arg);
            frame.extend_from_slice(b"\r\n");
        }
        connection.request(&frame).unwrap()
    }

    fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion, request: bool) {
        let mut control = runtime.connect(version);
        assert_eq!(
            send(&mut control, request, &[b"SET", b"cold-counter", b"0"]),
            b"+OK\r\n"
        );
        assert_eq!(send(&mut control, request, &[b"PING"]), b"+PONG\r\n");
        // No earlier EVAL, SCRIPT LOAD or FUNCTION operation has initialized
        // Lua for this runtime. Each host thread owns its own connection.
        let start = Barrier::new(4);
        let mut replies = std::thread::scope(|scope| {
            let workers = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        let mut connection = runtime.connect(version);
                        start.wait();
                        send(
                            &mut connection,
                            request,
                            &[
                                b"EVAL",
                                b"return redis.call('INCR', KEYS[1])",
                                b"1",
                                b"cold-counter",
                            ],
                        )
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .map(|worker| worker.join().unwrap())
                .collect::<Vec<_>>()
        });
        replies.sort();
        assert_eq!(
            replies,
            [b":1\r\n", b":2\r\n", b":3\r\n", b":4\r\n"].map(Vec::from)
        );
        assert_eq!(
            send(&mut control, request, &[b"GET", b"cold-counter"]),
            b"$1\r\n4\r\n"
        );
        assert_eq!(
            send(
                &mut control,
                request,
                &[
                    b"EVAL",
                    b"local n=0; for i=1,100 do n=n+i end; return n",
                    b"0"
                ],
            ),
            b":5050\r\n"
        );
        let read = b"return redis.call('GET', KEYS[1])";
        let sha = send(&mut control, request, &[b"SCRIPT", b"LOAD", read]);
        assert_eq!(sha.len(), 47);
        assert_eq!(&sha[..5], b"$40\r\n");
        assert_eq!(&sha[45..], b"\r\n");
        assert_eq!(
            send(
                &mut control,
                request,
                &[b"EVALSHA", &sha[5..45], b"1", b"cold-counter"],
            ),
            b"$1\r\n4\r\n"
        );
        assert_eq!(
            send(
                &mut control,
                request,
                &[
                    b"FUNCTION",
                    b"LOAD",
                    b"#!lua name=w\nredis.register_function('worker_read', function(keys,args) return redis.call('GET',keys[1]) end)",
                ],
            ),
            b"$1\r\nw\r\n"
        );
        reopened(runtime, version, request);
    }

    fn reopened(runtime: &EmbeddedCommands<'_>, version: RespVersion, request: bool) {
        let mut connection = runtime.connect(version);
        assert_eq!(
            send(&mut connection, request, &[b"GET", b"cold-counter"]),
            b"$1\r\n4\r\n"
        );
        // On reopened durable stores, this executes the persisted definition
        // without reloading the function or inheriting an EVAL chunk cache.
        assert_eq!(
            send(
                &mut connection,
                request,
                &[b"FCALL", b"worker_read", b"1", b"cold-counter"],
            ),
            b"$1\r\n4\r\n"
        );
    }

    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for request in [false, true] {
            let memory = ByteStore::new(4);
            check(&EmbeddedCommands::memory(&memory), version, request);
            let directory = std::env::temp_dir().join(format!(
                "nazo-lua-worker-reconstruction-{}-{version:?}-{request}",
                std::process::id(),
            ));
            let _ = std::fs::remove_dir_all(&directory);
            let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
            check(&EmbeddedCommands::write(&write), version, request);
            drop(write);
            let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
            reopened(&EmbeddedCommands::write(&write), version, request);
            drop(write);
            let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
            check(&EmbeddedCommands::sync(&sync), version, request);
            drop(sync);
            let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
            reopened(&EmbeddedCommands::sync(&sync), version, request);
            drop(sync);
            std::fs::remove_dir_all(directory).unwrap();
        }
    }
}
