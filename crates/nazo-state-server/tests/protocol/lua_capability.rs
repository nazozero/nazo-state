use super::{Directory, RespVersion, Server, frame, hello, message};
use std::io::Write;

fn ask(socket: &mut std::net::TcpStream, arguments: &[&[u8]], version: RespVersion) -> Vec<u8> {
    socket.write_all(&frame(arguments)).unwrap();
    message(socket, version)
}

#[test]
fn lua_capability_tcp_keeps_ordinary_connections_and_transactions_live_in_every_native_mode() {
    for mode in [None, Some("write"), Some("sync")] {
        let directory = Directory::new();
        let server = Server::start_mode(mode.map(|_| directory.0.as_path()), mode);
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let mut client = server.connect();
            let mut other = server.connect();
            hello(&mut client, version);
            hello(&mut other, version);
            assert_eq!(
                ask(&mut client, &[b"SET", b"ordinary", b"kept"], version),
                b"+OK\r\n"
            );
            let eval = ask(
                &mut client,
                &[
                    b"EVAL",
                    b"return redis.call('GET',KEYS[1])",
                    b"1",
                    b"ordinary",
                ],
                version,
            );
            let loaded = ask(&mut client, &[b"FUNCTION", b"LOAD", b"REPLACE", b"#!lua name=capability\nredis.register_function('answer', function() return 7 end)"], version);
            let called = ask(&mut client, &[b"FCALL", b"answer", b"0"], version);
            let help = ask(&mut client, &[b"SCRIPT", b"HELP"], version);
            let info = ask(&mut client, &[b"COMMAND", b"INFO", b"EVAL"], version);
            if cfg!(feature = "lua") {
                assert_eq!(eval, b"$4\r\nkept\r\n");
                assert_eq!(loaded, b"$10\r\ncapability\r\n");
                assert_eq!(called, b":7\r\n");
                assert!(help.starts_with(b"*"));
                assert!(info.starts_with(b"*1\r\n*"));
            } else {
                for reply in [eval, loaded, called, help] {
                    assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
                }
                assert_eq!(
                    info,
                    if version == RespVersion::Resp2 {
                        b"*1\r\n$-1\r\n".as_slice()
                    } else {
                        b"*1\r\n_\r\n"
                    }
                );
            }
            assert_eq!(ask(&mut client, &[b"DEL", b"pending"], version), b":0\r\n");
            assert_eq!(ask(&mut client, &[b"MULTI"], version), b"+OK\r\n");
            assert_eq!(
                ask(
                    &mut client,
                    &[b"SET", b"pending", b"must-not-leak"],
                    version
                ),
                b"+QUEUED\r\n"
            );
            let queued = ask(&mut client, &[b"EVAL", b"return 7", b"0"], version);
            let executed = ask(&mut client, &[b"EXEC"], version);
            if cfg!(feature = "lua") {
                assert_eq!(queued, b"+QUEUED\r\n");
                assert_eq!(executed, b"*2\r\n+OK\r\n:7\r\n");
                assert_eq!(ask(&mut client, &[b"DEL", b"pending"], version), b":1\r\n");
            } else {
                assert!(queued.starts_with(b"-ERR"));
                assert!(executed.starts_with(b"-EXECABORT"));
                assert_eq!(
                    ask(&mut client, &[b"EXISTS", b"pending"], version),
                    b":0\r\n"
                );
            }
            assert_eq!(
                ask(&mut client, &[b"WATCH", b"ordinary"], version),
                b"+OK\r\n"
            );
            assert_eq!(
                ask(&mut other, &[b"SET", b"ordinary", b"changed"], version),
                b"+OK\r\n"
            );
            assert_eq!(ask(&mut client, &[b"MULTI"], version), b"+OK\r\n");
            assert_eq!(
                ask(&mut client, &[b"GET", b"ordinary"], version),
                b"+QUEUED\r\n"
            );
            assert_eq!(
                ask(&mut client, &[b"EXEC"], version),
                if version == RespVersion::Resp2 {
                    b"*-1\r\n".as_slice()
                } else {
                    b"_\r\n"
                }
            );
            assert_eq!(
                ask(&mut client, &[b"GET", b"ordinary"], version),
                b"$7\r\nchanged\r\n"
            );
            assert_eq!(ask(&mut client, &[b"PING"], version), b"+PONG\r\n");
        }
    }
}
