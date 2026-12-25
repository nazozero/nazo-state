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

#[test]
fn keepref_trim_admission_uses_native_length_and_keeps_noop_semantics() {
    use nazo_state::{
        ByteStore, Change,
        native::{
            NativeBackend,
            stream_snapshot::{Entry, Image, Node, write},
        },
    };
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    use std::borrow::Cow;
    let count = 16_385u64;
    let ms = 4_102_444_800_000;
    let nodes = (0..count)
        .step_by(128)
        .map(|start| {
            let entries = (start..count.min(start + 128))
                .map(|i| Entry {
                    id: (ms, i),
                    fields: vec![(Cow::Borrowed(b"f"), Cow::Borrowed(b"v"))],
                    deleted: false,
                })
                .collect::<Vec<_>>();
            Node {
                master: (ms, start),
                names: vec![Cow::Borrowed(b"f")],
                encoded_bytes: entries.len() * 32,
                entries,
            }
        })
        .collect();
    let raw = write(
        &Image {
            nodes,
            entries_added: count,
            last: (ms, count - 1),
            ..Default::default()
        },
        0,
    )
    .unwrap();
    assert!(raw.len() < 1024 * 1024);
    let store = ByteStore::new(2);
    store
        .native_update(b"s", |_| (Change::set(raw), ()))
        .unwrap();
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    let script = b"return redis.call('XTRIM',KEYS[1],'MAXLEN',ARGV[1],'KEEPREF')";
    assert_eq!(
        conn.command(&[b"EVAL", script, b"1", b"s", b"16385"])
            .unwrap(),
        b":0\r\n"
    );
    let result = conn.command(&[b"EVAL", script, b"1", b"s", b"0"]).unwrap();
    assert!(
        result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
        "{}",
        String::from_utf8_lossy(&result)
    );
    assert_eq!(conn.command(&[b"XLEN", b"s"]).unwrap(), b":16385\r\n");
    assert_eq!(
        conn.command(&[b"XTRIM", b"s", b"MAXLEN", b"16384", b"KEEPREF"])
            .unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        conn.command(&[b"EVAL", script, b"1", b"s", b"16383"])
            .unwrap(),
        b":1\r\n"
    );
    assert_eq!(conn.command(&[b"XLEN", b"s"]).unwrap(), b":16383\r\n");
}

#[test]
fn producer_mutations_charge_registry_before_mutation() {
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
            image.producers = (1u8..=2)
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
    let script = b"return redis.call('XIDMPRECORD',KEYS[1],'p','t',ARGV[1])";
    let record = b"4102444800000-0";
    let result = conn
        .command(&[b"EVAL", script, b"1", b"s", record])
        .unwrap();
    assert!(
        result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
        "{}",
        String::from_utf8_lossy(&result)
    );
    for code in [
        b"return redis.call('XADD',KEYS[1],'IDMP','p','t','*','f','v')".as_slice(),
        b"return redis.call('XADD',KEYS[1],'IDMPAUTO','p','*','f','v')".as_slice(),
    ] {
        let result = conn.command(&[b"EVAL", code, b"1", b"s"]).unwrap();
        assert!(
            result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
            "{}",
            String::from_utf8_lossy(&result)
        );
    }
    assert_eq!(conn.command(&[b"XLEN", b"s"]).unwrap(), b":1\r\n");
    let invalid_id = conn
        .command(&[
            b"EVAL",
            b"return redis.call('XADD',KEYS[1],'IDMP','p','t','1-0','f','v')",
            b"1",
            b"s",
        ])
        .unwrap();
    assert!(
        invalid_id
            .windows(b"auto-generated IDs".len())
            .any(|w| w == b"auto-generated IDs")
    );
    let missing = conn
        .command(&[b"EVAL", script, b"1", b"s", b"4102444800000-1"])
        .unwrap();
    assert!(
        missing
            .windows(b"No such message".len())
            .any(|w| w == b"No such message"),
        "{}",
        String::from_utf8_lossy(&missing)
    );
    let config = b"return redis.call('XCFGSET',KEYS[1],'IDMP-MAXSIZE',ARGV[1])";
    let result = conn
        .command(&[b"EVAL", config, b"1", b"s", b"100"])
        .unwrap();
    assert!(
        result.starts_with(b"-ERR") && result.windows(11).any(|w| w == b"work budget"),
        "{}",
        String::from_utf8_lossy(&result)
    );
    let invalid = conn.command(&[b"EVAL", config, b"1", b"s", b"0"]).unwrap();
    assert!(
        invalid
            .windows(b"IDMP-MAXSIZE must be between".len())
            .any(|w| w == b"IDMP-MAXSIZE must be between")
    );
    let absent = conn
        .command(&[b"EVAL", config, b"1", b"missing", b"0"])
        .unwrap();
    assert!(
        absent
            .windows(b"no such key".len())
            .any(|w| w == b"no such key")
    );
    let info = conn.command(&[b"XINFO", b"STREAM", b"s"]).unwrap();
    assert!(info.windows(8).any(|w| w == b":16384\r\n"));
    assert_eq!(
        conn.command(&[b"XIDMPRECORD", b"s", b"p", b"t", record])
            .unwrap(),
        b"+OK\r\n"
    );
    let info = conn.command(&[b"XINFO", b"STREAM", b"s"]).unwrap();
    assert!(info.windows(8).any(|w| w == b":16385\r\n"));
    assert!(
        conn.command(&[b"XADD", b"small", record, b"f", b"v"])
            .unwrap()
            .starts_with(b"$")
    );
    assert_eq!(
        conn.command(&[b"EVAL", script, b"1", b"small", record])
            .unwrap(),
        b"+OK\r\n"
    );
    let result = conn
        .command(&[
            b"EVAL",
            b"return redis.call('XADD',KEYS[1],'IDMP','p','new','*','f','v')",
            b"1",
            b"small",
        ])
        .unwrap();
    assert!(result.starts_with(b"$"));
    assert_eq!(conn.command(&[b"XLEN", b"small"]).unwrap(), b":2\r\n");
    let result = conn
        .command(&[b"XADD", b"s", b"IDMP", b"p", b"new", b"*", b"f", b"v"])
        .unwrap();
    assert!(result.starts_with(b"$"));
    assert_eq!(conn.command(&[b"XLEN", b"s"]).unwrap(), b":2\r\n");
    assert_eq!(
        conn.command(&[b"EVAL", config, b"1", b"small", b"100"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        conn.command(&[b"XCFGSET", b"s", b"IDMP-MAXSIZE", b"100"])
            .unwrap(),
        b"+OK\r\n"
    );
    Native::new(&store)
        .visit_xinfo_stream(b"s", |info| {
            assert_eq!(info.producer.entries, 0);
            assert_eq!(info.producer.added, 16_386);
            assert_eq!(info.producer.max_size, 100);
            Ok(())
        })
        .unwrap();
}

#[test]
fn append_group_trim_checks_directory_and_preserves_atomicity() {
    use nazo_state::{
        ByteStore, Change,
        native::{
            Native, NativeBackend,
            stream_snapshot::{Consumer, Group, read, write},
        },
    };
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let id = (4_102_444_800_000, 0);
    for key in [b"acked".as_slice(), b"delref"] {
        native
            .xadd(key, b"4102444800000-0", &[(b"f", b"v")])
            .unwrap();
        store
            .native_update(key, |row| {
                let mut image = read(row.unwrap().value, 0).unwrap();
                image.groups = vec![Group {
                    name: b"g".to_vec(),
                    last: id,
                    entries_read: Some(1),
                    pending: vec![],
                    consumers: (0u32..16_384)
                        .map(|i| Consumer {
                            name: i.to_le_bytes().to_vec(),
                            seen_at: 0,
                            active_at: None,
                        })
                        .collect(),
                }];
                let raw = write(&image, 0).unwrap();
                assert!(raw.len() < 1024 * 1024);
                (Change::set(raw), ())
            })
            .unwrap();
    }
    let app = EmbeddedCommands::memory(&store);
    let mut conn = app.connect(RespVersion::Resp2);
    let code =
        b"return redis.call('XADD',KEYS[1],'MAXLEN',ARGV[1],ARGV[2],'4102444800000-1','f','v')";
    for (key, policy) in [
        (b"acked".as_slice(), b"ACKED".as_slice()),
        (b"delref", b"DELREF"),
    ] {
        let result = conn
            .command(&[b"EVAL", code, b"1", key, b"0", policy])
            .unwrap();
        assert!(
            result.starts_with(b"-ERR")
                && result
                    .windows(b"work exceeds budget".len())
                    .any(|w| w == b"work exceeds budget"),
            "{}",
            String::from_utf8_lossy(&result)
        );
        assert_eq!(conn.command(&[b"XLEN", key]).unwrap(), b":1\r\n");
        native
            .visit_xinfo_groups(key, |g| {
                assert_eq!(g.consumers, 16_384);
                Ok(())
            })
            .unwrap();
        // No trim is actually performed for this threshold, even with many consumers.
        let result = conn
            .command(&[b"EVAL", code, b"1", key, b"2", policy])
            .unwrap();
        assert!(
            result.starts_with(b"$"),
            "{}",
            String::from_utf8_lossy(&result)
        );
        assert_eq!(conn.command(&[b"XLEN", key]).unwrap(), b":2\r\n");
        // Ordinary callers retain their unbounded group-reference trim.
        let result = conn
            .command(&[
                b"XADD",
                key,
                b"MAXLEN",
                b"0",
                policy,
                b"4102444800000-2",
                b"f",
                b"v",
            ])
            .unwrap();
        assert!(
            result.starts_with(b"$"),
            "{}",
            String::from_utf8_lossy(&result)
        );
        let count = if policy == b"ACKED" {
            b":2\r\n".as_slice()
        } else {
            b":0\r\n".as_slice()
        };
        assert_eq!(conn.command(&[b"XLEN", key]).unwrap(), count);
    }
}
