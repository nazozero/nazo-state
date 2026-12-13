use super::vector_capability::request;
use super::{Frame, Limits, RespVersion, Server, decode, expect, hello};

const CONTROLS: &[&[u8]] = &[
    b"failover",
    b"psync",
    b"replconf",
    b"replicaof",
    b"slaveof",
    b"sync",
];

#[test]
fn replication_capability_inventory_and_standalone_acknowledgements_agree() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        let names = request(&mut socket, version, &[b"COMMAND", b"LIST"]);
        let Frame::Array(names) = decode(&names, version, Limits::default())
            .unwrap()
            .unwrap()
            .0
        else {
            panic!("COMMAND LIST is not an array");
        };
        for &name in CONTROLS {
            assert_eq!(
                names.contains(&Frame::Bulk(name)),
                cfg!(feature = "replication"),
                "COMMAND LIST: {name:?}"
            );
            let reply = request(&mut socket, version, &[b"COMMAND", b"INFO", name]);
            let Frame::Array(rows) = decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0
            else {
                panic!("COMMAND INFO is not an array");
            };
            assert_eq!(rows.len(), 1);
            assert_eq!(
                matches!(&rows[0], Frame::Array(_)),
                cfg!(feature = "replication")
            );
            let reply = request(&mut socket, version, &[b"COMMAND", b"DOCS", name]);
            let entries = match decode(&reply, version, Limits::default())
                .unwrap()
                .unwrap()
                .0
            {
                Frame::Map(rows) => rows.len(),
                Frame::Array(rows) => rows.len() / 2,
                other => panic!("invalid documentation response: {other:?}"),
            };
            assert_eq!(entries, usize::from(cfg!(feature = "replication")));
        }
        for name in [b"wait".as_slice(), b"waitaof", b"role"] {
            assert!(names.contains(&Frame::Bulk(name)));
        }
        expect(
            &mut socket,
            &[
                &[b"SET", b"standalone", b"1"],
                &[b"WAIT", b"0", b"0"],
                &[b"WAIT", b"1", b"1"],
                &[b"ROLE"],
                &[b"PING"],
            ],
            b"+OK\r\n:0\r\n:0\r\n*3\r\n$6\r\nmaster\r\n:0\r\n*0\r\n+PONG\r\n",
        );
        let reply = request(&mut socket, version, &[b"WAITAOF", b"0", b"0", b"0"]);
        assert!(String::from_utf8_lossy(&reply).contains("AOF persistence is not supported"));
    }
}

#[cfg(not(feature = "replication"))]
#[test]
fn replication_absence_rejects_controls_in_direct_exec_and_lua() {
    let server = Server::start(None);
    let mut socket = server.connect();
    let controls: &[&[&[u8]]] = &[
        &[b"FAILOVER", b"ABORT"],
        &[b"PSYNC", b"?", b"-1"],
        &[b"REPLCONF", b"ACK", b"0"],
        &[b"REPLICAOF", b"NO", b"ONE"],
        &[b"SLAVEOF", b"NO", b"ONE"],
        &[b"SYNC"],
    ];
    for &command in controls {
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        let unavailable = reply;
        expect(&mut socket, &[&[b"PING"], &[b"MULTI"]], b"+PONG\r\n+OK\r\n");
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert_eq!(reply, unavailable);
        let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
        assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
        let mut script: Vec<&[u8]> = vec![b"EVAL", b"return redis.call(unpack(ARGV))", b"0"];
        script.extend_from_slice(command);
        let reply = request(&mut socket, RespVersion::Resp2, &script);
        if cfg!(feature = "lua") {
            assert!(
                String::from_utf8_lossy(&reply).contains("Unknown Redis command"),
                "{reply:?}"
            );
        } else {
            assert!(
                reply.starts_with(b"-ERR unknown command 'EVAL'"),
                "{reply:?}"
            );
        }
    }
    expect(
        &mut socket,
        &[
            &[b"SET", b"still-primary", b"yes"],
            &[b"GET", b"still-primary"],
        ],
        b"+OK\r\n$3\r\nyes\r\n",
    );
}

#[cfg(not(feature = "replication"))]
#[test]
fn replication_absence_rejects_configuration_atomically_before_startup_io() {
    use super::Directory;
    use std::process::Command;

    let server = Server::start(None);
    let mut socket = server.connect();
    for parameter in [
        b"replica-serve-stale-data".as_slice(),
        b"slave-serve-stale-data",
        b"replica-ignore-maxmemory",
        b"slave-ignore-maxmemory",
    ] {
        assert_eq!(
            request(
                &mut socket,
                RespVersion::Resp2,
                &[b"CONFIG", b"GET", parameter]
            ),
            b"*0\r\n"
        );
        let reply = request(
            &mut socket,
            RespVersion::Resp2,
            &[b"CONFIG", b"SET", b"maxmemory", b"1000", parameter, b"yes"],
        );
        assert!(reply.starts_with(b"-ERR"), "{reply:?}");
        assert_eq!(
            request(
                &mut socket,
                RespVersion::Resp2,
                &[b"CONFIG", b"GET", b"maxmemory"]
            ),
            b"*2\r\n$9\r\nmaxmemory\r\n$1\r\n0\r\n"
        );
    }
    let directory = Directory::new();
    let durable = directory.0.join("must-not-open");
    for options in [
        vec!["--replicaof", "127.0.0.1", "1"],
        vec!["--replica-serve-stale-data", "yes"],
        vec!["--slave-serve-stale-data", "no"],
        vec!["--replica-ignore-maxmemory", "yes"],
        vec!["--slave-ignore-maxmemory", "no"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))
            .args(["127.0.0.1:0", "8"])
            .arg(&durable)
            .args(options)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("replication capability is disabled")
        );
        assert!(!durable.exists());
    }
}
