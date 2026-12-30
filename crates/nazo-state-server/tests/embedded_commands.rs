use nazo_state::{ByteStore, DatabaseId};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[path = "support/directory.rs"]
mod directory;

fn on_each_store(check: fn(&EmbeddedCommands<'_>, RespVersion)) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&memory), version);
        let directory = directory::Directory::new();
        let write = nazo_state::WriteStore::open(directory.0.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = nazo_state::DurableStore::open(directory.0.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
    }
}

#[test]
fn getdel_removes_only_a_valid_string_and_returns_the_decoded_bytes() {
    on_each_store(|runtime, version| {
        let mut client = runtime.connect(version);
        let take = &[b"GETDEL".as_slice(), b"k"];
        for (value, reply) in [
            (b"".as_slice(), b"$0\r\n\r\n".as_slice()),
            (b"\xff\x00v", b"$3\r\n\xff\x00v\r\n"),
        ] {
            assert_eq!(client.command(&[b"SET", b"k", value]).unwrap(), b"+OK\r\n");
            assert_eq!(client.command(take).unwrap(), reply);
            let nil = match version {
                RespVersion::Resp2 => b"$-1\r\n".as_slice(),
                RespVersion::Resp3 => b"_\r\n",
            };
            assert_eq!(client.command(take).unwrap(), nil);
        }
        client.command(&[b"HSET", b"k", b"f", b"v"]).unwrap();
        assert!(client.command(take).unwrap().starts_with(b"-WRONGTYPE "));
        assert_eq!(
            client.command(&[b"HGET", b"k", b"f"]).unwrap(),
            b"$1\r\nv\r\n"
        );
    });
}

#[cfg(feature = "json")]
#[test]
fn extra_json_delete_arguments_leave_the_document_and_sibling_writes_intact() {
    on_each_store(|runtime, version| {
        let mut client = runtime.connect(version);
        assert_eq!(
            client.command(&[b"JSON.SET", b"k", b"$", b"1"]).unwrap(),
            b"+OK\r\n"
        );
        for name in [b"JSON.DEL".as_slice(), b"JSON.FORGET"] {
            let request = &[name, b"k", b"$", b"extra"];
            let reply = client.command(request).unwrap();
            assert!(reply.starts_with(b"-ERR wrong number"));
            client.command(&[b"MULTI"]).unwrap();
            client.command(&[b"SET", b"marker", name]).unwrap();
            assert_eq!(client.command(request).unwrap(), b"+QUEUED\r\n");
            assert_eq!(
                client.command(&[b"EXEC"]).unwrap(),
                [b"*2\r\n+OK\r\n".as_slice(), &reply].concat()
            );
            assert_eq!(
                client.command(&[b"JSON.GET", b"k"]).unwrap(),
                b"$1\r\n1\r\n"
            );
            assert_eq!(
                client.command(&[b"GET", b"marker"]).unwrap(),
                [format!("${}\r\n", name.len()).as_bytes(), name, b"\r\n"].concat()
            );
        }
    });
}

#[test]
fn pfmerge_keeps_the_destination_and_its_expiry_and_rejects_partial_updates() {
    on_each_store(|runtime, version| {
        let mut c = runtime.connect(version);
        assert_eq!(c.command(&[b"PFADD", b"d", b"a", b"b"]).unwrap(), b":1\r\n");
        assert_eq!(c.command(&[b"PFADD", b"s", b"b", b"c"]).unwrap(), b":1\r\n");
        assert_eq!(
            c.command(&[b"PEXPIRE", b"d", b"600000"]).unwrap(),
            b":1\r\n"
        );
        let expiry = c.command(&[b"PEXPIRETIME", b"d"]).unwrap();
        assert_eq!(
            c.command(&[b"PFCOUNT", b"d", b"s", b"missing", b"s", b"d"])
                .unwrap(),
            b":3\r\n"
        );
        assert_eq!(
            c.command(&[b"PFMERGE", b"d", b"s", b"missing", b"s"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(c.command(&[b"PFCOUNT", b"d"]).unwrap(), b":3\r\n");
        assert_eq!(c.command(&[b"PEXPIRETIME", b"d"]).unwrap(), expiry);

        c.command(&[b"PFADD", b"s", b"new"]).unwrap();
        c.command(&[b"SET", b"z", b"wrong"]).unwrap();
        assert!(
            c.command(&[b"PFMERGE", b"d", b"s", b"z"])
                .unwrap()
                .starts_with(b"-WRONGTYPE")
        );
        assert_eq!(c.command(&[b"PFCOUNT", b"d"]).unwrap(), b":3\r\n");
        assert_eq!(c.command(&[b"PEXPIRETIME", b"d"]).unwrap(), expiry);
        assert_eq!(
            c.command(&[b"PFCOUNT", b"empty", b"missing"]).unwrap(),
            b":0\r\n"
        );
        assert_eq!(
            c.command(&[b"PFMERGE", b"empty", b"missing"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(c.command(&[b"EXISTS", b"empty"]).unwrap(), b":1\r\n");
        assert_eq!(c.command(&[b"PFCOUNT", b"empty"]).unwrap(), b":0\r\n");
    });
}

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
    on_each_store(check);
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
    on_each_store(check);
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

    on_each_store(check);
}

#[test]
fn native_and_command_clients_use_the_same_bytes() {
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
fn wire_and_binary_commands_accept_the_same_wide_and_streamed_requests() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp3);
    assert_eq!(
        conn.request(b"*?\r\n$4\r\nECHO\r\n$?\r\n;2\r\nhi\r\n;0\r\n.\r\n")
            .unwrap(),
        b"$2\r\nhi\r\n"
    );
    for frame in [
        b"*1\r\n$4\r\nPING\r\n\r\n".as_slice(),
        b"*1\r\n$4\r\nPING\r\n*1\r\n$4\r\nPING\r\n",
    ] {
        assert_eq!(
            conn.request(frame).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
    }
    let mut args = vec![b"LPUSH".as_slice(), b"many".as_slice()];
    args.extend((0..200).map(|_| b"value".as_slice()));
    assert_eq!(conn.command(&args).unwrap(), b":200\r\n");
    assert_eq!(
        conn.request(&family_contract::frame(&args)).unwrap(),
        b":400\r\n"
    );
}

#[test]
fn hscan_counts_before_matching_and_reads_the_transaction_view() {
    on_each_store(|runtime, version| {
        let mut c = runtime.connect(version);
        assert_eq!(
            c.command(&[b"HSET", b"h", b"b", b"2", b"a", b"1", b"c", b"3"])
                .unwrap(),
            b":3\r\n"
        );
        assert_eq!(
            c.command(&[
                b"HSCAN",
                b"h",
                b"0",
                b"COUNT",
                b"2",
                b"MATCH",
                b"c",
                b"NOVALUES"
            ])
            .unwrap(),
            b"*2\r\n$1\r\n2\r\n*0\r\n"
        );
        assert_eq!(
            c.command(&[b"HSCAN", b"h", b"2", b"COUNT", b"2", b"MATCH", b"c"])
                .unwrap(),
            b"*2\r\n$1\r\n0\r\n*2\r\n$1\r\nc\r\n$1\r\n3\r\n"
        );
        assert_eq!(
            c.command(&[
                b"HSCAN",
                b"h",
                b"9223372036854775807",
                b"COUNT",
                b"9223372036854775807"
            ])
            .unwrap(),
            b"*2\r\n$1\r\n0\r\n*0\r\n"
        );
        // Promote before EXEC. The staged deletion must shift the next page's ranks.
        let padding: Vec<_> = (0..256).map(|i| format!("pad{i}")).collect();
        let mut seed = vec![b"HSET".as_slice(), b"h"];
        for name in &padding {
            seed.extend([name.as_bytes(), b"v"]);
        }
        assert_eq!(c.command(&seed).unwrap(), b":256\r\n");
        assert_eq!(c.command(&[b"HSET", b"h", b"a", b"1"]).unwrap(), b":0\r\n");
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(c.command(&[b"HDEL", b"h", b"a"]).unwrap(), b"+QUEUED\r\n");
        assert_eq!(
            c.command(&[b"HSET", b"h", b"d", b"4"]).unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            c.command(&[b"HSCAN", b"h", b"1", b"COUNT", b"1", b"NOVALUES"])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            c.command(&[b"EXEC"]).unwrap(),
            b"*3\r\n:1\r\n:1\r\n*2\r\n$1\r\n2\r\n*1\r\n$1\r\nc\r\n"
        );
    });
}

#[test]
fn zscan_uses_redis_score_text_inside_bulk_strings() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut conn = runtime.connect(version);
        conn.command(&[b"ZADD", b"z", b"1e-10", b"a"]).unwrap();
        assert_eq!(
            conn.command(&[b"ZSCAN", b"z", b"0"]).unwrap(),
            b"*2\r\n$1\r\n0\r\n*2\r\n$1\r\na\r\n$5\r\n1e-10\r\n"
        );
    }
}

#[path = "support/family_contract.rs"]
mod family_contract;

#[test]
fn family_arity_errors_transactions_and_catalog_keep_their_embedded_contract() {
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
    on_each_store(check);
}

#[test]
fn queued_binary_arguments_outlive_the_callers_slices() {
    let memory = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&memory);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut c = runtime.connect(version);
        let mut data = *b"x\0z\xff";
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            c.command(&[b"mSeT", &data[..2], &data[1..], &data[2..], b""])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        data.fill(b'q');
        assert_eq!(c.command(&[b"EXEC"]).unwrap(), b"*1\r\n+OK\r\n");
        let key = b"x\0";
        assert_eq!(
            c.command(&[b"MGET", key, b"z\xff", key]).unwrap(),
            b"*3\r\n$3\r\n\0z\xff\r\n$0\r\n\r\n$3\r\n\0z\xff\r\n"
        );
        assert_eq!(c.command(&[b"DEL", key, b"z\xff"]).unwrap(), b":2\r\n");
    }
}

#[test]
fn staged_set_replacement_transfers_protection_only_until_delete() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    for deleted in [false, true] {
        let k: &[u8] = if deleted { b"reused" } else { b"kept" };
        for i in 0u32..128 {
            assert_eq!(
                c.command(&[b"SADD", k, &i.to_be_bytes()]).unwrap(),
                b":1\r\n"
            );
        }
        assert_eq!(
            c.command(&[b"BLESS", b"SET", k, b"NO-EVICT"]).unwrap(),
            b":1\r\n"
        );
        assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        let mut queue = |op: &[&[u8]]| assert_eq!(c.command(op).unwrap(), b"+QUEUED\r\n");
        queue(&[b"SADD", k, b"x"]);
        queue(&[b"SET", k, b"a"]);
        if deleted {
            queue(&[b"DEL", k]);
            queue(&[b"SET", k, b"b"]);
        }
        let expected: &[u8] = if deleted {
            b"*4\r\n:1\r\n+OK\r\n:1\r\n+OK\r\n"
        } else {
            b"*2\r\n:1\r\n+OK\r\n"
        };
        assert_eq!(c.command(&[b"EXEC"]).unwrap(), expected);
        let flag: &[u8] = if deleted {
            b"*0\r\n"
        } else {
            b"*1\r\n$8\r\nNO-EVICT\r\n"
        };
        assert_eq!(c.command(&[b"BLESS", b"GET", k]).unwrap(), flag);
    }
}

#[test]
fn selected_databases_have_independent_set_deltas() {
    let memory = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&memory);
    let mut c = runtime.connect(RespVersion::Resp2);
    let k = b"\xff\0same".as_slice();
    let queue: &[&[&[u8]]] = &[
        &[b"SADD", k, b"a"],
        &[b"SET", k, b"lost", b"NX"],
        &[b"SELECT", b"1"],
        &[b"SADD", k, b"b"],
        &[b"SISMEMBER", k, b"a"],
        &[b"TYPE", k],
        &[b"SELECT", b"0"],
        &[b"SISMEMBER", k, b"b"],
        &[b"SET", k, b"str", b"XX"],
        &[b"TYPE", k],
        &[b"SELECT", b"1"],
        &[b"SCARD", k],
    ];
    assert_eq!(c.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for args in queue {
        assert_eq!(c.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(c.command(&[b"EXEC"]).unwrap(),b"*12\r\n:1\r\n$-1\r\n+OK\r\n:1\r\n:0\r\n+set\r\n+OK\r\n:0\r\n+OK\r\n+string\r\n+OK\r\n:1\r\n");
    assert_eq!(c.command(&[b"SISMEMBER", k, b"b"]).unwrap(), b":1\r\n");
    c.command(&[b"SELECT", b"0"]).unwrap();
    assert_eq!(c.command(&[b"GET", k]).unwrap(), b"$3\r\nstr\r\n");
}

#[test]
fn staged_string_reads_validate_arguments_before_testing_the_resident_type() {
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    let queue: &[&[&[u8]]] = &[
        &[b"SADD", b"s", b"a", b"b"],
        &[b"SMOVE", b"s", b"d", b"a"],
        &[b"GETRANGE", b"d", b"bad", b"0"],
        &[b"GETRANGE", b"d", b"0", b"0"],
        &[b"GETBIT", b"s", b"0"],
        &[b"GET", b"s"],
        &[b"STRLEN", b"d"],
        &[b"SET", b"s", b"x"],
        &[b"MGET", b"d", b"s", b"d"],
        &[b"GETRANGE", b"s", b"0", b"0"],
    ];
    c.command(&[b"MULTI"]).unwrap();
    for args in queue {
        assert_eq!(c.command(args).unwrap(), b"+QUEUED\r\n");
    }
    let reply = String::from_utf8(c.command(&[b"EXEC"]).unwrap()).unwrap();
    assert!(reply.starts_with("*10\r\n:2\r\n:1\r\n-ERR "), "{reply}");
    assert_eq!(reply.matches("-WRONGTYPE ").count(), 4, "{reply}");
    assert!(
        reply.ends_with("+OK\r\n*3\r\n$-1\r\n$1\r\nx\r\n$-1\r\n$1\r\nx\r\n"),
        "{reply}"
    );
}

#[test]
fn byte_consumers_follow_only_their_own_move_chain() {
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    let queue: &[&[&[u8]]] = &[
        &[b"SADD", b"a", b"x"],
        &[b"SMOVE", b"a", b"b", b"x"],
        &[b"SADD", b"independent", b"y"],
        &[b"SMOVE", b"b", b"c", b"x"],
        &[b"SUNION", b"c"],
        &[b"SCARD", b"independent"],
    ];
    c.command(&[b"MULTI"]).unwrap();
    for args in queue {
        assert_eq!(c.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        c.command(&[b"EXEC"]).unwrap(),
        b"*6\r\n:1\r\n:1\r\n:1\r\n:1\r\n*1\r\n$1\r\nx\r\n:1\r\n"
    );
}

#[test]
fn unrelated_wrong_type_does_not_abort_the_batch_or_hide_a_later_replacement() {
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    c.command(&[b"SET", b"x", b"foo"]).unwrap();
    c.command(&[b"MULTI"]).unwrap();
    let queue: &[&[&[u8]]] = &[
        &[b"SADD", b"s", b"new"],
        &[b"SADD", b"x", b"bar"],
        &[b"GET", b"x"],
        &[b"DEL", b"x"],
        &[b"SADD", b"x", b"bar"],
        &[b"SCARD", b"s"],
        &[b"SISMEMBER", b"x", b"bar"],
    ];
    for args in queue {
        assert_eq!(c.command(args).unwrap(), b"+QUEUED\r\n");
    }
    let reply = String::from_utf8(c.command(&[b"EXEC"]).unwrap()).unwrap();
    assert!(reply.starts_with("*7\r\n:1\r\n-WRONGTYPE "), "{reply}");
    assert!(
        reply.ends_with("$3\r\nfoo\r\n:1\r\n:1\r\n:1\r\n:1\r\n"),
        "{reply}"
    );
}

#[cfg(feature = "search")]
#[test]
fn indexed_scope_preserves_resident_members_across_errors_databases_and_replacement() {
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    let members: Vec<_> = (0_u32..512).map(u32::to_be_bytes).collect();
    let mut init: Vec<&[u8]> = vec![b"SADD", b"s"];
    init.extend(members.iter().map(|m| m.as_slice()));
    assert_eq!(c.command(&init).unwrap(), b":512\r\n");
    assert_eq!(c.command(&[b"SADD", b"s", &members[0]]).unwrap(), b":0\r\n");
    assert_eq!(
        c.command(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"field",
            b"TAG"
        ])
        .unwrap(),
        b"+OK\r\n"
    );
    for rebuild in [false, true] {
        assert_eq!(c.command(&[b"WATCH", b"s"]).unwrap(), b"+OK\r\n");
        c.command(&[b"MULTI"]).unwrap();
        let queue: &[&[&[u8]]] = if rebuild {
            &[
                &[b"DEL", b"s"],
                &[b"SADD", b"s", b"only"],
                &[b"HSET", b"doc:a", b"field", b"y"],
                &[b"SCARD", b"s"],
            ]
        } else {
            &[
                &[b"SADD", b"s", b"x"],
                &[b"GET", b"s"],
                &[b"SET", b"s", b"bad", b"NX"],
                &[b"HSET", b"doc:a", b"field", b"x"],
                &[b"SELECT", b"1"],
                &[b"SET", b"s", b"str"],
                &[b"SELECT", b"0"],
                &[b"SCARD", b"s"],
            ]
        };
        for cmd in queue {
            assert_eq!(c.command(cmd).unwrap(), b"+QUEUED\r\n");
        }
        let reply = String::from_utf8(c.command(&[b"EXEC"]).unwrap()).unwrap();
        if rebuild {
            assert_eq!(reply, "*4\r\n:1\r\n:1\r\n:0\r\n:1\r\n");
            assert_eq!(c.command(&[b"SISMEMBER", b"s", b"x"]).unwrap(), b":0\r\n");
        } else {
            assert!(
                reply.starts_with("*8\r\n:1\r\n-WRONGTYPE ")
                    && reply.ends_with("$-1\r\n:1\r\n+OK\r\n+OK\r\n+OK\r\n:513\r\n"),
                "{reply}"
            );
            assert_eq!(c.command(&[b"SISMEMBER", b"s", b"x"]).unwrap(), b":1\r\n");
        }
        let query: &[u8] = if rebuild {
            b"@field:{y}"
        } else {
            b"@field:{x}"
        };
        assert_eq!(
            c.command(&[b"FT.SEARCH", b"idx", query, b"NOCONTENT"])
                .unwrap(),
            b"*2\r\n:1\r\n$5\r\ndoc:a\r\n"
        );
    }
    c.command(&[b"SELECT", b"1"]).unwrap();
    assert_eq!(c.command(&[b"GET", b"s"]).unwrap(), b"$3\r\nstr\r\n");
}

#[test]
fn mixed_exec_registers_stream_maintenance_for_byte_rows() {
    use nazo_state::native::{Native, NativeBackend};
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    let queue: &[&[&[u8]]] = &[
        &[b"SADD", b"set", b"member"],
        &[b"XADD", b"stream", b"1-0", b"f", b"first"],
        &[
            b"XCFGSET",
            b"stream",
            b"IDMP-DURATION",
            b"600",
            b"IDMP-MAXSIZE",
            b"8",
        ],
        &[b"XIDMPRECORD", b"stream", b"producer", b"chosen", b"1-0"],
    ];
    c.command(&[b"MULTI"]).unwrap();
    for cmd in queue {
        assert_eq!(c.command(cmd).unwrap(), b"+QUEUED\r\n");
    }
    let reply = c.command(&[b"EXEC"]).unwrap();
    assert!(!reply.windows(4).any(|s| s == b"-ERR"), "{reply:?}");
    // The embedded tick may already have advanced the one-second producer
    // maintenance clock before EXEC registered the stream.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        db.native_sweep_subexpiry(64).unwrap();
        let remaining = Native::new(&db)
            .visit_xinfo_stream(b"stream", |info| {
                assert_eq!(info.producer.added, 1);
                Ok(info.producer.entries)
            })
            .unwrap();
        if remaining == 0 {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "stream was never scheduled"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

#[cfg(feature = "search")]
#[test]
fn indexed_scope_moves_to_compact_peer_and_queries_only_documents() {
    let db = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&db);
    let mut c = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        c.command(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"field",
            b"TAG"
        ])
        .unwrap(),
        b"+OK\r\n"
    );
    let names: Vec<_> = (0_u32..256).map(u32::to_be_bytes).collect();
    let mut init: Vec<&[u8]> = vec![b"SADD", b"doc:set"];
    init.extend(names.iter().map(|m| m.as_slice()));
    assert_eq!(c.command(&init).unwrap(), b":256\r\n");
    assert_eq!(
        c.command(&[b"SADD", b"doc:set", &names[0]]).unwrap(),
        b":0\r\n"
    );
    assert_eq!(c.command(&[b"SADD", b"dst", b"other"]).unwrap(), b":1\r\n");
    c.command(&[b"MULTI"]).unwrap();
    let cmds: &[&[&[u8]]] = &[
        &[b"SMOVE", b"doc:set", b"dst", &names[0]],
        &[b"SCARD", b"doc:set"],
        &[b"SCARD", b"dst"],
        &[b"HSET", b"doc:b", b"field", b"ok"],
        &[b"FT.SEARCH", b"idx", b"@field:{ok}", b"NOCONTENT"],
    ];
    for cmd in cmds {
        assert_eq!(c.command(cmd).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        c.command(&[b"EXEC"]).unwrap(),
        b"*5\r\n:1\r\n:255\r\n:2\r\n:1\r\n*2\r\n:1\r\n$5\r\ndoc:b\r\n"
    );
    assert_eq!(
        c.command(&[b"SISMEMBER", b"dst", &names[0]]).unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        c.command(&[b"SISMEMBER", b"doc:set", &names[0]]).unwrap(),
        b":0\r\n"
    );
}

#[cfg(feature = "json")]
#[test]
fn json_batch_reads_count_positions_and_writes_count_distinct_keys() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    let mut get = vec![b"JSON.MGET".as_slice()];
    get.extend(std::iter::repeat_n(
        b"missing".as_slice(),
        nazo_state::MAX_READ_KEYS,
    ));
    get.push(b"$");
    let nils = [
        format!("*{}\r\n", nazo_state::MAX_READ_KEYS).into_bytes(),
        b"$-1\r\n".repeat(nazo_state::MAX_READ_KEYS),
    ]
    .concat();
    assert_eq!(c.command(&get).unwrap(), nils);
    assert_eq!(c.request(&family_contract::frame(&get)).unwrap(), nils);
    get.insert(1, b"extra");
    assert_eq!(c.command(&get).unwrap(), b"-ERR too many keys\r\n");
    *get.last_mut().unwrap() = b"$[";
    let invalid_path = c.command(&[b"JSON.MGET", b"x", b"$["]).unwrap();
    assert_eq!(
        c.request(&family_contract::frame(&get)).unwrap(),
        invalid_path
    );

    let keys: Vec<_> = (0..=nazo_state::MAX_WRITE_KEYS)
        .map(|i| i.to_string())
        .collect();
    let mut set = vec![b"JSON.MSET".as_slice()];
    for key in &keys {
        set.extend([key.as_bytes(), b"$", b"1"]);
    }
    assert_eq!(c.command(&set).unwrap(), b"-ERR too many keys\r\n");
    assert_eq!(c.command(&[b"DBSIZE"]).unwrap(), b":0\r\n");
    let last = set.len() - 3;
    set[last..].copy_from_slice(&[b"0", b"$", b"2"]);
    assert_eq!(
        c.request(&family_contract::frame(&set)).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(c.command(&[b"JSON.GET", b"0"]).unwrap(), b"$1\r\n2\r\n");
}

#[cfg(feature = "json")]
#[test]
fn legacy_json_path_misses_are_errors_only_for_single_document_reads() {
    let memory = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&memory);
    let mut c = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        c.command(&[b"JSON.SET", b"doc", b"$", b"{}"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[b"JSON.GET", b"doc", b".x"]).unwrap(),
        b"-ERR Path does not exist\r\n"
    );
    assert_eq!(
        c.command(&[b"JSON.MGET", b"doc", b"absent", b".x"])
            .unwrap(),
        b"*2\r\n$-1\r\n$-1\r\n"
    );
    assert_eq!(
        c.command(&[b"JSON.MGET", b"doc", b"absent", b"$.x"])
            .unwrap(),
        b"*2\r\n$2\r\n[]\r\n$-1\r\n"
    );
}

#[cfg(feature = "probabilistic")]
#[test]
fn sketch_commands_keep_their_distinct_replies_for_an_incompatible_key() {
    let memory = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&memory);
    let mut c = runtime.connect(RespVersion::Resp2);
    assert_eq!(c.command(&[b"SET", b"x", b"value"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        c.command(&[b"CF.MEXISTS", b"x", b"a", b"b"]).unwrap(),
        b"*2\r\n:0\r\n:0\r\n"
    );
    assert_eq!(
        c.command(&[b"CF.DEBUG", b"x"]).unwrap(),
        b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n"
    );
    assert_eq!(
        c.command(&[b"CMS.INITBYDIM", b"x", b"8", b"2"]).unwrap(),
        b"-CMS: key already exists\r\n"
    );
}
