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

#[cfg(feature = "lua")]
fn fields<'a, 'b>(value: &'b Frame<'a>) -> Vec<(&'b Frame<'a>, &'b Frame<'a>)> {
    match value {
        Frame::Map(entries) => entries.iter().map(|(key, value)| (key, value)).collect(),
        Frame::Array(entries) => {
            assert_eq!(entries.len() % 2, 0);
            entries
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| (&pair[0], &pair[1]))
                .collect()
        }
        other => panic!("expected map or RESP2 alternating array: {other:?}"),
    }
}

#[cfg(feature = "lua")]
fn info_contract(bytes: &[u8], version: RespVersion) {
    let Frame::Array(rows) = decoded(bytes, version) else {
        panic!("COMMAND INFO must be an array");
    };
    assert_eq!(rows.len(), 3);
    let Frame::Array(function) = &rows[0] else {
        panic!("missing FUNCTION metadata")
    };
    assert_eq!(function.len(), 10);
    assert_eq!(function[0], Frame::Bulk(b"function"));
    let children = match &function[9] {
        Frame::Array(children) | Frame::Set(children) => children,
        other => panic!("missing function children: {other:?}"),
    };
    let mut names = Vec::new();
    for child in children {
        let Frame::Array(row) = child else {
            panic!("child metadata is not an array")
        };
        assert_eq!(row.len(), 10);
        let Frame::Bulk(name) = row[0] else {
            panic!("child name is not bulk")
        };
        names.push(name);
    }
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            b"function|delete".as_slice(),
            b"function|dump",
            b"function|flush",
            b"function|help",
            b"function|kill",
            b"function|list",
            b"function|load",
            b"function|restore",
            b"function|stats"
        ]
    );
    let Frame::Array(load) = &rows[1] else {
        panic!("missing LOAD metadata")
    };
    assert_eq!(load.len(), 10);
    assert_eq!(load[0], Frame::Bulk(b"function|load"));
    assert_eq!(load[1], Frame::Integer(-3));
    assert!(matches!(rows[2], Frame::Null | Frame::NullBulk));
}

#[cfg(feature = "lua")]
fn docs_contract(bytes: &[u8], version: RespVersion) {
    let document = decoded(bytes, version);
    let entries = fields(&document);
    assert_eq!(entries.len(), 1);
    assert_eq!(*entries[0].0, Frame::Bulk(b"function"));
    let details = fields(entries[0].1);
    let children = details
        .iter()
        .find(|(name, _)| **name == Frame::Bulk(b"subcommands"))
        .unwrap()
        .1;
    let child_entries = fields(children);
    let mut names = child_entries
        .iter()
        .map(|(name, _)| {
            let Frame::Bulk(name) = name else {
                panic!("document child name is not bulk")
            };
            *name
        })
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            b"function|delete".as_slice(),
            b"function|dump",
            b"function|flush",
            b"function|help",
            b"function|kill",
            b"function|list",
            b"function|load",
            b"function|restore",
            b"function|stats"
        ]
    );
}

pub fn check(version: RespVersion, mut call: impl FnMut(&[&[u8]]) -> Vec<u8>) {
    #[cfg(not(feature = "lua"))]
    {
        for arguments in [
            &[b"FUNCTION".as_slice()][..],
            &[b"FUNCTION", b"LOAD"],
            &[b"FUNCTION", b"FLUSH"],
            &[b"SCRIPT", b"HELP"],
        ] {
            assert!(call(arguments).starts_with(b"-ERR unknown command"));
        }
        for (family, expected) in [
            (
                b"CONFIG".as_slice(),
                b"-ERR wrong number of arguments for 'config|get' command\r\n".as_slice(),
            ),
            (
                b"FT.CONFIG",
                b"-ERR wrong number of arguments for 'FT.CONFIG|GET' command\r\n",
            ),
        ] {
            assert_eq!(call(&[family, b"GET"]), expected);
        }
        let info = call(&[b"COMMAND", b"INFO", b"FUNCTION"]);
        assert!(matches!(decoded(&info, version), Frame::Array(rows) if rows.len() == 1));
        assert_eq!(call(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(call(&[b"SET", b"family-aborted", b"no"]), b"+QUEUED\r\n");
        assert!(call(&[b"FUNCTION", b"FLUSH"]).starts_with(b"-ERR"));
        assert!(call(&[b"EXEC"]).starts_with(b"-EXECABORT"));
        assert_eq!(call(&[b"EXISTS", b"family-aborted"]), b":0\r\n");
        assert_eq!(
            call(&[b"SET", b"family-contract", b"preserved"]),
            b"+OK\r\n"
        );
        assert_eq!(call(&[b"GET", b"family-contract"]), b"$9\r\npreserved\r\n");
    }
    #[cfg(feature = "lua")]
    {
        let cases: &[(&[&[u8]], &[u8])] = &[
            (
                &[b"FUNCTION"],
                b"-ERR wrong number of arguments for 'function' command\r\n",
            ),
            (
                &[b"FuNcTiOn", b"LoAd"],
                b"-ERR wrong number of arguments for 'function|load' command\r\n",
            ),
            (
                &[b"FUNCTION", b"STATS", b"extra"],
                b"-ERR wrong number of arguments for 'function|stats' command\r\n",
            ),
            (
                &[b"FUNCTION", b"NoSuch"],
                b"-ERR unknown subcommand 'NoSuch'. Try FUNCTION HELP.\r\n",
            ),
            (
                &[b"FUNCTION", b"LoAd\0suffix"],
                b"-ERR unknown subcommand 'LoAd'. Try FUNCTION HELP.\r\n",
            ),
            (
                &[b"FUNCTION", b"\xff\r\n\0suffix"],
                b"-ERR unknown subcommand '\xff  '. Try FUNCTION HELP.\r\n",
            ),
            (
                &[b"CoNfIg", b"GeT"],
                b"-ERR wrong number of arguments for 'config|get' command\r\n",
            ),
            (
                &[b"fT.cOnFiG", b"gEt"],
                b"-ERR wrong number of arguments for 'FT.CONFIG|GET' command\r\n",
            ),
        ];
        for &(arguments, expected) in cases {
            assert_eq!(call(arguments), expected, "arguments: {arguments:?}");
            assert_eq!(call(&[b"PING"]), b"+PONG\r\n");
        }
        for bad in [b"LOAD".as_slice(), b"NoSuch"] {
            assert_eq!(call(&[b"MULTI"]), b"+OK\r\n");
            let expected: &[u8] = if bad == b"LOAD" {
                b"-ERR wrong number of arguments for 'function|load' command\r\n"
            } else {
                b"-ERR unknown subcommand 'NoSuch'. Try FUNCTION HELP.\r\n"
            };
            assert_eq!(call(&[b"FUNCTION", bad]), expected);
            assert_eq!(
                call(&[b"EXEC"]),
                b"-EXECABORT Transaction discarded because of previous errors.\r\n"
            );
        }
        assert_eq!(call(&[b"MULTI"]), b"+OK\r\n");
        assert_eq!(call(&[b"FUNCTION", b"FLUSH"]), b"+QUEUED\r\n");
        assert_eq!(call(&[b"EXEC"]), b"*1\r\n+OK\r\n");
        for (script, expected) in [
            (
                b"return redis.pcall('FUNCTION','LOAD')".as_slice(),
                b"-ERR Wrong number of args calling Redis command from script\r\n".as_slice(),
            ),
            (
                b"return redis.pcall('FUNCTION','LIST')",
                b"-ERR This Redis command is not allowed from script\r\n",
            ),
            (
                b"return redis.pcall('FUNCTION','NoSuch')",
                b"-ERR Unknown Redis command called from script\r\n",
            ),
        ] {
            assert_eq!(call(&[b"EVAL", script, b"0"]), expected);
        }
        let count = call(&[b"COMMAND", b"COUNT"]);
        assert!(matches!(decoded(&count, version), Frame::Integer(n) if n > 0));
        let info = call(&[
            b"COMMAND",
            b"INFO",
            b"FUNCTION",
            b"FUNCTION|LOAD",
            b"absent-family-contract",
        ]);
        info_contract(&info, version);
        let docs = call(&[b"COMMAND", b"DOCS", b"FUNCTION"]);
        docs_contract(&docs, version);
        for _ in 0..8 {
            assert_eq!(call(&[b"FuNcTiOn", b"fLuSh"]), b"+OK\r\n");
            assert_eq!(
                call(&[b"FUNCTION", b"LoAd"]),
                b"-ERR wrong number of arguments for 'function|load' command\r\n"
            );
        }
        assert_eq!(call(&[b"COMMAND", b"COUNT"]), count);
        assert_eq!(
            call(&[
                b"COMMAND",
                b"INFO",
                b"FUNCTION",
                b"FUNCTION|LOAD",
                b"absent-family-contract"
            ]),
            info
        );
        assert_eq!(call(&[b"COMMAND", b"DOCS", b"FUNCTION"]), docs);
        assert_eq!(
            call(&[b"SET", b"family-contract", b"preserved"]),
            b"+OK\r\n"
        );
        assert_eq!(call(&[b"GET", b"family-contract"]), b"$9\r\npreserved\r\n");
    }
}
