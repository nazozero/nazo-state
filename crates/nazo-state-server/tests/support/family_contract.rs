//! Shared TCP/embedded semantic oracle reconstructed after workspace loss.
//! This is a new source revision and must be executed again on both roles.
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode};
use std::io::Write;

pub fn frame(arguments: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    write!(bytes, "*{}\r\n", arguments.len()).unwrap();
    for argument in arguments {
        write!(bytes, "${}\r\n", argument.len()).unwrap();
        bytes.extend_from_slice(argument);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes
}

fn decoded(bytes: &[u8], version: RespVersion) -> Frame<'_> {
    let (reply, consumed) = decode(bytes, version, Limits::default()).unwrap().unwrap();
    assert_eq!(consumed, bytes.len(), "one complete response required");
    reply
}

pub fn check(version: RespVersion, mut call: impl FnMut(&[&[u8]]) -> Vec<u8>) {
    let cases: &[(&[&[u8]], &[u8])] = &[
        (
            &[b"CoNfIg", b"GeT"],
            b"-ERR wrong number of arguments for 'config|get' command\r\n",
        ),
        #[cfg(feature = "search")]
        (
            &[b"fT.cOnFiG", b"gEt"],
            b"-ERR wrong number of arguments for 'FT.CONFIG|GET' command\r\n",
        ),
    ];
    for &(arguments, expected) in cases {
        assert_eq!(call(arguments), expected, "arguments: {arguments:?}");
        assert_eq!(call(&[b"PING"]), b"+PONG\r\n");
    }

    let count = call(&[b"COMMAND", b"COUNT"]);
    assert!(matches!(decoded(&count, version), Frame::Integer(n) if n > 0));

    assert_eq!(
        call(&[b"SET", b"family-contract", b"preserved"]),
        b"+OK\r\n"
    );
    assert_eq!(call(&[b"GET", b"family-contract"]), b"$9\r\npreserved\r\n");
}
