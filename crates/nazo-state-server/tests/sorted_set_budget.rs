#![cfg(feature = "lua")]

#[test]
fn large_sorted_and_plain_sources_match_native_union_store() {
    use nazo_state::{
        ByteStore,
        native::{NativeBackend, encode_set, encode_sorted_set},
    };
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    let store = ByteStore::new(2);
    let members = (0u32..16_385).map(|i| i.to_be_bytes()).collect::<Vec<_>>();
    let plain = encode_set(&members.iter().map(|m| m.as_slice()).collect()).unwrap();
    let scored = encode_sorted_set(members.iter().map(|m| (m.as_slice(), 1.)).collect()).unwrap();
    store.native_update(b"s", |_| (plain, ())).unwrap();
    store.native_update(b"z", |_| (scored, ())).unwrap();
    let app = EmbeddedCommands::memory(&store);
    let mut conn = app.connect(RespVersion::Resp2);
    let code = b"return redis.call('ZUNIONSTORE',KEYS[2],1,KEYS[1])";
    for key in [b"s".as_slice(), b"z"] {
        assert_eq!(conn.command(&[b"SET", b"dst", b"old"]).unwrap(), b"+OK\r\n");
        let result = conn.command(&[b"EVAL", code, b"2", key, b"dst"]).unwrap();
        assert_eq!(result, b":16385\r\n");
        assert_eq!(conn.command(&[b"ZCARD", b"dst"]).unwrap(), result);
        assert_eq!(
            conn.command(&[b"ZUNIONSTORE", b"dst", b"1", key]).unwrap(),
            b":16385\r\n"
        );
    }
    assert_eq!(conn.command(&[b"SET", b"wrong", b"x"]).unwrap(), b"+OK\r\n");
    let wrong = conn
        .command(&[b"EVAL", code, b"2", b"wrong", b"dst"])
        .unwrap();
    assert!(wrong.windows(b"WRONGTYPE".len()).any(|w| w == b"WRONGTYPE"));
    assert_eq!(
        conn.command(&[b"EVAL", code, b"2", b"missing", b"dst"])
            .unwrap(),
        b":0\r\n"
    );
    assert_eq!(
        conn.command(&[b"SADD", b"small", b"a", b"b"]).unwrap(),
        b":2\r\n"
    );
    assert_eq!(
        conn.command(&[b"EVAL", code, b"2", b"small", b"dst"])
            .unwrap(),
        b":2\r\n"
    );
}
