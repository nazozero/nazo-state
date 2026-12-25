#![cfg(all(feature = "vector", feature = "lua"))]

use nazo_state::{
    ByteStore,
    native::{Native, Quantization, VectorAdd},
};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn embedding_dimensions_are_checked_before_decode_without_restricting_raw_or_native_reads() {
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let values = vec![1.0; 20_000];
    native
        .vadd_with(
            b"v",
            b"member",
            &values,
            VectorAdd {
                quantization: Quantization::Float,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(native.vemb(b"v", b"member").unwrap().unwrap().len(), 20_000);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    let script = b"return redis.call('VEMB',KEYS[1],ARGV[1])";
    let rejected = conn
        .command(&[b"EVAL", script, b"1", b"v", b"member"])
        .unwrap();
    assert!(
        rejected.starts_with(b"-ERR") && rejected.windows(20).any(|w| w == b"reply exceeds budget"),
        "{}",
        String::from_utf8_lossy(&rejected)
    );
    assert_eq!(
        conn.command(&[b"EVAL", script, b"1", b"v", b"absent"])
            .unwrap(),
        b"$-1\r\n"
    );
    let raw = b"return #redis.call('VEMB',KEYS[1],ARGV[1],'RAW')[2]";
    assert_eq!(
        conn.command(&[b"EVAL", raw, b"1", b"v", b"member"])
            .unwrap(),
        b":80000\r\n"
    );
    let ordinary = conn.command(&[b"VEMB", b"v", b"member"]).unwrap();
    assert!(ordinary.starts_with(b"*20000\r\n"));
}
