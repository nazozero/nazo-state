use super::{Directory, Frame, Limits, RespVersion, Server, decode, expect, frame, hello, message};
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::EmbeddedCommands;
use std::{collections::BTreeMap, io::Write, net::TcpStream};

fn request(socket: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    socket.write_all(&frame(args)).unwrap();
    message(socket, version)
}

#[test]
fn lua_capability_discovery_and_configuration_match_compiled_commands() {
    let docs: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../src/commands/documentation.json")).unwrap();
    let catalog: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../src/commands/catalog.json")).unwrap();
    let scripts: Vec<_> = docs
        .iter()
        .filter(|(_, row)| row["group"] == "scripting")
        .map(|(name, _)| name)
        .collect();
    assert!(!scripts.is_empty());
    let expected_top = catalog
        .keys()
        .filter(|name| !name.contains('|') && (cfg!(feature = "lua") || !scripts.contains(name)))
        .filter(|name| {
            cfg!(feature = "replication")
                || !matches!(
                    name.as_str(),
                    "failover" | "psync" | "replconf" | "replicaof" | "slaveof" | "sync"
                )
        })
        .filter(|name| {
            cfg!(feature = "cluster")
                || !matches!(
                    name.as_str(),
                    "cluster"
                        | "asking"
                        | "readonly"
                        | "readwrite"
                        | "search.clusterinfo"
                        | "search.clusterrefresh"
                )
        })
        .filter(|name| match docs[*name]["module"].as_str() {
            Some("vectorset") => cfg!(feature = "vector"),
            Some("timeseries") => cfg!(feature = "timeseries"),
            Some("bf") => cfg!(feature = "probabilistic"),
            Some("ReJSON") => cfg!(feature = "json"),
            Some("search") => cfg!(feature = "search"),
            _ => true,
        })
        .count();
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        assert_eq!(
            request(&mut peer, version, &[b"COMMAND", b"COUNT"]),
            format!(":{expected_top}\r\n").as_bytes()
        );
        for name in &scripts {
            let reply = request(&mut peer, version, &[b"COMMAND", b"INFO", name.as_bytes()]);
            let decoded = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0;
            let Frame::Array(rows) = decoded else {
                panic!("COMMAND INFO array: {decoded:?}")
            };
            assert_eq!(rows.len(), 1);
            if cfg!(feature = "lua") {
                assert!(matches!(&rows[0], Frame::Array(_)), "{name}: {:?}", rows[0]);
            } else {
                assert!(
                    matches!(&rows[0], Frame::Null | Frame::NullBulk | Frame::NullArray),
                    "{name}: {:?}",
                    rows[0]
                );
            }
        }
        let reply = request(&mut peer, version, &[b"COMMAND", b"DOCS", b"EVAL"]);
        let decoded = decode(&reply, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let count = match decoded {
            Frame::Array(rows) => rows.len() / 2,
            Frame::Map(rows) => rows.len(),
            other => panic!("COMMAND DOCS map: {other:?}"),
        };
        assert_eq!(count, usize::from(cfg!(feature = "lua")));
        for option in [b"lua-time-limit".as_slice(), b"busy-reply-threshold"] {
            let reply = request(&mut peer, version, &[b"CONFIG", b"GET", option]);
            let decoded = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0;
            let pairs = match decoded {
                Frame::Array(rows) => rows
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|row| (row[0].clone(), row[1].clone()))
                    .collect(),
                Frame::Map(rows) => rows,
                other => panic!("CONFIG GET map: {other:?}"),
            };
            if cfg!(feature = "lua") {
                assert_eq!(pairs, [(Frame::Bulk(option), Frame::Bulk(b"5000"))]);
            } else {
                assert!(pairs.is_empty());
                assert!(
                    request(&mut peer, version, &[b"CONFIG", b"SET", option, b"100"])
                        .starts_with(b"-ERR")
                );
            }
        }
        expect(
            &mut peer,
            &[&[b"PING"], &[b"SET", b"plain", b"ok"], &[b"GET", b"plain"]],
            b"+PONG\r\n+OK\r\n$2\r\nok\r\n",
        );
    }
}

#[test]
fn lua_capability_public_dispatch_preserves_atomic_ordinary_commands() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        if cfg!(feature = "lua") {
            expect(
                &mut peer,
                &[
                    &[b"EVAL", b"return 13", b"0"],
                    &[b"EVAL_RO", b"return 14", b"0"],
                ],
                b":13\r\n:14\r\n",
            );
            let source = b"#!lua name=capability\nredis.register_function('capability',function() return 15 end)";
            expect(
                &mut peer,
                &[
                    &[b"FUNCTION", b"LOAD", b"REPLACE", source],
                    &[b"FCALL", b"capability", b"0"],
                ],
                b"$10\r\ncapability\r\n:15\r\n",
            );
        } else {
            for command in [
                vec![b"EVAL".as_slice(), b"return 13", b"0"],
                vec![b"EVAL_RO".as_slice(), b"return 13", b"0"],
                vec![b"EVALSHA".as_slice(), b"missing", b"0"],
                vec![b"EVALSHA_RO".as_slice(), b"missing", b"0"],
                vec![b"FCALL".as_slice(), b"missing", b"0"],
                vec![b"FCALL_RO".as_slice(), b"missing", b"0"],
                vec![b"SCRIPT".as_slice(), b"HELP"],
                vec![b"FUNCTION".as_slice(), b"LIST"],
            ] {
                let reply = request(&mut peer, version, &command);
                assert!(
                    reply.starts_with(b"-ERR unknown command '"),
                    "{command:?}: {reply:?}"
                );
            }
            let unavailable = request(&mut peer, version, &[b"EVAL", b"return 13", b"0"]);
            expect(
                &mut peer,
                &[&[b"MULTI"], &[b"SET", b"never", b"value"]],
                b"+OK\r\n+QUEUED\r\n",
            );
            assert_eq!(
                request(&mut peer, version, &[b"EVAL", b"return 13", b"0"]),
                unavailable
            );
            assert!(request(&mut peer, version, &[b"EXEC"]).starts_with(b"-EXECABORT"));
            expect(&mut peer, &[&[b"EXISTS", b"never"]], b":0\r\n");
        }
        expect(
            &mut peer,
            &[
                &[b"MULTI"],
                &[b"SET", b"ordinary", b"value"],
                &[b"GET", b"ordinary"],
                &[b"EXEC"],
            ],
            b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n+OK\r\n$5\r\nvalue\r\n",
        );
    }
}

fn embedded(service: &EmbeddedCommands<'_>) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut a = service.connect(version);
        let mut b = service.connect(version);
        assert_eq!(
            a.command(&[b"SET", b"embedded", b"\0value\xff"]).unwrap(),
            b"+OK\r\n"
        );
        let reply = a.command(&[b"EVAL", b"return 13", b"0"]).unwrap();
        if cfg!(feature = "lua") {
            assert_eq!(reply, b":13\r\n");
        } else {
            assert!(reply.starts_with(b"-ERR unknown command '"));
        }
        assert_eq!(
            a.command(&[b"GET", b"embedded"]).unwrap(),
            b"$7\r\n\0value\xff\r\n"
        );
        assert_eq!(a.command(&[b"WATCH", b"embedded"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            b.command(&[b"SET", b"embedded", b"changed"]).unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(a.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            a.command(&[b"SET", b"embedded", b"wrong"]).unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            a.command(&[b"EXEC"]).unwrap(),
            if version == RespVersion::Resp2 {
                b"*-1\r\n".as_slice()
            } else {
                b"_\r\n"
            }
        );
        assert_eq!(
            a.command(&[b"GET", b"embedded"]).unwrap(),
            b"$7\r\nchanged\r\n"
        );
    }
}

#[test]
fn lua_capability_embedded_memory_write_and_sync_keep_native_ownership() {
    embedded(&EmbeddedCommands::memory(&ByteStore::new(4)));
    let write = Directory::new();
    {
        let store = WriteStore::open_with_shards(&write.0, 4).unwrap();
        embedded(&EmbeddedCommands::write(&store));
    }
    let store = WriteStore::open_with_shards(&write.0, 4).unwrap();
    assert_eq!(
        EmbeddedCommands::write(&store)
            .connect(RespVersion::Resp2)
            .command(&[b"GET", b"embedded"])
            .unwrap(),
        b"$7\r\nchanged\r\n"
    );
    let sync = Directory::new();
    {
        let store = DurableStore::open_with_shards(&sync.0, 4).unwrap();
        embedded(&EmbeddedCommands::sync(&store));
    }
    let store = DurableStore::open_with_shards(&sync.0, 4).unwrap();
    assert_eq!(
        EmbeddedCommands::sync(&store)
            .connect(RespVersion::Resp2)
            .command(&[b"GET", b"embedded"])
            .unwrap(),
        b"$7\r\nchanged\r\n"
    );
}
