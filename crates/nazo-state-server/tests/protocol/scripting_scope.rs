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
            b"return redis.call('COPY',KEYS[1],KEYS[1],'DB',1)",
            b"1",
            b"a"
        ]),
        b":1\r\n"
    );
    assert_eq!(req(&[b"GET", b"a"]), b"$5\r\nvalue\r\n");
    assert_eq!(
        req(&[b"EVAL", b"return redis.call('MOVE',KEYS[1],1)", b"1", b"a"]),
        b":0\r\n"
    );
    assert_eq!(req(&[b"SELECT", b"1"]), b"+OK\r\n");
    assert_eq!(req(&[b"GET", b"a"]), b"$5\r\nvalue\r\n");
    assert_eq!(req(&[b"DEL", b"a"]), b":1\r\n");
    assert_eq!(req(&[b"SELECT", b"0"]), b"+OK\r\n");
    assert_eq!(
        req(&[b"EVAL", b"return redis.call('MOVE',KEYS[1],1)", b"1", b"a"]),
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
fn scripting_legacy_document_budget_rejects_before_publishing_native_edits() {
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
    let denied = req(&[
        b"EVAL",
        b"redis.call('SET',KEYS[2],'prior');return redis.call('FT.ADD','idx',KEYS[1],1,'REPLACE','PARTIAL','FIELDS','extra',ARGV[1])",
        b"2", b"doc:1", b"prior", &addition,
    ]);
    assert!(
        denied.starts_with(b"-ERR script value exceeds budget"),
        "{denied:?}"
    );
    assert_eq!(req(&[b"HSTRLEN", b"doc:1", b"t"]), b":700000\r\n");
    assert_eq!(req(&[b"HSTRLEN", b"doc:1", b"extra"]), b":0\r\n");
    assert_eq!(req(&[b"GET", b"prior"]), b"$5\r\nprior\r\n");
}

#[cfg(feature = "search")]
#[test]
fn scripting_index_refresh_limits_actual_scope_work_without_changing_tcp() {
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
    // Values are not documents and do not affect the search result. They
    // still count toward the actual native scope traversal's work budget.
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
    let denied = req(&[
        b"EVAL",
        b"redis.call('SET',KEYS[1],'prior');return redis.call('FT.SEARCH','idx','word','NOCONTENT')",
        b"1", b"prior",
    ]);
    assert!(
        denied.starts_with(b"-ERR script search snapshot exceeds work budget"),
        "{denied:?}"
    );
    assert_eq!(req(&[b"GET", b"prior"]), b"$5\r\nprior\r\n");
    assert_eq!(
        req(&[b"FT.SEARCH", b"idx", b"word", b"NOCONTENT"]),
        b"*2\r\n:1\r\n$5\r\ndoc:1\r\n"
    );
}
