#![cfg(feature = "lua")]

#[test]
fn stream_metadata_work_is_bounded_for_script_callers_not_ordinary_reads() {
    use nazo_state::{
        ByteStore, Change,
        native::{
            Native, NativeBackend,
            stream_snapshot::{Producer, read, write},
        },
    };
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    use std::borrow::Cow;
    let store = ByteStore::new(2);
    let id = (4_102_444_800_000, 0);
    Native::new(&store)
        .xadd(b"s", b"4102444800000-0", &[(b"f", b"v")])
        .unwrap();
    store
        .native_update(b"s", |row| {
            let mut image = read(row.unwrap().value, 0).unwrap();
            image.max_size = 10_000;
            image.iids_added = 16_384;
            image.producers = (0u8..2)
                .map(|n| Producer {
                    name: Cow::Owned(vec![n]),
                    entries: (0u32..8192)
                        .map(|i| (Cow::Owned(i.to_le_bytes().to_vec()), id))
                        .collect(),
                })
                .collect();
            let raw = write(&image, 0).unwrap();
            assert!(raw.len() < 1024 * 1024);
            (Change::set(raw), ())
        })
        .unwrap();
    let app = EmbeddedCommands::memory(&store);
    let mut conn = app.connect(RespVersion::Resp2);
    let script = b"return redis.call('XINFO','STREAM',KEYS[1])";
    let full = b"return redis.call('XINFO','STREAM',KEYS[1],'FULL','COUNT',1)";
    for code in [script.as_slice(), full.as_slice()] {
        let result = conn.command(&[b"EVAL", code, b"1", b"s"]).unwrap();
        assert!(
            result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
            "{:?}",
            String::from_utf8_lossy(&result)
        );
    }
    let f = b"#!lua name=metadata\nredis.register_function('info',function(k,a) return redis.call('XINFO','STREAM',k[1]) end)";
    assert_eq!(
        conn.command(&[b"FUNCTION", b"LOAD", f]).unwrap(),
        b"$8\r\nmetadata\r\n"
    );
    let result = conn.command(&[b"FCALL", b"info", b"1", b"s"]).unwrap();
    assert!(
        result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
        "{:?}",
        String::from_utf8_lossy(&result)
    );
    assert_eq!(conn.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        conn.command(&[b"EVAL", script, b"1", b"s"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(conn.command(&[b"XLEN", b"s"]).unwrap(), b"+QUEUED\r\n");
    let result = conn.command(&[b"EXEC"]).unwrap();
    assert!(
        result.starts_with(b"*2\r\n-ERR")
            && result.windows(11).any(|w| w == b"work budget")
            && result.ends_with(b":1\r\n"),
        "{:?}",
        String::from_utf8_lossy(&result)
    );
    for suffix in [&[][..], &[b"FULL".as_slice(), b"COUNT", b"1"][..]] {
        let mut args = vec![b"XINFO".as_slice(), b"STREAM", b"s"];
        args.extend_from_slice(suffix);
        let result = conn.command(&args).unwrap();
        assert!(
            result.starts_with(b"*") && result.windows(8).any(|w| w == b":16384\r\n"),
            "{:?}",
            String::from_utf8_lossy(&result)
        );
    }
}
