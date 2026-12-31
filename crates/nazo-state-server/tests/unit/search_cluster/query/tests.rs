use super::*;
use crate::EmbeddedCommands;
use nazo_state::ByteStore;

fn with_args<T>(command: &[&[u8]], run: impl FnOnce(Args<'_>) -> T) -> T {
    let mut data = Vec::new();
    let spans = command
        .iter()
        .map(|argument| {
            let start = data.len();
            data.extend_from_slice(argument);
            (start, data.len())
        })
        .collect::<Vec<_>>();
    run(Args::from_spans(&data, &spans))
}

fn seed(documents: &[(&[u8], &[u8], &[u8])]) -> ByteStore {
    let store = ByteStore::new(4);
    {
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            client
                .command(&[
                    b"FT.CREATE",
                    b"idx",
                    b"PREFIX",
                    b"1",
                    b"doc:",
                    b"SCHEMA",
                    b"body",
                    b"TEXT",
                    b"rank",
                    b"NUMERIC",
                    b"SORTABLE",
                    b"tie",
                    b"TEXT",
                    b"SORTABLE",
                ])
                .unwrap(),
            resp::OK
        );
        for (key, body, rank) in documents {
            assert_eq!(
                client
                    .command(&[b"HSET", key, b"body", body, b"rank", rank, b"tie", b"same",])
                    .unwrap(),
                b":3\r\n"
            );
        }
    }
    store
}

fn shard(store: &ByteStore, command: &[&[u8]], version: RespVersion) -> (Plan, Batch) {
    let waiters = Waiters::default();
    let _clock = crate::command_clock::CommandClock::enter();
    with_args(command, |args| {
        let plan = waiters.search.query_plan(store, args, version).unwrap();
        let mut output = Vec::new();
        local(store, 0, args, version, 1000, &waiters, &mut output).unwrap();
        let outcome = Outcome::decode(&output).unwrap();
        assert_ne!(
            outcome.reply.first(),
            Some(&b'-'),
            "{:?}",
            String::from_utf8_lossy(&outcome.reply)
        );
        (plan, Batch::decode(outcome.reply).unwrap())
    })
}

fn decode(raw: &[u8], version: RespVersion) -> Frame<'_> {
    let mut decoder = resp_codec::Decoder::default();
    let (frame, length) = decoder
        .decode(raw, version, super::super::transport::limits())
        .unwrap()
        .unwrap();
    assert_eq!(length, raw.len());
    frame
}

fn assert_keys(raw: &[u8], version: RespVersion, total: i64, keys: &[&[u8]]) {
    let reply = decode(raw, version);
    if version == RespVersion::Resp2 {
        let Frame::Array(values) = reply else {
            panic!("expected result array")
        };
        assert_eq!(values[0], Frame::Integer(total));
        assert_eq!(
            values[1..],
            keys.iter().map(|key| Frame::Bulk(key)).collect::<Vec<_>>()
        );
    } else {
        let Frame::Map(fields) = reply else {
            panic!("expected result map")
        };
        let get = |name: &[u8]| {
            &fields
                .iter()
                .find(|(key, _)| *key == Frame::Simple(name))
                .unwrap()
                .1
        };
        assert_eq!(*get(b"total_results"), Frame::Integer(total));
        assert_eq!(*get(b"warning"), Frame::Array(Vec::new()));
        let Frame::Array(rows) = get(b"results") else {
            panic!("expected result rows")
        };
        assert_eq!(rows.len(), keys.len());
        for (row, expected) in rows.iter().zip(keys) {
            let Frame::Map(fields) = row else {
                panic!("expected result fields")
            };
            assert!(fields.contains(&(Frame::Simple(b"id"), Frame::Bulk(expected))));
            assert!(fields.contains(&(Frame::Simple(b"values"), Frame::Array(Vec::new()))));
        }
    }
}

#[test]
fn search_merge_applies_global_numeric_order_and_page_in_both_protocols() {
    let first = seed(&[
        (b"doc:d", b"apple", b"3"),
        (b"doc:b", b"apple", b"1"),
        (b"doc:a", b"apple", b"2"),
    ]);
    let second = seed(&[(b"doc:c", b"apple", b"0")]);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let command: &[&[u8]] = &[
            b"FT.SEARCH",
            b"idx",
            b"*",
            b"NOCONTENT",
            b"SORTBY",
            b"rank",
            b"ASC",
            b"LIMIT",
            b"1",
            b"2",
            b"DIALECT",
            b"2",
        ];
        let (plan, left) = shard(&first, command, version);
        let (_, right) = shard(&second, command, version);
        assert_eq!(left.hits.len(), 3);
        assert_keys(
            &plan.render(&[left, right]).unwrap(),
            version,
            4,
            &[b"doc:b", b"doc:a"],
        );
    }
}

#[test]
fn search_merge_keeps_local_tie_cutoff_before_global_key_tie() {
    let store = seed(&[
        (b"doc:d", b"apple", b"1"),
        (b"doc:c", b"apple", b"1"),
        (b"doc:b", b"apple", b"1"),
        (b"doc:a", b"apple", b"1"),
    ]);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for (counting, total) in [(b"WITHCOUNT".as_slice(), 4), (b"WITHOUTCOUNT", 2)] {
            let command: &[&[u8]] = &[
                b"FT.SEARCH",
                b"idx",
                b"*",
                b"NOCONTENT",
                b"SCORER",
                b"DOCSCORE",
                counting,
                b"LIMIT",
                b"0",
                b"2",
                b"DIALECT",
                b"2",
            ];
            let (plan, batch) = shard(&store, command, version);
            // Redis's local top-k uses document order for equal scores. The
            // coordinator only sees those two candidates and sorts their keys.
            assert_eq!(
                batch
                    .hits
                    .iter()
                    .map(|hit| hit.name.as_slice())
                    .collect::<Vec<_>>(),
                [b"doc:d", b"doc:c"]
            );
            assert_keys(
                &plan.render(&[batch]).unwrap(),
                version,
                total,
                &[b"doc:c", b"doc:d"],
            );
        }
    }
}

#[test]
fn search_merge_sums_withoutcount_shard_counts_instead_of_page_length() {
    let first = seed(&[
        (b"doc:d", b"apple", b"1"),
        (b"doc:c", b"apple", b"1"),
        (b"doc:b", b"apple", b"1"),
        (b"doc:a", b"apple", b"1"),
    ]);
    let second = seed(&[(b"doc:e", b"apple", b"1")]);
    let third = seed(&[(b"doc:g", b"apple", b"1"), (b"doc:f", b"apple", b"1")]);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let command: &[&[u8]] = &[
            b"FT.SEARCH",
            b"idx",
            b"*",
            b"NOCONTENT",
            b"SCORER",
            b"DOCSCORE",
            b"LIMIT",
            b"1",
            b"2",
            b"DIALECT",
            b"4",
        ];
        let (plan, left) = shard(&first, command, version);
        let (_, middle) = shard(&second, command, version);
        let (_, right) = shard(&third, command, version);
        assert_keys(
            &plan.render(&[left, middle, right]).unwrap(),
            version,
            6,
            &[b"doc:c", b"doc:d"],
        );
    }
}

#[test]
fn search_merge_preserves_per_shard_normalized_scores() {
    let first = seed(&[
        (b"doc:a", b"apple", b"1"),
        (b"doc:b", b"apple apple", b"1"),
        (b"doc:c", b"pear pear pear", b"1"),
    ]);
    let second = seed(&[(b"doc:d", b"apple", b"1")]);
    let command: &[&[u8]] = &[
        b"FT.SEARCH",
        b"idx",
        b"apple",
        b"NOCONTENT",
        b"WITHSCORES",
        b"SCORER",
        b"BM25STD.NORM",
        b"LIMIT",
        b"0",
        b"100",
        b"DIALECT",
        b"2",
    ];
    let (plan, left) = shard(&first, command, RespVersion::Resp2);
    let (_, right) = shard(&second, command, RespVersion::Resp2);
    assert_eq!(
        left.hits.iter().map(|hit| hit.score).reduce(f64::max),
        Some(1.0)
    );
    assert_eq!(right.hits[0].score, 1.0);
    let original = left
        .hits
        .iter()
        .chain(&right.hits)
        .map(|hit| (hit.name.clone(), hit.score))
        .collect::<std::collections::BTreeMap<_, _>>();
    let rendered = plan.render(&[left, right]).unwrap();
    let Frame::Array(values) = decode(&rendered, RespVersion::Resp2) else {
        panic!("expected scored rows")
    };
    assert_eq!(values[0], Frame::Integer(3));
    let mut previous = f64::INFINITY;
    for pair in values[1..].as_chunks::<2>().0 {
        let [Frame::Bulk(key), Frame::Bulk(score)] = pair else {
            panic!("expected scored row")
        };
        let score = std::str::from_utf8(score).unwrap().parse::<f64>().unwrap();
        assert_eq!(score, original[*key]);
        assert!(score <= previous);
        previous = score;
    }
}

#[test]
fn search_shard_timeout_returns_protocol_error_or_warning_without_losing_catalog() {
    let store = seed(&[(b"doc:a", b"apple", b"1")]);
    let waiters = Waiters::default();
    let _clock = crate::command_clock::CommandClock::enter();
    with_args(
        &[
            b"FT.SEARCH",
            b"idx",
            b"apple",
            b"NOCONTENT",
            b"TIMEOUT",
            b"0",
        ],
        |args| {
            waiters.search.settings.lock().unwrap().on_timeout =
                crate::search::config::TimeoutPolicy::Fail;
            let mut output = Vec::new();
            local(
                &store,
                0,
                args,
                RespVersion::Resp3,
                0,
                &waiters,
                &mut output,
            )
            .unwrap();
            assert_eq!(
                Outcome::decode(&output).unwrap().reply,
                b"-SEARCH_TIMEOUT Timeout limit was reached\r\n"
            );
            waiters.search.settings.lock().unwrap().on_timeout =
                crate::search::config::TimeoutPolicy::Return;
            output.clear();
            local(
                &store,
                0,
                args,
                RespVersion::Resp3,
                0,
                &waiters,
                &mut output,
            )
            .unwrap();
            let batch = Batch::decode(Outcome::decode(&output).unwrap().reply).unwrap();
            assert!(batch.timed_out);
            assert!(batch.hits.is_empty());
            output.clear();
            local(
                &store,
                0,
                args,
                RespVersion::Resp3,
                1000,
                &waiters,
                &mut output,
            )
            .unwrap();
            let batch = Batch::decode(Outcome::decode(&output).unwrap().reply).unwrap();
            assert!(!batch.timed_out);
            assert_eq!(batch.hits.len(), 1);
        },
    );
}

#[test]
fn ordinary_connections_cannot_request_internal_search_candidates() {
    let store = seed(&[(b"doc:a", b"apple", b"1")]);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let reply = client
        .command(&[
            b"_FT._QUERY",
            b"default",
            b"2",
            b"1000",
            b"FT.SEARCH",
            b"idx",
            b"*",
        ])
        .unwrap();
    assert!(reply.starts_with(b"-ERR unknown command"));
    assert_eq!(
        client
            .command(&[b"FT.SEARCH", b"idx", b"*", b"NOCONTENT"])
            .unwrap(),
        b"*2\r\n:1\r\n$5\r\ndoc:a\r\n"
    );
}

#[test]
fn search_merge_uses_hidden_scores_without_changing_local_optimized_order() {
    let first = seed(&[
        (b"doc:a", b"apple apple apple", b"1"),
        (b"doc:b", b"apple", b"1"),
    ]);
    let second = seed(&[(b"doc:c", b"apple pear", b"1")]);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let command: &[&[u8]] = &[
            b"FT.SEARCH",
            b"idx",
            b"*",
            b"NOCONTENT",
            b"LIMIT",
            b"0",
            b"100",
            b"DIALECT",
            b"4",
        ];
        let (plan, left) = shard(&first, command, version);
        let (_, right) = shard(&second, command, version);
        assert_eq!(
            left.hits
                .iter()
                .map(|hit| hit.name.as_slice())
                .collect::<Vec<_>>(),
            [b"doc:a", b"doc:b"]
        );
        assert!(left.hits[1].score > right.hits[0].score);
        assert!(right.hits[0].score > left.hits[0].score);
        assert_keys(
            &plan.render(&[left, right]).unwrap(),
            version,
            3,
            &[b"doc:b", b"doc:c", b"doc:a"],
        );
    }
}

#[test]
fn search_shard_encoding_error_keeps_local_commit_offset_and_response_frame() {
    let mut batch = Batch {
        total: 1,
        hits: vec![Hit {
            name: b"doc:a".to_vec(),
            score: 1.,
            sort: None,
            body: 0..5,
        }],
        ..Default::default()
    };
    // The native operation has already committed an expiry. A failure while
    // framing its owned result must preserve that exact position for WAIT.
    let mut outcome = Outcome {
        reply: b"row".to_vec(),
        offset: Some(731),
    };
    finish_batch(&mut outcome, &mut batch);
    assert_eq!(outcome.reply, b"-ERR invalid Search row span\r\n");
    let mut wire = Vec::new();
    outcome.encode(&mut wire);
    let decoded = Outcome::decode(&wire).unwrap();
    assert_eq!(decoded.reply, outcome.reply);
    assert_eq!(decoded.offset, Some(731));
    let mut progress = Progress::default();
    progress.record_offset(decoded.offset);
    assert_eq!(progress.own_offset, Some(731));
}

fn vector_shard(rows: &[(&[u8], f32, &[u8])]) -> ByteStore {
    let store = ByteStore::new(4);
    {
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            client
                .command(&[
                    b"FT.CREATE",
                    b"idx",
                    b"SCHEMA",
                    b"rank",
                    b"NUMERIC",
                    b"SORTABLE",
                    b"v",
                    b"VECTOR",
                    b"FLAT",
                    b"6",
                    b"TYPE",
                    b"FLOAT32",
                    b"DIM",
                    b"2",
                    b"DISTANCE_METRIC",
                    b"L2",
                ])
                .unwrap(),
            resp::OK
        );
        for &(key, x, rank) in rows {
            let vector = [x.to_le_bytes(), 0f32.to_le_bytes()].concat();
            assert_eq!(
                client
                    .command(&[b"HSET", key, b"rank", rank, b"v", &vector])
                    .unwrap(),
                b":2\r\n"
            );
        }
    }
    store
}

#[test]
fn search_knn_selects_global_neighbours_before_field_order_and_limit() {
    let first = vector_shard(&[(b"c", 0., b"10"), (b"b", 1., b"90"), (b"e", 2., b"99")]);
    let second = vector_shard(&[(b"a", 1., b"70"), (b"d", 3., b"100")]);
    // Local nearest two are c,b and a,d. Global nearest two are c,a
    // (a beats b at equal distance), then rank chooses a for this page.
    let command: &[&[u8]] = &[
        b"FT.SEARCH",
        b"idx",
        b"*=>[KNN 2 @v $q AS dist]",
        b"NOCONTENT",
        b"SORTBY",
        b"rank",
        b"DESC",
        b"LIMIT",
        b"0",
        b"1",
        b"PARAMS",
        b"2",
        b"q",
        &[0; 8],
        b"DIALECT",
        b"2",
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let (plan, left) = shard(&first, command, version);
        let (_, right) = shard(&second, command, version);
        assert_eq!(left.distances, [1., 0.]);
        assert_eq!(right.distances, [9., 1.]);
        let mut batches = [left, right];
        assert_keys(&plan.render(&batches).unwrap(), version, 2, &[b"a"]);
        batches[0].distances.pop();
        assert!(plan.render(&batches).is_err());
    }
}

#[test]
fn search_knn_distance_order_and_range_use_distinct_global_cutoffs() {
    let first = vector_shard(&[(b"c", 0., b"10"), (b"b", 1., b"90"), (b"e", 2., b"99")]);
    let second = vector_shard(&[(b"a", 1., b"70"), (b"d", 3., b"100")]);
    let knn = b"*=>[KNN 2 @v $q AS dist]".as_slice();
    let range = b"@v:[VECTOR_RANGE 4 $q]=>{$YIELD_DISTANCE_AS:dist}".as_slice();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let check = |expression: &[u8], direction: &[u8], limit: &[u8], total, keys: &[&[u8]]| {
            let command: &[&[u8]] = &[
                b"FT.SEARCH",
                b"idx",
                expression,
                b"NOCONTENT",
                b"SORTBY",
                b"dist",
                direction,
                b"WITHCOUNT",
                b"LIMIT",
                b"0",
                limit,
                b"PARAMS",
                b"2",
                b"q",
                &[0; 8],
                b"DIALECT",
                b"2",
            ];
            let (plan, left) = shard(&first, command, version);
            let (_, right) = shard(&second, command, version);
            assert!(left.distances.is_empty() && right.distances.is_empty());
            assert_keys(&plan.render(&[left, right]).unwrap(), version, total, keys);
        };
        check(knn, b"ASC", b"10", 2, &[b"c", b"a"]);
        check(knn, b"DESC", b"10", 2, &[b"d", b"b"]);
        check(range, b"ASC", b"10", 4, &[b"c", b"a", b"b", b"e"]);
        check(knn, b"ASC", b"0", 0, &[]);
        check(range, b"ASC", b"0", 4, &[]);
    }
}

fn aggregate_reply(shards: &[&ByteStore], command: &[&[u8]], version: RespVersion) -> Vec<u8> {
    let _clock = crate::command_clock::CommandClock::enter();
    let coordinator = Waiters::default();
    with_args(command, |args| {
        let mut plan =
            crate::search::distributed::Plan::new(&coordinator.search, shards[0], args).unwrap();
        for shard in shards {
            let mut output = Vec::new();
            local(
                *shard,
                0,
                args,
                version,
                1000,
                &Waiters::default(),
                &mut output,
            )
            .unwrap();
            let response = Outcome::decode(&output).unwrap();
            assert_ne!(
                response.reply.first(),
                Some(&b'-'),
                "{:?}",
                String::from_utf8_lossy(&response.reply)
            );
            plan.append(&response.reply).unwrap();
        }
        plan.render(&coordinator.search, shards[0], args, version)
            .unwrap()
    })
}

#[test]
fn distributed_plans_resolve_aliases_and_reject_recreated_indexes() {
    use crate::search::distributed::Plan as Aggregate;

    let store = seed(&[]);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let _clock = crate::command_clock::CommandClock::enter();
    let catalog = &Waiters::default().search;
    let search = || {
        with_args(&[b"fT.SeArCh", b"alias", b"*"], |args| {
            catalog.query_plan(&store, args, RespVersion::Resp2)
        })
    };
    let query: &[&[u8]] = &[b"fT.AgGrEgAtE", b"alias", b"*"];
    let aggregate = || Aggregate::new(catalog, &store, Args::Borrowed(query));
    let missing = "SEARCH_INDEX_NOT_FOUND Index not found: alias";
    assert_eq!(search().err().unwrap().to_string(), missing);
    assert_eq!(aggregate().err().unwrap().to_string(), missing);

    let alias: &[&[u8]] = &[b"FT.ALIASADD", b"alias", b"idx"];
    assert_eq!(client.command(alias).unwrap(), resp::OK);
    search().unwrap();
    let plan = aggregate().unwrap();
    assert_eq!(
        client.command(&[b"FT.DROPINDEX", b"idx"]).unwrap(),
        resp::OK
    );
    assert_eq!(
        client
            .command(&[b"FT.CREATE", b"idx", b"SCHEMA", b"body", b"TEXT"])
            .unwrap(),
        resp::OK
    );
    assert_eq!(client.command(alias).unwrap(), resp::OK);
    let render = |plan: Aggregate| {
        with_args(query, |args| {
            plan.render(catalog, &store, args, RespVersion::Resp2)
        })
    };
    assert_eq!(
        render(plan).unwrap_err().to_string(),
        "SEARCH_INDEX_DROPPED_BG The index was dropped during aggregation"
    );
    assert_eq!(render(aggregate().unwrap()).unwrap(), b"*1\r\n:0\r\n");
}

#[test]
fn aggregate_shards_keep_existing_sortable_load_aliases() {
    let store = seed(&[(b"doc:a", b"apple", b"10")]);
    let runtime = EmbeddedCommands::memory(&store);
    let command: &[&[u8]] = &[
        b"FT.AGGREGATE",
        b"idx",
        b"*",
        b"LOAD",
        b"3",
        b"@body",
        b"AS",
        b"rank",
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let expected = runtime.connect(version).command(command).unwrap();
        if version == RespVersion::Resp2 {
            assert_eq!(expected, b"*2\r\n:1\r\n*2\r\n$4\r\nrank\r\n$2\r\n10\r\n");
        }
        assert_eq!(aggregate_reply(&[&store], command, version), expected);
    }
}

#[test]
fn aggregate_uses_global_weighted_statistics_and_keeps_numeric_fields_typed() {
    let a = seed(&[(b"doc:a", b"apple", b"10"), (b"doc:b", b"apple", b"2")]);
    let b = seed(&[(b"doc:c", b"pear", b"3")]);
    let command: &[&[u8]] = &[
        b"FT.AGGREGATE",
        b"idx",
        b"*",
        b"GROUPBY",
        b"0",
        b"REDUCE",
        b"AVG",
        b"1",
        b"@rank",
        b"AS",
        b"average",
        b"REDUCE",
        b"COUNT",
        b"0",
        b"AS",
        b"n",
    ];
    assert_eq!(
        aggregate_reply(&[&a, &b], command, RespVersion::Resp2),
        b"*2\r\n:1\r\n*4\r\n$1\r\nn\r\n$1\r\n3\r\n$7\r\naverage\r\n$1\r\n5\r\n"
    );
    let command: &[&[u8]] = &[
        b"FT.AGGREGATE",
        b"idx",
        b"*",
        b"LOAD",
        b"1",
        b"@rank",
        b"SORTBY",
        b"2",
        b"@rank",
        b"ASC",
        b"LIMIT",
        b"1",
        b"1",
    ];
    assert_eq!(
        aggregate_reply(&[&a, &b], command, RespVersion::Resp2),
        b"*2\r\n:3\r\n*2\r\n$4\r\nrank\r\n$1\r\n3\r\n"
    );
}

#[test]
fn aggregate_reduces_only_the_global_nearest_documents() {
    let a = vector_shard(&[(b"a", 0., b"5"), (b"z", 5., b"91")]);
    let b = vector_shard(&[(b"b", 1., b"9"), (b"y", 6., b"92")]);
    let command: &[&[u8]] = &[
        b"FT.AGGREGATE",
        b"idx",
        b"*=>[KNN 2 @v $q AS dist]",
        b"GROUPBY",
        b"0",
        b"REDUCE",
        b"SUM",
        b"1",
        b"@rank",
        b"AS",
        b"n",
        b"PARAMS",
        b"2",
        b"q",
        &[0; 8],
        b"DIALECT",
        b"2",
    ];
    assert_eq!(
        aggregate_reply(&[&a, &b], command, RespVersion::Resp2),
        b"*2\r\n:1\r\n*2\r\n$1\r\nn\r\n$2\r\n14\r\n"
    );
}

#[test]
fn shard_scores_retain_normalization_in_the_transported_hits() {
    let store = seed(&[(b"doc:a", b"cat", b"1")]);
    let (_, norm) = shard(
        &store,
        &[b"FT.SEARCH", b"idx", b"cat", b"SCORER", b"bm25std.norm"],
        RespVersion::Resp2,
    );
    assert_eq!(norm.hits.len(), 1);
    assert_eq!(norm.hits[0].score, 1.);
    let (_, tanh) = shard(
        &store,
        &[b"FT.SEARCH", b"idx", b"cat", b"SCORER", b"bm25std.tanh"],
        RespVersion::Resp2,
    );
    assert_eq!(tanh.hits.len(), 1);
    assert!(tanh.hits[0].score > 0. && tanh.hits[0].score < 1.);
    let waiters = Waiters::default();
    with_args(
        &[b"FT.SEARCH", b"idx", b"cat", b"SCORER", b"other"],
        |args| {
            let error = waiters
                .search
                .query_plan(&store, args, RespVersion::Resp2)
                .err()
                .unwrap();
            assert_eq!(
                error.to_string(),
                "SEARCH_SCORER_UNRECOGNIZED Unknown scorer type"
            );
        },
    );
}
