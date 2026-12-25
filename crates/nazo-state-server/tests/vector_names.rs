#![cfg(all(feature = "vector", feature = "lua"))]

use nazo_state::{ByteStore, native::Native};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn vector_names_are_borrowed_and_reply_bounds_are_caller_owned() {
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    for i in 0..130 {
        native
            .vadd(b"v", format!("m{i:03}").as_bytes(), &[1., 0.])
            .unwrap();
    }
    let expected = |lo: usize, hi: usize| {
        (lo..hi)
            .map(|i| format!("m{i:03}").into_bytes())
            .collect::<Vec<_>>()
    };
    for (start, end, limit, lo, hi) in [
        (b"-".as_slice(), b"+".as_slice(), -1, 0, 130),
        (b"[m012", b"[m016", -1, 12, 17),
        (b"(m012", b"(m016", -1, 13, 16),
        (b"[m012", b"(m016", 2, 12, 14),
        (b"[m020", b"[m010", -1, 0, 0),
        (b"-", b"+", 0, 0, 0),
        (b"(m129", b"+", -1, 0, 0),
    ] {
        assert_eq!(
            native.vrange(b"v", start, end, limit).unwrap(),
            expected(lo, hi)
        );
    }
    assert!(
        native
            .vrange(b"missing", b"-", b"+", -1)
            .unwrap()
            .is_empty()
    );
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    assert!(
        conn.command(&[b"VRANGE", b"v", b"-", b"+"])
            .unwrap()
            .starts_with(b"*130\r\n")
    );
    assert_eq!(
        conn.command(&[b"VRANGE", b"v", b"(m012", b"[m014"])
            .unwrap(),
        b"*2\r\n$4\r\nm013\r\n$4\r\nm014\r\n"
    );
    assert_eq!(
        conn.command(&[
            b"EVAL_RO",
            b"return redis.call('VRANGE',KEYS[1],'(m012','[m014')",
            b"1",
            b"v"
        ])
        .unwrap(),
        b"*2\r\n$4\r\nm013\r\n$4\r\nm014\r\n"
    );
    for code in [
        b"return redis.call('VRANGE',KEYS[1],'-','+')".as_slice(),
        b"return redis.call('VRANDMEMBER',KEYS[1],1000000)",
        b"return redis.call('VRANDMEMBER',KEYS[1],-128)",
    ] {
        let result = conn.command(&[b"EVAL_RO", code, b"1", b"v"]).unwrap();
        assert!(
            result.starts_with(b"-ERR")
                && result
                    .windows(b"reply exceeds budget".len())
                    .any(|w| w == b"reply exceeds budget"),
            "{}",
            String::from_utf8_lossy(&result)
        );
    }
    let random = native.vrandmember(b"v", 130).unwrap();
    assert_eq!(random.len(), 130);
    let mut sorted = random;
    sorted.sort_unstable();
    assert_eq!(sorted, expected(0, 130));
    native.vadd(b"single", b"one", &[0., 1.]).unwrap();
    assert_eq!(
        conn.command(&[b"VRANDMEMBER", b"single", b"-2"]).unwrap(),
        b"*2\r\n$3\r\none\r\n$3\r\none\r\n"
    );
    let oversized = conn
        .command(&[b"VRANDMEMBER", b"single", b"-1000000000"])
        .unwrap();
    assert_eq!(oversized, b"-ERR reply exceeds service limit\r\n");
    assert_eq!(conn.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert_eq!(
        conn.command(&[b"VRANDMEMBER", b"missing"]).unwrap(),
        b"$-1\r\n"
    );
    assert_eq!(
        conn.command(&[b"VRANDMEMBER", b"missing", b"-2"]).unwrap(),
        b"*0\r\n"
    );
    assert_eq!(
        conn.command(&[b"VRANDMEMBER", b"v", b"0"]).unwrap(),
        b"*0\r\n"
    );
    assert_eq!(conn.command(&[b"SET", b"wrong", b"x"]).unwrap(), b"+OK\r\n");
    assert!(
        conn.command(&[b"VRANGE", b"wrong", b"-", b"+"])
            .unwrap()
            .starts_with(b"-WRONGTYPE")
    );
}
