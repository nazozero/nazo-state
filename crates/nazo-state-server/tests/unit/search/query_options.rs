use super::{Cursor, options};
use crate::resp::Args;

#[test]
fn counted_options_preserve_field_order_and_deduplicate_keys() {
    let args = Args::from_spans(
        b"INFIELDS2bbINKEYS2aaNOCONTENT",
        &[
            (0, 8),
            (8, 9),
            (9, 10),
            (10, 11),
            (11, 17),
            (17, 18),
            (18, 19),
            (19, 20),
            (20, 29),
        ],
    );
    let parsed = options(&mut Cursor { a: args, i: 0 }, &Default::default()).unwrap();
    assert_eq!(parsed.in_fields.unwrap(), [b"b", b"b"]);
    assert_eq!(parsed.keys.unwrap().into_iter().collect::<Vec<_>>(), [b"a"]);
    assert!(parsed.no_content);
}

#[test]
fn counted_options_reject_truncated_lists() {
    for name in [b"INFIELDS".as_slice(), b"INKEYS"] {
        let mut bytes = name.to_vec();
        bytes.extend_from_slice(b"2x");
        let end = name.len();
        let spans = [(0, end), (end, end + 1), (end + 1, end + 2)];
        let args = Args::from_spans(&bytes, &spans);
        let error = options(&mut Cursor { a: args, i: 0 }, &Default::default())
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "ERR invalid argument count");
    }
}

#[test]
fn sort_key_bytes_match_expression_output_without_expanding_dual_values() {
    use nazo_state::native::search::expression::{DualValue, Value};
    use std::borrow::Cow;

    for value in [
        Value::Missing,
        Value::Null,
        Value::Number(-f64::NAN),
        Value::Number(-0.0),
        Value::Bytes(Cow::Borrowed(b"text")),
        Value::Array(Vec::new()),
        Value::Map(Vec::new()),
        Value::Dual(Box::new(DualValue {
            value: Value::Bytes(Cow::Borrowed(b"first")),
            rendered: Cow::Borrowed(br#"["first", "second"]"#),
            render_first: false,
        })),
    ] {
        let expected = value.clone().into_logical().output();
        assert_eq!(value.output_ref().as_deref(), expected.as_deref());
    }
}

#[cfg(feature = "lua")]
#[test]
fn script_nocontent_emits_borrowed_native_ids_without_wire() {
    use crate::{commands::NativeExecution, engine::ReadReply, resp_codec::RespVersion};
    use nazo_state::{ByteStore, DatabaseId};
    let db = ByteStore::new(4);
    let catalog = crate::search::Catalog::default();
    let scope = catalog.scope(false);
    let mut out = Vec::new();
    scope
        .run(
            &db,
            DatabaseId(0),
            Args::Borrowed(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"tag",
                b"TAG",
            ]),
            RespVersion::Resp2,
            &mut out,
        )
        .unwrap();
    assert_eq!(out, b"+OK\r\n");
    out.clear();
    crate::engine::execute_version(
        &db,
        Args::Borrowed(&[b"HSET", b"doc:name", b"tag", b"live"]),
        &mut out,
        RespVersion::Resp2,
    )
    .unwrap();
    assert_eq!(out, b":1\r\n");
    scope.finish(&db).unwrap();
    out.clear();
    let mut emitted = 0;
    let mut sink = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        let ReadReply::SearchIds(ids) = reply else {
            panic!("expected borrowed search page")
        };
        assert_eq!(ids.meta.total, 1);
        assert_eq!(ids.names, [b"doc:name".as_slice()]);
        emitted += 1;
    };
    let mut execution = NativeExecution {
        budget: crate::script_budget::EXECUTION,
        sink: Some(&mut sink),
    };
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        scope
            .run_with_budget(
                &db,
                DatabaseId(0),
                Args::Borrowed(&[b"FT.SEARCH", b"idx", b"@tag:{live}", b"NOCONTENT"]),
                version,
                &mut out,
                &mut execution,
            )
            .unwrap();
    }
    assert_eq!(emitted, 2);
    assert!(out.is_empty());
    let mut emitted = 0;
    let mut sink = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        let ReadReply::SearchFields(page) = reply else {
            panic!("expected projected fields")
        };
        assert_eq!(page.meta.total, 1);
        let mut rows = page.rows();
        let (name, fields) = rows.next().unwrap();
        assert_eq!(name, b"doc:name");
        assert_eq!(
            fields.collect::<Vec<_>>(),
            [(b"tag".as_slice(), Some(b"live".as_slice()))]
        );
        assert!(rows.next().is_none());
        emitted += 1;
    };
    let mut execution = NativeExecution {
        budget: crate::script_budget::EXECUTION,
        sink: Some(&mut sink),
    };
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        scope
            .run_with_budget(
                &db,
                DatabaseId(0),
                Args::Borrowed(&[
                    b"FT.SEARCH",
                    b"idx",
                    b"@tag:{live}",
                    b"RETURN",
                    b"1",
                    b"tag",
                ]),
                version,
                &mut out,
                &mut execution,
            )
            .unwrap();
    }
    assert_eq!(emitted, 2);
    assert!(out.is_empty());
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    assert_eq!(std::mem::size_of::<ReadReply<'_>>(), 24);
}

#[cfg(feature = "lua")]
#[test]
fn search_policy_limits_actual_replies_without_requiring_a_typed_sink() {
    use crate::{
        commands::{ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits},
        resp_codec::RespVersion,
    };
    use nazo_state::{ByteStore, DatabaseId};
    const FULL: ExecutionLimits = match crate::script_budget::EXECUTION {
        ExecutionBudget::Limited(limits) => *limits,
        ExecutionBudget::Service => panic!("expected numeric policy"),
    };
    const SMALL: ExecutionLimits = ExecutionLimits {
        reply: ReplyLimits {
            nodes: 2,
            value_bytes: 8,
            frame_bytes: 32,
        },
        ..FULL
    };
    const FRAME: ExecutionLimits = ExecutionLimits {
        reply: ReplyLimits {
            nodes: 128,
            value_bytes: 4096,
            frame_bytes: 256,
        },
        ..FULL
    };

    let db = ByteStore::new(4);
    let catalog = crate::search::Catalog::default();
    let scope = catalog.scope(false);
    let mut wire = Vec::new();
    scope
        .run(
            &db,
            DatabaseId(0),
            Args::Borrowed(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"doc:",
                b"SCHEMA",
                b"tag",
                b"TAG",
            ]),
            RespVersion::Resp2,
            &mut wire,
        )
        .unwrap();
    assert_eq!(wire, b"+OK\r\n");
    for (key, value) in [
        (b"doc:1".as_slice(), b"live".as_slice()),
        (b"doc:2", b"other"),
    ] {
        wire.clear();
        crate::engine::execute_version(
            &db,
            Args::Borrowed(&[b"HSET", key, b"tag", value]),
            &mut wire,
            RespVersion::Resp2,
        )
        .unwrap();
        assert_eq!(wire, b":1\r\n");
    }
    scope.finish(&db).unwrap();
    let run = |args: &[&[u8]], version, budget| {
        let mut wire = Vec::new();
        let mut execution = NativeExecution { budget, sink: None };
        scope.run_with_budget(
            &db,
            DatabaseId(0),
            Args::Borrowed(args),
            version,
            &mut wire,
            &mut execution,
        )?;
        Ok::<_, std::io::Error>(wire)
    };
    let cases: &[&[&[u8]]] = &[
        &[b"FT.SEARCH", b"idx", b"*", b"NOCONTENT"],
        &[b"FT.SEARCH", b"idx", b"*", b"RETURN", b"1", b"tag"],
        &[b"FT.SEARCH", b"idx", b"*", b"WITHSCORES"],
        &[b"FT.MGET", b"idx", b"doc:1", b"doc:2"],
        &[b"FT.TAGVALS", b"idx", b"tag"],
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for args in cases {
            let ordinary = run(args, version, ExecutionBudget::Service).unwrap();
            let limited = run(args, version, ExecutionBudget::Limited(&FULL)).unwrap();
            assert_eq!(limited, ordinary, "{args:?} {version:?}");
            assert!(
                run(args, version, ExecutionBudget::Limited(&SMALL))
                    .is_ok_and(|wire| wire.starts_with(b"-ERR")
                        && wire.windows(6).any(|part| part == b"budget")),
                "{args:?}"
            );
        }
        for args in [
            [b"FT.INFO".as_slice(), b"idx"].as_slice(),
            [
                b"FT.PROFILE".as_slice(),
                b"idx",
                b"SEARCH",
                b"QUERY",
                b"*",
                b"NOCONTENT",
            ]
            .as_slice(),
            [
                b"FT.PROFILE".as_slice(),
                b"idx",
                b"AGGREGATE",
                b"QUERY",
                b"*",
            ]
            .as_slice(),
        ] {
            let response = run(args, version, ExecutionBudget::Limited(&FULL)).unwrap();
            assert!(matches!(response.first(), Some(b'*' | b'%')), "{args:?}");
            assert!(
                run(args, version, ExecutionBudget::Limited(&FRAME))
                    .is_ok_and(|wire| wire.starts_with(b"-ERR")
                        && wire.windows(6).any(|part| part == b"budget")),
                "{args:?}"
            );
        }
    }
}

#[test]
fn native_query_deadline_is_an_application_reply_not_a_transport_failure() {
    use nazo_state::native::search::{QueryOptions, QueryTimeout};
    let options = QueryOptions {
        deadline: Some(std::time::Instant::now()),
        ..Default::default()
    };
    let error = options.check_deadline().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(error.get_ref().unwrap().is::<QueryTimeout>());
    assert!(crate::search::application_error(&error));
    let mut out = Vec::new();
    crate::search::error_reply(&mut out, &error);
    assert_eq!(out, b"-SEARCH_TIMEOUT Timeout limit was reached\r\n");
    let unrelated = std::io::Error::new(std::io::ErrorKind::TimedOut, "storage wait");
    assert!(!crate::search::application_error(&unrelated));
}
