use super::*;
use crate::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn unsupported_function_snapshot_keeps_live_native_rows() {
    let store = nazo_state::ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        client.command(&[b"SET", b"old-key", b"unchanged"]).unwrap(),
        resp::OK
    );
    let incoming =
        b"#!lua name=incoming\nredis.register_function('incoming',function() return 42 end)";
    let mut raw = b"REDIS0017".to_vec();
    raw.push(245);
    string_out(&mut raw, incoming);
    raw.push(255);
    raw.extend_from_slice(&crc64(&raw).to_le_bytes());
    let error = install(&store, &raw, Default::default(), || {
        panic!("unsupported import published")
    })
    .unwrap_err();
    assert!(error.to_string().contains("is unsupported"));
    assert_eq!(
        client.command(&[b"GET", b"old-key"]).unwrap(),
        b"$9\r\nunchanged\r\n"
    );
}
