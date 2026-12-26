use super::{RespVersion, Server, frame, message};
use std::{io::Write, net::TcpStream};

fn request(peer: &mut TcpStream, args: &[&[u8]]) -> Vec<u8> {
    peer.write_all(&frame(args)).unwrap();
    message(peer, RespVersion::Resp2)
}

#[test]
fn scripting_cross_database_transfer_keeps_source_selection_and_observes_destination() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    assert_eq!(req(&[b"SET", b"a", b"value"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"#!lua flags=global-scope\nreturn redis.call('COPY',KEYS[1],KEYS[1],'DB',1)",
            b"1",
            b"a"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"GET", b"a"]), b"$5\r\nvalue\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"#!lua flags=global-scope\nreturn redis.call('MOVE',KEYS[1],1)",
            b"1",
            b"a"
        ]),
        b":0\r\n"
    );
    assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
    assert_eq!(req(&[b"GET", b"a"]), b"$5\r\nvalue\r\n");
    assert_eq!(req(&[b"DEL", b"a"]), b":1\r\n");
    assert_eq!(req(&[b"SELECT", b"0"]), b"+OK\r\n");
    assert_eq!(
        req(&[
            b"EVAL",
            b"#!lua flags=global-scope\nreturn redis.call('MOVE',KEYS[1],1)",
            b"1",
            b"a"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"GET", b"a"]), b"$-1\r\n");
    assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
    assert_eq!(req(&[b"GET", b"a"]), b"$5\r\nvalue\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_schema_delete_requires_every_affected_document_to_be_declared() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"t",
            b"TEXT",
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", b"doc:1", b"t", b"word"]), b":1\r\n");
    let denied = req(&[
        b"EVAL",
        b"redis.call('SET',KEYS[1],'prior'); return redis.call('FT.DROPINDEX','idx','DD')",
        b"1",
        b"prior",
    ]);
    assert!(
        denied.starts_with(b"-ERR script accessed an undeclared key"),
        "{denied:?}"
    );
    assert_eq!(req(&[b"GET", b"prior"]), b"$5\r\nprior\r\n");
    assert_eq!(req(&[b"HGET", b"doc:1", b"t"]), b"$4\r\nword\r\n");
    assert_eq!(
        req(&[b"FT.SEARCH", b"idx", b"word", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:1\r\n"
    );
    assert_eq!(
        req(&[
            b"EVAL",
            b"return redis.call('FT.DROPINDEX','idx','DD')",
            b"1",
            b"doc:1",
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"EXISTS", b"doc:1"]), b":0\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_legacy_document_accepts_large_native_edits() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"t",
            b"TEXT",
        ]),
        b"+OK\r\n"
    );
    let old = vec![b'x'; 700_000];
    let addition = vec![b'y'; 500_000];
    assert_eq!(req(&[b"HSET", b"doc:1", b"t", &old]), b":1\r\n");
    let reply = req(&[
        b"EVAL",
        b"redis.call('SET',KEYS[2],'prior');return redis.call('FT.ADD','idx',KEYS[1],1,'REPLACE','PARTIAL','FIELDS','extra',ARGV[1])",
        b"2", b"doc:1", b"prior", &addition,
    ]);
    assert_eq!(reply, b"+OK\r\n");
    assert_eq!(req(&[b"HSTRLEN", b"doc:1", b"t"]), b":700000\r\n");
    assert_eq!(req(&[b"HSTRLEN", b"doc:1", b"extra"]), b":500000\r\n");
    assert_eq!(req(&[b"GET", b"prior"]), b"$5\r\nprior\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_index_refresh_sees_large_scoped_snapshots() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    assert_eq!(
        req(&[
            b"FT.CREATE",
            b"idx",
            b"ON",
            b"HASH",
            b"PREFIX",
            b"1",
            b"doc:",
            b"SCHEMA",
            b"t",
            b"TEXT",
        ]),
        b"+OK\r\n"
    );
    assert_eq!(req(&[b"HSET", b"doc:1", b"t", b"word"]), b":1\r\n");
    // Unrelated rows must not make the scoped query fail.
    for begin in (0..16_448).step_by(64) {
        let keys: Vec<_> = (begin..begin + 64)
            .map(|i| format!("unrelated:{i}"))
            .collect();
        let mut args = vec![b"MSET".as_slice()];
        for key in &keys {
            args.extend([key.as_bytes(), b"v"]);
        }
        assert_eq!(req(&args), b"+OK\r\n");
    }
    let reply = req(&[
        b"EVAL",
        b"redis.call('SET',KEYS[1],'prior');return redis.call('FT.SEARCH','idx','word','NOCONTENT')",
        b"1", b"prior",
    ]);
    assert_eq!(reply, b"*2\r\n:1\r\n$5\r\ndoc:1\r\n");
    assert_eq!(req(&[b"GET", b"prior"]), b"$5\r\nprior\r\n");
    assert_eq!(
        req(&[b"FT.SEARCH", b"idx", b"word", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:1\r\n"
    );
}

#[cfg(all(feature = "search", feature = "replication"))]
#[test]
fn scripting_catalog_only_effects_preserve_live_replication_history() {
    let primary = Server::start(None);
    let replica = Server::start(None);
    let mut writer = primary.connect();
    let mut reader = replica.connect();
    let mut src = |args: &[&[u8]]| request(&mut writer, args);
    let mut dst = |args: &[&[u8]]| request(&mut reader, args);
    let port = primary.address.port().to_string();
    assert_eq!(src(&[b"SET", b"seed", b"1"]), b"+OK\r\n");
    assert_eq!(
        dst(&[b"REPLICAOF", b"127.0.0.1", port.as_bytes()]),
        b"+OK\r\n"
    );
    let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while dst(&[b"GET", b"seed"]) != b"$1\r\n1\r\n" {
        assert!(std::time::Instant::now() < until, "replica did not sync");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    fn history(reply: &[u8]) -> String {
        String::from_utf8_lossy(reply)
            .lines()
            .find_map(|line| line.strip_prefix("master_replid:"))
            .expect("primary replication id")
            .to_owned()
    }
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    let initial = history(&src(&[b"INFO", b"replication"]));
    assert_eq!(
        src(&[b"EVAL", b"return redis.call('FT.CREATE','idx','ON','HASH','PREFIX',1,'doc:','SCHEMA','title','TEXT')", b"0"]),
        b"+OK\r\n"
    );
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(history(&src(&[b"INFO", b"replication"])), initial);
    assert_eq!(dst(&[b"FT._LIST"]), b"*1\r\n+idx\r\n");
    let library = b"#!lua name=cat_only\nredis.register_function('alias_write',function()return redis.call('FT.ALIASADD','alias','idx')end)";
    assert_eq!(src(&[b"FUNCTION", b"LOAD", library]), b"$8\r\ncat_only\r\n");
    assert_eq!(src(&[b"FCALL", b"alias_write", b"0"]), b"+OK\r\n");
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(history(&src(&[b"INFO", b"replication"])), initial);
    assert_eq!(src(&[b"MULTI"]), b"+OK\r\n");
    assert_eq!(
        src(&[
            b"EVAL",
            b"return redis.call('FT.DICTADD','words','word')",
            b"0"
        ]),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        src(&[b"HSET", b"doc:1", b"title", b"hello"]),
        b"+QUEUED\r\n"
    );
    assert_eq!(src(&[b"EXEC"]), b"*2\r\n:1\r\n:1\r\n");
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(history(&src(&[b"INFO", b"replication"])), initial);
    assert_eq!(
        dst(&[b"FT.DICTDUMP", b"words"]),
        src(&[b"FT.DICTDUMP", b"words"])
    );
    assert_eq!(
        dst(&[b"FT.SEARCH", b"alias", b"hello", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:1\r\n"
    );
    assert_eq!(
        src(&[
            b"EVAL",
            b"return redis.call('FT.DROPINDEX','idx','DD')",
            b"1",
            b"doc:1"
        ]),
        b"+OK\r\n"
    );
    assert_eq!(src(&[b"WAIT", b"1", b"3000"]), b":1\r\n");
    assert_eq!(history(&src(&[b"INFO", b"replication"])), initial);
    assert_eq!(dst(&[b"EXISTS", b"doc:1"]), b":0\r\n");
    assert_eq!(dst(&[b"FT._LIST"]), b"*0\r\n");
}

#[test]
fn scripting_transfers_wake_destination_database_after_commit() {
    for mode in [None, Some("sync")] {
        let directory = super::Directory::new();
        let server = Server::start_mode(mode.map(|_| directory.0.as_path()), mode);
        let mut source = server.connect();
        let mut req = |args: &[&[u8]]| request(&mut source, args);
        assert_eq!(req(&[b"SELECT", b"2"]), b"+OK\r\n");
        for (kind, key) in [
            (0, b"wire".as_slice()),
            (1, b"script"),
            (2, b"exec-script"),
            (3, b"exec-native"),
        ] {
            assert_eq!(req(&[b"RPUSH", key, b"item"]), b":1\r\n");
            let mut blocked = server.connect();
            assert_eq!(request(&mut blocked, &[b"SELECT", b"3"]), b"+OK\r\n");
            blocked.write_all(&frame(&[b"BLPOP", key, b"3"])).unwrap();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                if req(&[b"CLIENT", b"LIST"])
                    .windows(b"flags=b".len())
                    .any(|w| w == b"flags=b")
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < until,
                    "destination waiter not registered"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            match kind {
                0 => assert_eq!(req(&[b"COPY", key, key, b"DB", b"3"]), b":1\r\n"),
                1 => assert_eq!(
                    req(&[
                        b"EVAL",
                        b"#!lua flags=global-scope\nreturn redis.call('MOVE',KEYS[1],3)",
                        b"1",
                        key
                    ]),
                    b":1\r\n"
                ),
                2 | 3 => {
                    assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
                    let reply = if kind == 2 {
                        req(&[
                            b"EVAL",
                            b"#!lua flags=global-scope\nreturn redis.call('COPY',KEYS[1],KEYS[1],'DB',3)",
                            b"1",
                            key,
                        ])
                    } else {
                        req(&[b"COPY", key, key, b"DB", b"3"])
                    };
                    assert_eq!(reply, b"+QUEUED\r\n");
                    assert_eq!(req(&[b"EXEC"]), b"*1\r\n:1\r\n");
                }
                _ => unreachable!(),
            }
            let mut expected = format!("*2\r\n${}\r\n", key.len()).into_bytes();
            expected.extend_from_slice(key);
            expected.extend_from_slice(b"\r\n$4\r\nitem\r\n");
            assert_eq!(message(&mut blocked, RespVersion::Resp2), expected);
            assert_eq!(
                req(&[b"LLEN", key]),
                if kind == 1 { b":0\r\n" } else { b":1\r\n" }
            );
        }
    }
}

#[cfg(feature = "search")]
#[test]
fn scripting_catalog_image_can_exceed_one_mib() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    let mut words = Vec::new();
    for i in 0..90 {
        let mut word = format!("{i:03}").into_bytes();
        word.resize(4096, b'x');
        words.push(word);
    }
    // Raw input is <1 MiB, but the catalog uses an array of byte values
    // and its actual serialized length would exceed 1 MiB.
    let mut args = vec![
        b"EVAL".as_slice(),
        b"return redis.pcall('FT.DICTADD','large',table.unpack(ARGV))",
        b"0",
    ];
    args.extend(words.iter().map(Vec::as_slice));
    let reply = req(&args);
    assert_eq!(reply, b":90\r\n");
    assert!(req(&[b"FT.DICTDUMP", b"large"]).starts_with(b"*90\r\n"));
    assert_eq!(req(&[b"FT.DICTADD", b"large", b"valid"]), b":1\r\n");
}

#[test]
fn scripting_getdel_returns_the_complete_bulk_across_the_old_frame_boundary() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    let library = b"#!lua name=boundary\nredis.register_function('take',function(keys) return redis.call('GETDEL',keys[1]) end)";
    assert_eq!(req(&[b"FUNCTION", b"LOAD", library]), b"$8\r\nboundary\r\n");
    let eval = [
        b"EVAL".as_slice(),
        b"local v=redis.call('GETDEL',KEYS[1]);return v",
        b"1",
        b"payload",
    ];
    let call = [b"FCALL".as_slice(), b"take", b"1", b"payload"];
    for n in [1_048_564, 1_048_565, 1_048_576, 1_048_577] {
        let value = vec![0xab; n];
        for (args, queued) in [(&eval, false), (&call, false), (&eval, true), (&call, true)] {
            assert_eq!(req(&[b"SET", b"payload", &value]), b"+OK\r\n");
            let mut expected = Vec::new();
            let result = if queued {
                expected.extend_from_slice(b"*1\r\n");
                assert_eq!(req(&[b"MULTI"]), b"+OK\r\n");
                assert_eq!(req(args), b"+QUEUED\r\n");
                req(&[b"EXEC"])
            } else {
                req(args)
            };
            write!(expected, "${n}\r\n").unwrap();
            expected.extend_from_slice(&value);
            expected.extend_from_slice(b"\r\n");
            assert!(
                result == expected,
                "n={n} queued={queued} got {:?}",
                String::from_utf8_lossy(&result[..result.len().min(120)])
            );
            assert_eq!(req(&[b"EXISTS", b"payload"]), b":0\r\n");
        }
    }
}

#[test]
fn scripting_set_work_uses_the_same_native_operations_as_tcp() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    let members: Vec<_> = (0..16_385).map(|i| i.to_string()).collect();
    let mut args = vec![b"SADD".as_slice(), b"set"];
    args.extend(members.iter().map(String::as_bytes));
    assert_eq!(req(&args), b":16385\r\n");
    let all = req(&[
        b"EVAL_RO",
        b"return redis.call('SMEMBERS',KEYS[1])",
        b"1",
        b"set",
    ]);
    assert!(all.starts_with(b"*16385\r\n"));
    assert_eq!(all.iter().filter(|&&b| b == b'\n').count(), 1 + 2 * 16_385);
    for script in [
        b"return redis.call('SINTERCARD',1,KEYS[1])".as_slice(),
        b"return #redis.call('SMEMBERS',KEYS[1])",
    ] {
        let r = req(&[b"EVAL", script, b"1", b"set"]);
        assert_eq!(String::from_utf8_lossy(&r), ":16385\r\n");
    }
    assert_eq!(
        req(&[
            b"EVAL",
            b"redis.call('SPOP',KEYS[1]);return redis.call('SCARD',KEYS[1])",
            b"1",
            b"set"
        ]),
        b":16384\r\n"
    );
}

#[test]
fn scripting_vm_failures_release_rows_and_keep_completed_writes() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    for failure in [
        "error('stop')",
        "while true do end",
        "local s='12345678';for i=1,24 do s=s..s end;return #s",
    ] {
        let source = format!("redis.call('SET',KEYS[1],'prefix');{failure}");
        let reply = req(&[b"EVAL", source.as_bytes(), b"1", b"lock"]);
        assert!(reply.starts_with(b"-"), "{reply:?}");
        assert_eq!(req(&[b"GET", b"lock"]), b"$6\r\nprefix\r\n");
        assert_eq!(
            req(&[b"EVAL", b"return redis.call('DEL',KEYS[1])", b"1", b"lock"]),
            b":1\r\n"
        );
    }
}

#[test]
fn scripting_native_visits_keep_binary_boundaries_across_the_function_worker() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, args);
    assert_eq!(req(&[b"RPUSH", b"l", b"x", b"", b"a\0b"]), b":3\r\n");
    assert_eq!(req(&[b"SADD", b"s", b"", b"a\0b"]), b":2\r\n");
    assert_eq!(req(&[b"HSET", b"h", b"", b"a\0b"]), b":1\r\n");
    let body = br#"redis.setresp(3)
        local list = redis.call('LRANGE', KEYS[1], -2, -1)
        local members = redis.call('SMEMBERS', KEYS[2]).set
        local fields = redis.call('HGETALL', KEYS[3]).map
        assert(members[list[1]] and members[list[2]])
        assert(fields[list[1]] == list[2])
        return list"#;
    let library = [
        b"#!lua name=visits\nredis.register_function('visit', function(KEYS,ARGV) ".as_slice(),
        body,
        b" end)",
    ]
    .concat();
    assert_eq!(req(&[b"FUNCTION", b"LOAD", &library]), b"$6\r\nvisits\r\n");
    for (verb, script) in [(b"EVAL".as_slice(), body.as_slice()), (b"FCALL", b"visit")] {
        assert_eq!(
            req(&[verb, script, b"3", b"l", b"s", b"h"]),
            b"*2\r\n$0\r\n\r\n$3\r\na\0b\r\n"
        );
    }
}

#[test]
fn script_access_set_preserves_vm_key_order_and_duplicates() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let library = b"#!lua name=declared\nredis.register_function('ordered', function(keys, args) return keys end)";
    assert_eq!(
        request(&mut peer, &[b"FUNCTION", b"LOAD", library]),
        b"$8\r\ndeclared\r\n"
    );
    for (verb, body) in [
        (b"EVAL".as_slice(), b"return KEYS".as_slice()),
        (b"FCALL", b"ordered"),
    ] {
        assert_eq!(
            request(&mut peer, &[verb, body, b"3", b"z", b"a", b"z"]),
            frame(&[b"z", b"a", b"z"])
        );
    }
}

#[test]
fn eval_and_evalsha_report_the_same_script_identity() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let source = b"error('identity')";
    let id = b"68d6f00b7e4b0d76e67d98c348c05eaffd78fd1c";
    let error = request(&mut peer, &[b"EVAL", source, b"0"]);
    assert!(error.starts_with(b"-ERR "));
    assert!(error.windows(id.len()).any(|part| part == id));
    assert_eq!(
        request(&mut peer, &[b"EVALSHA", &id.to_ascii_uppercase(), b"0"]),
        error
    );
}
