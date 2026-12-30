use super::{RespVersion, Server, expect, hello, request};

#[test]
fn probabilistic_capability_inventory_matches_its_documented_module() {
    let expected = super::documented_commands("bf");
    assert_eq!(expected.len(), 52);
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        super::assert_inventory(&mut socket, version, b"bf", &expected, |_| {
            cfg!(feature = "probabilistic")
        });
        super::assert_modules(
            &mut socket,
            version,
            &[(b"bf", cfg!(feature = "probabilistic"))],
        );
        let reply = request(
            &mut socket,
            version,
            &[b"TOPK._ADD_SEEDED", b"hidden", b"1", b"member"],
        );
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    }
}

#[test]
fn probabilistic_capability_keeps_hyperloglog_sorted_merges_and_search_numeric_fields() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(
        &mut socket,
        &[
            &[b"PFADD", b"hll", b"a", b"b", b"a"],
            &[b"PFCOUNT", b"hll"],
            &[b"ZADD", b"first", b"1", b"a"],
            &[b"ZADD", b"second", b"2", b"a"],
            &[b"MULTI"],
            &[b"ZUNIONSTORE", b"merged", b"2", b"first", b"second"],
            &[b"EXEC"],
            &[b"ZSCORE", b"merged", b"a"],
        ],
        b":1\r\n:2\r\n:1\r\n:1\r\n+OK\r\n+QUEUED\r\n*1\r\n:1\r\n$1\r\n3\r\n",
    );
    #[cfg(feature = "search")]
    expect(
        &mut socket,
        &[
            &[
                b"FT.CREATE",
                b"numbers",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"n",
                b"NUMERIC",
            ],
            &[b"HSET", b"doc:1", b"n", b"3"],
            &[b"FT.SEARCH", b"numbers", b"@n:[2 4]", b"NOCONTENT"],
        ],
        b"+OK\r\n:1\r\n*2\r\n:1\r\n$5\r\ndoc:1\r\n",
    );
}

#[cfg(feature = "probabilistic")]
#[test]
fn filter_reads_validate_arity_before_lookup_and_keep_pipeline_framing() {
    use std::io::Write;

    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let server = Server::start(None);
        let mut socket = server.connect();
        hello(&mut socket, version);
        let (yes, no) = match version {
            RespVersion::Resp2 => (b":1\r\n", b":0\r\n"),
            RespVersion::Resp3 => (b"#t\r\n", b"#f\r\n"),
        };
        assert_eq!(
            request(&mut socket, version, &[b"SET", b"str", b"value"]),
            b"+OK\r\n"
        );
        for (add, exists, multi, key) in [
            ("BF.ADD", "BF.EXISTS", "BF.MEXISTS", "bloom"),
            ("CF.ADD", "CF.EXISTS", "CF.MEXISTS", "cuckoo"),
        ] {
            assert_eq!(
                request(
                    &mut socket,
                    version,
                    &[add.as_bytes(), key.as_bytes(), b"a"]
                ),
                yes
            );
            for target in [key, "str", "absent"] {
                let hit = if target == key { yes } else { no };
                let target = target.as_bytes();
                for verb in [exists, "CF.COUNT"] {
                    let mut packet = super::frame(&[verb.as_bytes(), target, b"a", b"b"]);
                    packet.extend(super::frame(&[b"PING"]));
                    socket.write_all(&packet).unwrap();
                    let name = verb.to_ascii_lowercase();
                    assert_eq!(
                        super::message(&mut socket, version),
                        format!("-ERR wrong number of arguments for '{name}' command\r\n")
                            .as_bytes()
                    );
                    assert_eq!(super::message(&mut socket, version), b"+PONG\r\n");
                }
                assert_eq!(
                    request(&mut socket, version, &[exists.as_bytes(), target, b"a"]),
                    hit
                );
                assert_eq!(
                    request(&mut socket, version, &[b"CF.COUNT", target, b"a"]),
                    if target == b"cuckoo" {
                        b":1\r\n"
                    } else {
                        b":0\r\n"
                    }
                );
                for members in [1, 1024] {
                    let mut command = vec![multi.as_bytes(), target];
                    command.resize(members + 2, b"a");
                    let mut expected = format!("*{members}\r\n").into_bytes();
                    expected.extend(hit.repeat(members));
                    expect(
                        &mut socket,
                        &[&command, &[b"PING"]],
                        &[expected.as_slice(), b"+PONG\r\n"].concat(),
                    );
                }
            }
        }
    }
}

#[cfg(feature = "probabilistic")]
#[test]
fn filter_insert_options_preserve_family_errors_and_member_boundaries() {
    let server = Server::start(None);
    let mut socket = server.connect();
    for (verb, key, unknown) in [
        ("BF.INSERT", "bloom", "-ERR unknown argument received\r\n"),
        ("CF.INSERTNX", "cuckoo", "-ERR unknown argument\r\n"),
    ] {
        let (verb, key) = (verb.as_bytes(), key.as_bytes());
        let mut ask = |args: &[&[u8]]| request(&mut socket, RespVersion::Resp2, args);
        assert_eq!(
            ask(&[verb, key, b"NOCREATE", b"ITEMS", b"a"]),
            b"-ERR not found\r\n"
        );
        assert_eq!(
            ask(&[verb, key, b"NOCREATE", b"CAPACITY"]),
            unknown.as_bytes()
        );
        assert_eq!(ask(&[verb, key, b"UNKNOWN", b"ITEMS"]), unknown.as_bytes());
        assert_eq!(
            ask(&[verb, key, b"CAPACITY", b"32"]),
            b"-ERR no items to insert\r\n"
        );
        assert_eq!(ask(&[verb, key, b"CAPACITY", b"32", b"ITEMS"]), b"*0\r\n");
        assert_eq!(
            ask(&[
                verb,
                key,
                b"NOCREATE",
                b"CAPACITY",
                b"32",
                b"CAPACITY",
                b"64",
                b"ITEMS",
                b"a",
                b"a"
            ]),
            b"*2\r\n:1\r\n:0\r\n"
        );
    }
    expect(
        &mut socket,
        &[
            &[
                b"BF.INSERT",
                b"bf",
                b"ERROR",
                b"0.01",
                b"EXPANSION",
                b"2",
                b"NONSCALING",
                b"ITEMS",
                b"a",
            ],
            &[b"CF.INSERT", b"cf", b"ERROR", b"0.01", b"ITEMS", b"a"],
        ],
        b"*1\r\n:1\r\n-ERR unknown argument\r\n",
    );
}

#[cfg(not(feature = "probabilistic"))]
#[test]
fn probabilistic_capability_absence_rejects_each_family_and_execution_entry() {
    let server = Server::start(None);
    let mut socket = server.connect();
    let commands: &[&[&[u8]]] = &[
        &[b"BF.ADD", b"blocked", b"member"],
        &[b"CF.ADD", b"blocked", b"member"],
        &[b"CMS.INITBYDIM", b"blocked", b"16", b"3"],
        &[b"TOPK.RESERVE", b"blocked", b"3"],
        &[b"TDIGEST.CREATE", b"blocked"],
    ];
    for command in commands {
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        let unavailable = reply;
        expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert_eq!(reply, unavailable);
        let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
        assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
        let mut script: Vec<&[u8]> = vec![b"EVAL", b"return redis.call(table.unpack(ARGV))", b"0"];
        script.extend_from_slice(command);
        let reply = request(&mut socket, RespVersion::Resp2, &script);
        assert!(reply.starts_with(b"-ERR"), "{reply:?}");

        let expected = if cfg!(feature = "lua") {
            b"-ERR Unknown Redis command called from script".as_slice()
        } else {
            b"-ERR unknown command 'EVAL'"
        };
        assert!(reply.starts_with(expected), "{reply:?}");
    }
    expect(
        &mut socket,
        &[&[b"EXISTS", b"blocked"], &[b"PING"]],
        b":0\r\n+PONG\r\n",
    );
}
