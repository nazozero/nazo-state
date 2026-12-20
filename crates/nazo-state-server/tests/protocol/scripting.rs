use super::{RespVersion, Server, frame, hello, message};
use std::{io::Write, net::TcpStream};

fn request(peer: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    peer.write_all(&frame(args)).unwrap();
    message(peer, version)
}

#[test]
fn scripting_resp_and_commit_prefix() {
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut peer = server.connect();
        hello(&mut peer, version);
        let mut req = |args: &[&[u8]]| request(&mut peer, version, args);
        assert_eq!(
            req(&[
                b"EVAL",
                b"redis.call('SET',KEYS[1],41); return redis.call('INCR',KEYS[1])",
                b"1",
                b"lua:key"
            ]),
            b":42\r\n"
        );
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$2\r\n42\r\n");
        let r = req(&[
            b"EVAL",
            b"redis.call('SET',KEYS[1],ARGV[1]); error('after write')",
            b"1",
            b"lua:key",
            b"\0binary\xff",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$8\r\n\0binary\xff\r\n");
        let r = req(&[
            b"EVAL_RO",
            b"return redis.call('DEL',KEYS[1])",
            b"1",
            b"lua:key",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        let r = req(&[
            b"EVAL",
            b"return redis.call('DEL',ARGV[1])",
            b"0",
            b"lua:key",
        ]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"GET", b"lua:key"]), b"$8\r\n\0binary\xff\r\n");
        let r = req(&[b"EVAL", b"while true do end", b"0"]);
        assert_eq!(r.first(), Some(&b'-'), "{r:?}");
        assert_eq!(req(&[b"PING"]), b"+PONG\r\n");
    }
}

#[test]
fn scripting_bounded_cache() {
    let server = Server::start(None);
    let mut peer = server.connect();
    let mut req = |args: &[&[u8]]| request(&mut peer, RespVersion::Resp2, args);
    let response = req(&[b"SCRIPT", b"LOAD", b"return ARGV[1]"]);
    let digest = response
        .strip_prefix(b"$40\r\n")
        .and_then(|v| v.strip_suffix(b"\r\n"))
        .expect("SCRIPT LOAD digest");
    assert_eq!(req(&[b"SCRIPT", b"EXISTS", digest]), b"*1\r\n:1\r\n");
    assert_eq!(
        req(&[b"EVALSHA", digest, b"0", b"payload"]),
        b"$7\r\npayload\r\n"
    );
    assert_eq!(req(&[b"SCRIPT", b"FLUSH"]), b"+OK\r\n");
    assert!(req(&[b"EVALSHA", digest, b"0"]).starts_with(b"-NOSCRIPT "));
}

#[test]
fn scripting_embedded_sync_reopen_preserves_the_successful_prefix() {
    use super::Directory;
    use nazo_state::DurableStore;
    use nazo_state_server::EmbeddedCommands;

    let directory = Directory::new();
    {
        let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
        let commands = EmbeddedCommands::sync(&store);
        let mut session = commands.connect(RespVersion::Resp2);
        let reply = session
            .command(&[
                b"EVAL",
                b"redis.call('SET', KEYS[1], 'saved'); error('after write')",
                b"1",
                b"lua:durable",
            ])
            .unwrap();
        assert_eq!(reply.first(), Some(&b'-'), "{reply:?}");
    }
    let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
    assert_eq!(
        EmbeddedCommands::sync(&store)
            .connect(RespVersion::Resp2)
            .command(&[b"GET", b"lua:durable"])
            .unwrap(),
        b"$5\r\nsaved\r\n"
    );
}
