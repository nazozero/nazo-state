#[cfg(feature = "vector")]
use super::hello;
use super::{Directory, Server, expect};
use nazo_state_server::resp_codec::RespVersion;

#[test]
#[cfg(feature = "vector")]
fn vector_graph_and_member_metadata_survive_sync_and_updates() {
    let disk = Directory::new();
    let server = Server::start_mode(Some(&disk.0), Some("sync-group"));
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    expect(&mut socket,&[
        &[b"MULTI"],
        &[b"VADD",b"k",b"VALUES",b"3",b"0",b"1",b"-1",b"a",b"BIN",b"SETATTR",br#"{"n":7}"#],
        &[b"VADD",b"k",b"VALUES",b"3",b"1",b"-1",b"0",b"b",b"BIN"],
        &[b"VSIM",b"k",b"ELE",b"a",b"WITHSCORES",b"WITHATTRIBS",b"FILTER",b".n > 6"],
        &[b"EXEC"],
    ],b"+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n#t\r\n#t\r\n%1\r\n$1\r\na\r\n*2\r\n,1\r\n$7\r\n{\"n\":7}\r\n");
    drop(socket);
    drop(server);
    let server = Server::start_mode(Some(&disk.0), Some("sync-group"));
    expect(&mut server.connect(),&[
        &[b"VEMB",b"k",b"a"], &[b"VCARD",b"k"], &[b"VGETATTR",b"k",b"a"],
        &[b"VRANGE",b"k",b"(a",b"+"], &[b"VREM",b"k",b"a"],
        &[b"VSIM",b"k",b"ELE",b"b",b"COUNT",b"1"],
    ],b"*3\r\n$2\r\n-1\r\n$1\r\n1\r\n$2\r\n-1\r\n:2\r\n$7\r\n{\"n\":7}\r\n*1\r\n$1\r\nb\r\n:1\r\n*1\r\n$1\r\nb\r\n");
}

#[test]
fn wide_requests_and_distinct_keys_preserve_pipelining() {
    for mode in [None, Some("sync-group")] {
        let disk = Directory::new();
        let server = Server::start_mode(mode.map(|_| disk.0.as_path()), mode);
        let mut s = server.connect();
        let keys = (0..160)
            .map(|i| format!("k{i}").into_bytes())
            .collect::<Vec<_>>();
        let mut write_many = vec![&b"MSET"[..]];
        for key in &keys {
            write_many.extend([key.as_slice(), b"x"]);
        }
        expect(
            &mut s,
            &[&write_many, &[b"PING"], &[b"GET", b"k0"]],
            b"+OK\r\n+PONG\r\n$1\r\nx\r\n",
        );
        for verb in [b"MGET".as_slice(), b"EXISTS", b"DEL"] {
            let mut req = vec![verb];
            req.extend(keys.iter().map(Vec::as_slice));
            let mut expected = if verb == b"MGET" {
                let mut values = b"*160\r\n".to_vec();
                for _ in &keys {
                    values.extend(b"$1\r\nx\r\n");
                }
                values
            } else {
                b":160\r\n".to_vec()
            };
            expected.extend(b"+PONG\r\n");
            expect(&mut s, &[&req, &[b"PING"]], &expected);
        }
        let mut write = vec![&b"MSET"[..]];
        for key in &keys {
            write.extend([b"x", key.as_slice()]);
        }
        let mut get = vec![&b"MGET"[..]];
        get.extend(std::iter::repeat_n(&b"x"[..], 160));
        let mut expected = b"+OK\r\n*160\r\n".to_vec();
        for _ in 0..160 {
            expected.extend(b"$4\r\nk159\r\n");
        }
        expect(&mut s, &[&write, &get], &expected);
        #[cfg(feature = "vector")]
        {
            let mut add = vec![&b"VADD"[..], b"v", b"VALUES", b"128"];
            add.extend(std::iter::repeat_n(&b"1"[..], 128));
            add.push(b"m");
            expect(&mut s, &[&add, &[b"VDIM", b"v"]], b":1\r\n:128\r\n");
        }
        let mut overflow = server.connect();
        use std::io::Write;
        write!(overflow, "*{}\r\n", crate::limits::MAX_COMMAND_ARGS + 1).unwrap();
        let err = super::message(&mut overflow, RespVersion::Resp2);
        assert!(err.starts_with(b"-ERR Protocol error:"));
    }
}
