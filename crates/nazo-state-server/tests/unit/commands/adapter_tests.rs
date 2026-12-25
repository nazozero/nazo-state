use super::{Adapter, Change, Native, NativeBackend, io};
use nazo_state::{ByteStore, native::WriteIntent};
#[test]
fn indexed_and_unindexed_replies() {
    let db = ByteStore::new(4);
    let adapter = Adapter::new(&db);
    let native = Native::new(&adapter);
    native.set(b"a", b"42").unwrap();
    assert!(!native.set_nx(b"a", b"other").unwrap());
    assert!(native.set_nx(b"b", b"initial").unwrap());
    assert_eq!(native.incr(b"a", 2).unwrap(), 44);
    assert_eq!(native.decr(b"a", 2).unwrap(), 42);
    assert_eq!(native.append(b"a", b"0").unwrap(), 3);
    assert_eq!(
        native.mget(&[b"a", b"c", b"b"]).unwrap(),
        vec![Some(b"420".to_vec()), None, Some(b"initial".to_vec())]
    );
    assert_eq!(
        native
            .mread(&[b"a", b"b", b"c"], |rows| rows.iter().flatten().count())
            .unwrap(),
        2
    );
    assert_eq!(native.hset(b"h", b"x", b"z").unwrap(), 1);
    assert_eq!(native.sadd(b"s", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.srem(b"s", &[b"y"]).unwrap(), 1);
    assert_eq!(native.zadd(b"z", b"x", 1.).unwrap(), 1);
    assert!(native.del(b"s").unwrap());
    assert!(!native.del(b"s").unwrap());
}
#[test]
fn prepared_bytes_preserve_or_propagate_errors() {
    let db = ByteStore::new(4);
    let a = Adapter::new(&db);
    let native = Native::new(&a);
    assert_eq!(native.lpush(b"l", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.rpop(b"l").unwrap(), Some(b"x".to_vec()));
    native.ltrim(b"l", 0, 0).unwrap();
    assert_eq!(native.lpop(b"l").unwrap(), Some(b"z".to_vec()));
    assert_eq!(native.lpop(b"l").unwrap(), None);
    native.set(b"l", b"string").unwrap();
    assert!(native.lpush(b"l", &[b"invalid"]).is_err());
    let reply: io::Result<()> = a.native_byte_edit(b"l", WriteIntent::All, |_| {
        Err(io::ErrorKind::AlreadyExists.into())
    });
    assert_eq!(reply.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(native.get(b"l").unwrap(), Some(b"string".to_vec()));
}
#[test]
fn transactions_and_noncopy_outputs_survive() {
    let db = ByteStore::new(4);
    let a = Adapter::new(&db);
    let owned = String::from("test");
    let borrowed = &owned;
    assert_eq!(
        a.native_indexed_update(b"k", WriteIntent::All, |_| (Change::set(vec![4]), borrowed))
            .unwrap(),
        "test"
    );
    let moved = String::from("moved");
    let result = a
        .native_transaction(&[b"k"], |rows| {
            Ok((
                vec![Change::Keep.into()],
                (rows[0].unwrap().value.len(), moved),
            ))
        })
        .unwrap();
    assert_eq!(result, (1, String::from("moved")));
    let result: io::Result<()> =
        a.native_indexed_transaction(&[b"k"], |_| Err(io::ErrorKind::Interrupted.into()));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let result = a
        .native_indexed_rename(&[b"k", b"j"], |entries| {
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::set(entries[0].unwrap().value.to_vec()).into(),
                ],
                7,
            ))
        })
        .unwrap();
    assert_eq!(result, 7);
    assert!(
        a.native_read_many(&[b"k", b"j"], |rows| rows[0].is_none()
            && rows[1] == Some(&[4]))
            .unwrap()
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_sorted_range_counts_wire_bytes_before_copying_members() {
    use super::{Args, NativeExecution, ReadReply, RespVersion, execute};

    let db = ByteStore::new(4);
    let native = Native::new(Adapter::new(&db));
    // Two six-digit bulk lengths contribute 22 bytes of framing plus "*2\r\n".
    let n = (crate::script_budget::SCRIPT_FRAME_BYTES - 26) / 2;
    let a = vec![b'a'; n];
    let b = vec![b'b'; n];
    native.zadd(b"z", &a, 1.).unwrap();
    native.zadd(b"z", &b, 2.).unwrap();
    let words = [b"ZRANGE".as_slice(), b"z", b"0", b"-1"];
    let mut out = Vec::new();
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        let ReadReply::Array(values) = reply else {
            panic!("expected borrowed array")
        };
        assert_eq!(values, &[Some(a.as_slice()), Some(b.as_slice())]);
        assert_eq!(
            crate::resp::array_size_version(values, RespVersion::Resp2).unwrap(),
            crate::script_budget::SCRIPT_FRAME_BYTES
        );
        seen = true;
    };
    assert!(
        execute(
            &db,
            words[0],
            Args::Borrowed(&words),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            }
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    native.zadd(b"z", b"c", 3.).unwrap();
    let mut reject = |_: &mut Vec<u8>, _: ReadReply<'_>| panic!("oversized reply reached the sink");
    assert!(
        execute(
            &db,
            words[0],
            Args::Borrowed(&words),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut reject)
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"-ERR command reply exceeds budget\r\n");
    assert_eq!(native.zcard(b"z").unwrap(), 3);
}

#[cfg(feature = "lua")]
#[test]
fn native_reply_sink_preserves_stream_reply_with_no_wire_frame() {
    use super::{Args, NativeExecution, ReadReply, RespVersion, execute};
    let db = ByteStore::new(4);
    let args: &[&[u8]] = &[b"XADD", b"stream", b"1-0", b"field", b"value"];
    let mut out = Vec::new();
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        assert!(matches!(
            reply,
            ReadReply::Value {
                bytes: Some(b"1-0"),
                ..
            }
        ));
        seen = true;
    };
    assert!(
        execute(
            &db,
            b"XADD",
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            },
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert_eq!(Native::new(Adapter::new(&db)).xlen(b"stream").unwrap(), 1);
}

#[cfg(feature = "lua")]
#[test]
fn native_reply_sink_borrows_hash_members_in_key_order() {
    use super::{Args, ExecutionBudget, NativeExecution, ReadReply, RespVersion, execute};
    let db = ByteStore::new(4);
    Native::new(Adapter::new(&db))
        .hset(b"hash", b"present", b"a\0\xff")
        .unwrap();
    let args: &[&[u8]] = &[b"HMGET", b"hash", b"present", b"missing", b"present"];
    let mut out = Vec::new();
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        match reply {
            ReadReply::Array(items) => assert_eq!(
                items,
                &[Some(b"a\0\xff".as_slice()), None, Some(b"a\0\xff")]
            ),
            _ => panic!("expected borrowed bulk array"),
        }
        seen = true;
    };
    assert!(
        execute(
            &db,
            b"HMGET",
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp3,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            },
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert!(
        execute(
            &db,
            b"HMGET",
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp3,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            },
        )
        .unwrap()
    );
    assert_eq!(out, b"*3\r\n$3\r\na\0\xff\r\n_\r\n$3\r\na\0\xff\r\n");
}

#[cfg(all(feature = "lua", feature = "json"))]
#[test]
fn native_json_edit_reply_projects_without_wire() {
    use super::{Args, ExecutionBudget, NativeExecution, ReadReply, RespVersion, execute};
    let db = ByteStore::new(4);
    let mut out = Vec::new();
    let set: &[&[u8]] = &[b"JSON.SET", b"doc", b"$", br#"{"n":2,"a":[1],"b":true}"#];
    assert!(
        execute(
            &db,
            set[0],
            Args::Borrowed(set),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"+OK\r\n");
    out.clear();
    let args: &[&[u8]] = &[b"JSON.NUMINCRBY", b"doc", b"$.n", b"0.5"];
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        match reply {
            ReadReply::JsonValues(page) => {
                assert!(page.array && !page.expanded);
                assert_eq!(page.values, &[Some(serde_json::json!(2.5))]);
            }
            _ => panic!("expected native JSON numeric projection"),
        }
        seen = true;
    };
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp3,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            }
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert_eq!(std::mem::size_of::<ReadReply<'_>>(), 24);
    let toggle: &[&[u8]] = &[b"JSON.TOGGLE", b"doc", b".b"];
    for (version, expected) in [
        (RespVersion::Resp2, b"$5\r\nfalse\r\n".as_slice()),
        (RespVersion::Resp3, b"$4\r\ntrue\r\n"),
    ] {
        assert!(
            execute(
                &db,
                toggle[0],
                Args::Borrowed(toggle),
                &mut out,
                version,
                NativeExecution {
                    budget: ExecutionBudget::Service,
                    sink: None
                }
            )
            .unwrap()
        );
        assert_eq!(out, expected);
        out.clear();
    }
}

#[cfg(all(feature = "lua", feature = "json"))]
#[test]
fn native_json_read_reply_borrows_object_keys_without_wire() {
    use super::{Args, ExecutionBudget, NativeExecution, ReadReply, RespVersion, execute};
    use crate::engine::JsonAtom;
    let db = ByteStore::new(4);
    let mut out = Vec::new();
    let set: &[&[u8]] = &[b"JSON.SET", b"doc", b"$", br#"{"o":{"a":1,"b":2}}"#];
    assert!(
        execute(
            &db,
            set[0],
            Args::Borrowed(set),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    out.clear();
    let args: &[&[u8]] = &[b"JSON.OBJKEYS", b"doc", b"$.o"];
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        match reply {
            ReadReply::JsonRead(page) => {
                assert!(page.array && !page.extra);
                let JsonAtom::Keys(map) = &page.atoms[0] else {
                    panic!("expected borrowed keys")
                };
                assert_eq!(
                    map.keys().map(String::as_str).collect::<Vec<_>>(),
                    ["a", "b"]
                );
            }
            _ => panic!("expected native JSON projection"),
        }
        seen = true;
    };
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp3,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            }
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert_eq!(std::mem::size_of::<ReadReply<'_>>(), 24);
}

#[cfg(all(feature = "lua", feature = "json"))]
#[test]
fn native_json_document_reply_borrows_projection_without_wire() {
    use super::{Args, ExecutionBudget, NativeExecution, ReadReply, RespVersion, execute};
    let db = ByteStore::new(4);
    let mut out = Vec::new();
    let set: &[&[u8]] = &[b"JSON.SET", b"doc", b"$", br#"{"o":{"a":1}}"#];
    assert!(
        execute(
            &db,
            set[0],
            Args::Borrowed(set),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    out.clear();
    let args: &[&[u8]] = &[b"JSON.GET", b"doc", b"FORMAT", b"EXPAND", b"$.o"];
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        match reply {
            ReadReply::JsonDocument(page) => {
                assert_eq!(page.groups.len(), 1);
                assert!(
                    matches!(&page.groups[0][0], crate::engine::JsonDocumentItem::Borrowed(value) if value.is_object())
                );
            }
            _ => panic!("expected borrowed native projection"),
        }
        seen = true;
    };
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(args),
            &mut out,
            RespVersion::Resp3,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            }
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert_eq!(std::mem::size_of::<ReadReply<'_>>(), 24);
}

#[cfg(feature = "lua")]
#[test]
fn constrained_native_wire_reply_uses_actual_limits_without_a_sink() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    use crate::commands::CommandBudget as _;
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 8,
        reply: ReplyLimits {
            nodes: 2,
            value_bytes: 8,
            frame_bytes: 128,
        },
        canonical_set_order: false,
        pattern_bytes: 3,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(11),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    let constrained = ExecutionBudget::Limited(&LIMIT);
    assert!(!constrained.canonical_set_order());
    assert_eq!(constrained.pattern_bytes(), Some(3));
    let db = ByteStore::new(4);
    let native = Native::new(Adapter::new(&db));
    native.zadd(b"z", b"a", 1.).unwrap();
    native.zadd(b"z", b"b", 2.).unwrap();
    let words = [b"ZRANGE".as_slice(), b"z", b"0", b"-1"];
    let mut out = Vec::new();
    assert!(
        execute(
            &db,
            words[0],
            Args::Borrowed(&words),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: constrained,
                sink: None
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"-ERR script sorted-set read exceeds budget\r\n");
    out.clear();
    assert!(
        execute(
            &db,
            words[0],
            Args::Borrowed(&words),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"*2\r\n$1\r\na\r\n$1\r\nb\r\n");
}

#[cfg(all(feature = "lua", feature = "probabilistic"))]
#[test]
fn constrained_sketch_wire_dispatch_enforces_concrete_work_and_storage_limits() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 1,
        reply: ReplyLimits {
            nodes: 128,
            value_bytes: 256,
            frame_bytes: 512,
        },
        canonical_set_order: false,
        pattern_bytes: 16,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    let db = ByteStore::new(4);
    let reserve = [b"BF.RESERVE".as_slice(), b"bloom", b"0.01", b"100000"];
    let query = [b"BF.EXISTS".as_slice(), b"bloom", b"item"];
    let run = |words: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                words[0],
                Args::Borrowed(words),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap()
        );
        out
    };
    let limited = ExecutionBudget::Limited(&LIMIT);
    assert!(run(&reserve, limited).starts_with(b"-ERR"));
    assert!(db.read(b"bloom", |row| row.is_none()));
    assert_eq!(run(&reserve, ExecutionBudget::Service), b"+OK\r\n");
    assert!(run(&query, limited).starts_with(b"-ERR script sketch query exceeds work budget"));
    assert_eq!(run(&query, ExecutionBudget::Service), b":0\r\n");
}

#[cfg(all(feature = "lua", feature = "vector"))]
#[test]
fn constrained_vector_wire_dispatch_enforces_limits_without_a_sink() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 1,
        reply: ReplyLimits {
            nodes: 2,
            value_bytes: 32,
            frame_bytes: 512,
        },
        canonical_set_order: false,
        pattern_bytes: 16,
        vector_work: 2,
        vector_filter_bytes: 16,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    let db = ByteStore::new(4);
    let add = [
        b"VADD".as_slice(),
        b"vec",
        b"VALUES",
        b"3",
        b"1",
        b"2",
        b"3",
        b"member",
    ];
    let card = [b"VCARD".as_slice(), b"vec"];
    let emb = [b"VEMB".as_slice(), b"vec", b"member"];
    let run = |words: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                words[0],
                Args::Borrowed(words),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap()
        );
        out
    };
    let limited = ExecutionBudget::Limited(&LIMIT);
    assert!(run(&add, limited).starts_with(b"-ERR vector update exceeds work budget"));
    assert_eq!(run(&card, ExecutionBudget::Service), b":0\r\n");
    assert_eq!(run(&add, ExecutionBudget::Service), b":1\r\n");
    assert_eq!(run(&card, limited), b":1\r\n");
    assert!(run(&emb, limited).starts_with(b"-ERR command reply exceeds budget"));
    assert!(run(&emb, ExecutionBudget::Service).starts_with(b"*3\r\n"));
}

#[cfg(all(feature = "lua", feature = "timeseries"))]
#[test]
fn constrained_series_wire_dispatch_bounds_metadata_and_reply_without_sink() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 1,
        reply: ReplyLimits {
            nodes: 3,
            value_bytes: 256,
            frame_bytes: 512,
        },
        canonical_set_order: false,
        pattern_bytes: 16,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    const REPLY_LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 128,
        ..LIMIT
    };
    let db = ByteStore::new(4);
    let run = |words: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                words[0],
                Args::Borrowed(words),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap()
        );
        out
    };
    let service = ExecutionBudget::Service;
    assert_eq!(
        run(
            &[
                b"TS.CREATE",
                b"series",
                b"LABELS",
                b"a",
                b"one",
                b"b",
                b"two"
            ],
            service
        ),
        b"+OK\r\n"
    );
    assert_eq!(run(&[b"TS.ADD", b"series", b"1", b"2"], service), b":1\r\n");
    let range = [b"TS.RANGE".as_slice(), b"series", b"-", b"+"];
    let get = [b"TS.GET".as_slice(), b"series"];
    let read = [b"TS.READ".as_slice(), b"series", b"+"];
    assert!(
        run(&read, ExecutionBudget::Limited(&LIMIT))
            .starts_with(b"-ERR time-series work exceeds budget")
    );
    assert!(
        run(&get, ExecutionBudget::Limited(&LIMIT))
            .starts_with(b"-ERR time-series work exceeds budget")
    );
    assert!(
        run(&range, ExecutionBudget::Limited(&LIMIT))
            .starts_with(b"-ERR time-series work exceeds budget")
    );
    assert!(
        run(&range, ExecutionBudget::Limited(&REPLY_LIMIT))
            .starts_with(b"-ERR command reply exceeds budget")
    );
    assert!(run(&range, service).starts_with(b"*1\r\n*2\r\n"));
}

#[cfg(feature = "lua")]
#[test]
fn constrained_stream_wire_dispatch_checks_native_reply_before_mutating_pending() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 128,
        reply: ReplyLimits {
            nodes: 2,
            value_bytes: 256,
            frame_bytes: 512,
        },
        canonical_set_order: false,
        pattern_bytes: 16,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    const WORK_LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 1,
        ..LIMIT
    };
    let db = ByteStore::new(4);
    let run = |args: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                args[0],
                Args::Borrowed(args),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap()
        );
        out
    };
    let service = ExecutionBudget::Service;
    assert_eq!(
        run(&[b"XADD", b"s", b"1-0", b"f", b"v"], service),
        b"$3\r\n1-0\r\n"
    );
    assert_eq!(
        run(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"], service),
        b"+OK\r\n"
    );
    let range = [b"XRANGE".as_slice(), b"s", b"-", b"+"];
    assert!(
        run(&range, ExecutionBudget::Limited(&LIMIT))
            .starts_with(b"-ERR command reply exceeds budget")
    );
    assert!(run(&range, service).starts_with(b"*1\r\n"));
    let delivery = [
        b"XREADGROUP".as_slice(),
        b"GROUP",
        b"g",
        b"c",
        b"COUNT",
        b"1",
        b"STREAMS",
        b"s",
        b">",
    ];
    assert!(run(&delivery, service).starts_with(b"*1\r\n"));
    let pending = [b"XPENDING".as_slice(), b"s", b"g", b"-", b"+", b"10"];
    let before = run(&pending, service);
    assert!(before.windows(7).any(|s| s == b"$1\r\nc\r\n"));
    let claim = [b"XCLAIM".as_slice(), b"s", b"g", b"z", b"0", b"1-0"];
    assert!(
        run(&claim, ExecutionBudget::Limited(&LIMIT))
            .starts_with(b"-ERR command reply exceeds budget")
    );
    let after = run(&pending, service);
    assert!(after.windows(7).any(|s| s == b"$1\r\nc\r\n"));
    assert!(
        run(
            &[b"XPENDING", b"s", b"g"],
            ExecutionBudget::Limited(&WORK_LIMIT)
        )
        .starts_with(b"-ERR stream group work exceeds budget")
    );
    assert!(
        run(
            &[b"XCLAIM", b"s", b"g", b"z", b"0", b"1-0", b"JUSTID"],
            service
        )
        .starts_with(b"*1\r\n")
    );
    assert!(
        run(&pending, service)
            .windows(7)
            .any(|s| s == b"$1\r\nz\r\n")
    );
}

#[cfg(feature = "lua")]
#[test]
fn native_wire_collection_and_lcs_admit_concrete_limits_without_sink() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 2,
        reply: ReplyLimits {
            nodes: 2,
            value_bytes: 8,
            frame_bytes: 64,
        },
        canonical_set_order: false,
        pattern_bytes: 16,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    let db = ByteStore::new(4);
    let run = |args: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                args[0],
                Args::Borrowed(args),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap(),
            "command {:?} was not handled",
            args[0]
        );
        out
    };
    let service = ExecutionBudget::Service;
    let limited = ExecutionBudget::Limited(&LIMIT);
    let native = Native::new(Adapter::new(&db));
    native.set(b"a", b"abcdef").unwrap();
    native.set(b"b", b"abzzef").unwrap();
    native.set(b"bits", b"\xff").unwrap();
    native.hset(b"h", b"f", b"v").unwrap();
    native.zadd(b"z", b"a", 1.).unwrap();
    native.zadd(b"z", b"b", 2.).unwrap();
    for cmd in [
        [b"HGETALL".as_slice(), b"h", b"", b""].as_slice(),
        [b"ZMSCORE".as_slice(), b"z", b"a", b"b"].as_slice(),
        [b"BITRANGEINTARRAY".as_slice(), b"bits", b"0", b"0"].as_slice(),
    ] {
        let cmd = if cmd[0] == b"HGETALL" { &cmd[..2] } else { cmd };
        assert!(run(cmd, limited).starts_with(b"-ERR command reply exceeds budget"));
        assert!(run(cmd, service).starts_with(b"*"));
    }
    assert!(run(&[b"LCS", b"a", b"b"], limited).starts_with(b"-ERR Insufficient memory"));
    assert_eq!(run(&[b"LCS", b"a", b"b"], service), b"$4\r\nabef\r\n");
}

#[cfg(all(feature = "lua", feature = "json"))]
#[test]
fn json_multi_selection_uses_one_borrowed_projection_and_actual_reply_limits() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReadReply, ReplyLimits,
        RespVersion, execute,
    };
    use crate::engine::JsonAtom;
    const LIMIT: ExecutionLimits = ExecutionLimits {
        collection_work: 128,
        reply: ReplyLimits {
            nodes: 3,
            value_bytes: 1024,
            frame_bytes: 512,
        },
        canonical_set_order: false,
        pattern_bytes: 32,
        #[cfg(feature = "vector")]
        vector_work: 1024,
        #[cfg(feature = "vector")]
        vector_filter_bytes: 1024,
        #[cfg(feature = "search")]
        search_timeout: std::time::Duration::from_millis(10),
        #[cfg(feature = "search")]
        aggregation_bytes: 4096,
        #[cfg(feature = "search")]
        spelling_work: 32,
    };
    let db = ByteStore::new(4);
    let mut out = Vec::new();
    let setup = [
        b"JSON.SET".as_slice(),
        b"doc",
        b"$",
        br#"{"items":[{"a":1},{"b":2}]}"#,
    ];
    assert!(
        execute(
            &db,
            setup[0],
            Args::Borrowed(&setup),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"+OK\r\n");
    let args = [b"JSON.OBJKEYS".as_slice(), b"doc", b"$.items[*]"];
    out.clear();
    let mut seen = false;
    let mut emit = |wire: &mut Vec<u8>, reply: ReadReply<'_>| {
        assert!(wire.is_empty());
        let ReadReply::JsonRead(page) = reply else {
            panic!("expected native JSON projection")
        };
        assert!(page.array && !page.extra);
        assert_eq!(page.atoms.len(), 2);
        for (atom, key) in page.atoms.iter().zip(["a", "b"]) {
            let JsonAtom::Keys(map) = atom else {
                panic!("expected borrowed map")
            };
            assert!(map.contains_key(key));
        }
        seen = true;
    };
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(&args),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: crate::script_budget::EXECUTION,
                sink: Some(&mut emit)
            }
        )
        .unwrap()
    );
    assert!(seen && out.is_empty());
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(&args),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Limited(&LIMIT),
                sink: None
            }
        )
        .unwrap()
    );
    assert!(out.starts_with(b"-ERR command reply exceeds budget"));
    out.clear();
    assert!(
        execute(
            &db,
            args[0],
            Args::Borrowed(&args),
            &mut out,
            RespVersion::Resp2,
            NativeExecution {
                budget: ExecutionBudget::Service,
                sink: None
            }
        )
        .unwrap()
    );
    assert_eq!(out, b"*2\r\n*1\r\n$1\r\na\r\n*1\r\n$1\r\nb\r\n");
}

#[cfg(feature = "lua")]
#[test]
fn list_position_selection_and_limits_share_the_native_directional_visitor() {
    use super::{
        Args, ExecutionBudget, ExecutionLimits, NativeExecution, ReplyLimits, RespVersion, execute,
    };
    const BASE: ExecutionLimits = match crate::script_budget::EXECUTION {
        ExecutionBudget::Limited(limits) => *limits,
        ExecutionBudget::Service => panic!("missing test budget"),
    };
    const FIT: ExecutionLimits = ExecutionLimits {
        collection_work: 5,
        reply: ReplyLimits {
            nodes: 6,
            ..BASE.reply
        },
        ..BASE
    };
    const WORK: ExecutionLimits = ExecutionLimits {
        collection_work: 2,
        ..FIT
    };
    const REPLY: ExecutionLimits = ExecutionLimits {
        reply: ReplyLimits {
            nodes: 3,
            ..FIT.reply
        },
        ..FIT
    };
    const EXACT: ExecutionLimits = ExecutionLimits {
        reply: ReplyLimits {
            nodes: 4,
            ..FIT.reply
        },
        ..FIT
    };
    let db = ByteStore::new(4);
    Native::new(Adapter::new(&db))
        .rpush(b"list", &[b"a", b"b", b"a", b"c", b"a"])
        .unwrap();
    let run = |args: &[&[u8]], budget| {
        let mut out = Vec::new();
        assert!(
            execute(
                &db,
                args[0],
                Args::Borrowed(args),
                &mut out,
                RespVersion::Resp2,
                NativeExecution { budget, sink: None }
            )
            .unwrap()
        );
        out
    };
    for rank in [-2, -1, 1, 2] {
        let rank = rank.to_string();
        for count in [None, Some("0"), Some("2")] {
            let mut args = vec![b"LPOS".as_slice(), b"list", b"a", b"RANK", rank.as_bytes()];
            if let Some(count) = count {
                args.extend([b"COUNT".as_slice(), count.as_bytes()]);
            }
            let unbounded = run(&args, ExecutionBudget::Service);
            assert_eq!(run(&args, ExecutionBudget::Limited(&FIT)), unbounded);
        }
    }
    let all: &[&[u8]] = &[b"LPOS", b"list", b"a", b"COUNT", b"0"];
    assert!(
        run(all, ExecutionBudget::Limited(&WORK))
            .starts_with(b"-ERR list search exceeds work budget")
    );
    assert!(
        run(all, ExecutionBudget::Limited(&REPLY))
            .starts_with(b"-ERR command reply exceeds budget")
    );
    assert_eq!(
        run(all, ExecutionBudget::Limited(&EXACT)),
        b"*3\r\n:0\r\n:2\r\n:4\r\n"
    );
    let truncated: &[&[u8]] = &[
        b"LPOS", b"list", b"a", b"RANK", b"-1", b"COUNT", b"0", b"MAXLEN", b"2",
    ];
    assert_eq!(
        run(truncated, ExecutionBudget::Limited(&WORK)),
        b"*1\r\n:4\r\n"
    );
}
