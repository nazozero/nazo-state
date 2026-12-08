use super::{Server, expect, frame};
use nazo_state_server::resp_codec::{Decoder, Frame, Limits, RespVersion, decode};
use std::io::{Read, Write};
use std::net::TcpStream;

/// Read precisely one message without swallowing any following push or reply.
fn message(socket: &mut TcpStream, version: RespVersion) -> Vec<u8> {
    let mut decoder = Decoder::default();
    let mut bytes = Vec::new();
    let mut byte = [0; 1];
    loop {
        socket.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
        if decoder
            .decode(&bytes, version, Limits::default())
            .unwrap()
            .is_some()
        {
            return bytes;
        }
    }
}

fn hello(socket: &mut TcpStream, version: RespVersion) {
    let (number, text) = match version {
        RespVersion::Resp2 => (2, b"2"),
        RespVersion::Resp3 => (3, b"3"),
    };
    socket
        .write_all(&frame(&[b"HELLO", text, b"SETNAME", b"wire-test"]))
        .unwrap();
    let bytes = message(socket, version);
    let value = decode(&bytes, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    match value {
        Frame::Map(pairs) if version == RespVersion::Resp3 => {
            assert!(pairs.contains(&(Frame::Bulk(b"proto"), Frame::Integer(number))))
        }
        Frame::Array(values) if version == RespVersion::Resp2 => assert!(
            values
                .as_chunks::<2>()
                .0
                .contains(&[Frame::Bulk(b"proto"), Frame::Integer(number)])
        ),
        _ => panic!("unexpected HELLO reply {value:?}"),
    }
}

#[test]
fn negotiation_fragmented_metadata_pipeline_and_framing_errors() {
    let server = Server::start(None);
    let mut socket = server.connect();
    hello(&mut socket, RespVersion::Resp3);
    expect(
        &mut socket,
        &[&[b"CLIENT", b"GETNAME"], &[b"GET", b"absent"]],
        b"$9\r\nwire-test\r\n_\r\n",
    );
    socket
        .write_all(&frame(&[b"HELLO", b"17", b"SETNAME", b"bad"]))
        .unwrap();
    assert!(message(&mut socket, RespVersion::Resp3).starts_with(b"-NOPROTO "));
    // Validate both retained version and name after a failed renegotiation.
    expect(
        &mut socket,
        &[&[b"CLIENT", b"GETNAME"], &[b"MGET", b"absent"]],
        b"$9\r\nwire-test\r\n*1\r\n_\r\n",
    );
    let annotated = b"|1\r\n+note\r\n~1\r\n#t\r\n*?\r\n$3\r\nSET\r\n$1\r\nk\r\n|0\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n";
    for byte in annotated {
        socket.write_all(&[*byte]).unwrap();
    }
    socket.write_all(&frame(&[b"GET", b"k"])).unwrap();
    let mut replies = [0; 14];
    socket.read_exact(&mut replies).unwrap();
    assert_eq!(&replies, b"+OK\r\n$3\r\n\xff\0X\r\n");
    hello(&mut socket, RespVersion::Resp2);
    expect(&mut socket, &[&[b"GET", b"absent"]], b"$-1\r\n");
    hello(&mut socket, RespVersion::Resp3);
    // A protocol error terminates this connection only, after earlier replies.
    let mut packet = frame(&[b"PING"]);
    packet.extend_from_slice(b"|?\r\n");
    packet.extend_from_slice(&frame(&[b"SET", b"never", b"y"]));
    socket.write_all(&packet).unwrap();
    assert_eq!(message(&mut socket, RespVersion::Resp3), b"+PONG\r\n");
    assert!(message(&mut socket, RespVersion::Resp3).starts_with(b"-ERR Protocol error"));
    let mut rest = Vec::new();
    socket.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty());
    expect(&mut server.connect(), &[&[b"GET", b"never"]], b"$-1\r\n");
}

#[test]
fn idle_subscribers_receive_binary_cross_database_pushes_in_both_protocols() {
    let server = Server::start(None);
    let mut publisher = server.connect();
    for (version, header) in [(RespVersion::Resp2, b'*'), (RespVersion::Resp3, b'>')] {
        let mut sub = server.connect();
        hello(&mut sub, version);
        expect(&mut sub, &[&[b"SELECT", b"173"]], b"+OK\r\n");
        sub.write_all(&frame(&[b"SUBSCRIBE", b"a\0b"])).unwrap();
        let mut ack = b"*3\r\n$9\r\nsubscribe\r\n$3\r\na\0b\r\n:1\r\n".to_vec();
        ack[0] = header;
        assert_eq!(message(&mut sub, version), ack);
        expect(
            &mut publisher,
            &[&[b"PUBLISH", b"a\0b", b"\0\xff"]],
            b":1\r\n",
        );
        let mut push = b"*3\r\n$7\r\nmessage\r\n$3\r\na\0b\r\n$2\r\n\0\xff\r\n".to_vec();
        push[0] = header;
        assert_eq!(message(&mut sub, version), push);
        sub.write_all(&frame(&[b"GET", b"missing"])).unwrap();
        let reply = message(&mut sub, version);
        if version == RespVersion::Resp3 {
            assert_eq!(reply, b"_\r\n");
        } else {
            assert!(reply.starts_with(b"-ERR"));
        }
        sub.write_all(&frame(&[b"UNSUBSCRIBE"])).unwrap();
        let mut ack = b"*3\r\n$11\r\nunsubscribe\r\n$3\r\na\0b\r\n:0\r\n".to_vec();
        ack[0] = header;
        assert_eq!(message(&mut sub, version), ack);
        expect(
            &mut publisher,
            &[&[b"PUBLISH", b"a\0b", b"ignored"]],
            b":0\r\n",
        );
    }
}
