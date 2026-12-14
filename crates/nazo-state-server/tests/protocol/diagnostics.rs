use super::{Frame, Limits, RespVersion, Server, decode, frame, hello, message};
use std::{io::Write, net::TcpStream};

fn request(socket: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    socket.write_all(&frame(args)).unwrap();
    message(socket, version)
}

fn slow_arguments(socket: &mut TcpStream, version: RespVersion) -> Vec<Vec<Vec<u8>>> {
    let bytes = request(socket, version, &[b"SLOWLOG", b"GET", b"-1"]);
    let value = decode(&bytes, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    let Frame::Array(entries) = value else {
        panic!("SLOWLOG GET array: {value:?}")
    };
    entries
        .into_iter()
        .map(|entry| {
            let Frame::Array(fields) = entry else {
                panic!("slowlog entry: {entry:?}")
            };
            assert_eq!(fields.len(), 8);
            let Frame::Array(args) = &fields[3] else {
                panic!("slowlog arguments: {:?}", fields[3])
            };
            args.iter()
                .map(|arg| match arg {
                    Frame::Bulk(bytes) => bytes.to_vec(),
                    other => panic!("slowlog argument: {other:?}"),
                })
                .collect()
        })
        .collect()
}

#[test]
fn slowlog_dynamic_threshold_and_zero_capacity_take_effect_over_tcp() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let server = Server::start(None);
        let mut socket = server.connect();
        hello(&mut socket, version);
        assert_eq!(
            request(
                &mut socket,
                version,
                &[
                    b"MSET",
                    b"slow-first",
                    b"value",
                    b"slow-disabled",
                    b"value",
                    b"slow-resumed",
                    b"value",
                    b"slow-zero-capacity",
                    b"value",
                    b"slow-restored",
                    b"value",
                ],
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(
                &mut socket,
                version,
                &[
                    b"CONFIG",
                    b"SET",
                    b"slowlog-log-slower-than",
                    b"0",
                    b"slowlog-max-len",
                    b"64"
                ],
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-first"]),
            b"$5\r\nvalue\r\n"
        );
        // SLOWLOG queries can themselves be logged at threshold zero. Select
        // the executed GET, rather than assuming a total retained entry count.
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-first".to_vec()])
        );

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"-1"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"RESET"]),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-disabled"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"LEN"]),
            b":0\r\n"
        );
        assert!(slow_arguments(&mut socket, version).is_empty());

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"0"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-resumed"]),
            b"$5\r\nvalue\r\n"
        );
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-resumed".to_vec()])
        );

        // A zero capacity must clear earlier entries and suppress new ones,
        // even while every completed command still meets the duration limit.
        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-max-len", b"0"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-zero-capacity"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"LEN"]),
            b":0\r\n"
        );
        assert!(slow_arguments(&mut socket, version).is_empty());

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-max-len", b"64"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-restored"]),
            b"$5\r\nvalue\r\n"
        );
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-restored".to_vec()])
        );
    }
}
