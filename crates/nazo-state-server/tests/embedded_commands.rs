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
    let mut args = vec![b"LPUSH".as_slice(), b"many".as_slice()];
    args.extend((0..200).map(|_| b"value".as_slice()));
    assert_eq!(conn.command(&args).unwrap(), b":200\r\n");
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
