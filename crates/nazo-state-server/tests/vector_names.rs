#![cfg(all(feature = "vector", feature = "lua"))]

use nazo_state::{ByteStore, native::Native};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn vector_ranges_and_random_counts_use_service_limits() {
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
        let expected = if code.ends_with(b"-128)") {
            b"*128\r\n"
        } else {
            b"*130\r\n"
        };
        assert!(result.starts_with(expected));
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

#[test]
fn zero_range_checks_bounds_and_type_and_sees_staged_members() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    c.command(&[b"SET", b"k", b"value"]).unwrap();
    assert!(
        c.command(&[b"VRANGE", b"k", b"[", b"+", b"0"])
            .unwrap()
            .starts_with(b"-ERR invalid start")
    );
    assert!(
        c.command(&[b"VRANGE", b"k", b"-", b"+", b"0"])
            .unwrap()
            .starts_with(b"-WRONGTYPE")
    );
    assert_eq!(
        c.command(&[b"VRANGE", b"v", b"-", b"+", b"0"]).unwrap(),
        b"*0\r\n"
    );
    c.command(&[b"MULTI"]).unwrap();
    c.command(&[b"VADD", b"v", b"VALUES", b"2", b"1", b"0", b"a"])
        .unwrap();
    c.command(&[b"VRANGE", b"v", b"-", b"+", b"0"]).unwrap();
    c.command(&[b"VRANGE", b"v", b"-", b"+", b"-1"]).unwrap();
    assert_eq!(
        c.command(&[b"EXEC"]).unwrap(),
        b"*3\r\n:1\r\n*0\r\n*1\r\n$1\r\na\r\n"
    );
}
