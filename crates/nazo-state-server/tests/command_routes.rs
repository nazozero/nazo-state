use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn config_patterns_keep_row_order_and_emit_each_setting_once() -> std::io::Result<()> {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(2);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let expected = client.command(&[b"CONFIG", b"GET", b"stream-idmp-*"])?;
        let header = if version == RespVersion::Resp2 {
            b"*4\r\n"
        } else {
            b"%2\r\n"
        };
        assert!(expected.starts_with(header), "{expected:?}");
        assert_eq!(
            client.command(&[
                b"CONFIG",
                b"GET",
                b"STREAM-IDMP-MAXSIZE",
                b"missing\xff",
                b"Stream-IDMP-Duratio?",
                b"stream-idmp-*",
                b"stream-idmp-duration",
            ])?,
            expected
        );
        assert_eq!(
            client.command(&[b"COMMAND", b"LIST", b"FILTERBY", b"PATTERN", b"G[eE]T"])?,
            client.command(&[b"COMMAND", b"LIST", b"FILTERBY", b"PATTERN", b"get"])?
        );
        assert_eq!(
            client.command(&[b"COMMAND", b"LIST", b"FILTERBY", b"PATTERN", b"g?t\xff"])?,
            b"*0\r\n"
        );
    }
    Ok(())
}

#[test]
fn scalar_and_count_pops_keep_distinct_replies_and_fail_without_mutation() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        assert_eq!(
            client
                .command(&[b"RPUSH", b"list", b"a", b"b", b"c", b"d"])
                .unwrap(),
            b":4\r\n"
        );
        assert_eq!(client.command(&[b"rPoP", b"list"]).unwrap(), b"$1\r\nd\r\n");
        assert_eq!(
            client.command(&[b"lPoP", b"list", b"2"]).unwrap(),
            b"*2\r\n$1\r\na\r\n$1\r\nb\r\n"
        );
        assert_eq!(
            client.command(&[b"RPOP", b"list", b"0"]).unwrap(),
            b"*0\r\n"
        );
        for invalid in [b"-1".as_slice(), b"invalid"] {
            assert!(
                client
                    .command(&[b"LPOP", b"list", invalid])
                    .unwrap()
                    .starts_with(b"-ERR value is out of range")
            );
        }
        assert_eq!(
            client.command(&[b"RPOP", b"list", b"1", b"extra"]).unwrap(),
            b"-ERR wrong number of arguments for 'rpop' command\r\n"
        );
        assert_eq!(
            client.command(&[b"LRANGE", b"list", b"0", b"-1"]).unwrap(),
            b"*1\r\n$1\r\nc\r\n"
        );
        assert_eq!(
            client.command(&[b"LPOP", b"list", b"1"]).unwrap(),
            b"*1\r\n$1\r\nc\r\n"
        );
        assert_eq!(
            client.command(&[b"RPOP", b"list", b"1"]).unwrap(),
            if version == RespVersion::Resp2 {
                b"*-1\r\n".as_slice()
            } else {
                b"_\r\n"
            }
        );
        assert_eq!(
            client.command(&[b"LPOP", b"list"]).unwrap(),
            if version == RespVersion::Resp2 {
                b"$-1\r\n".as_slice()
            } else {
                b"_\r\n"
            }
        );
        client.command(&[b"SET", b"scalar", b"kept"]).unwrap();
        for command in [
            &[b"LPOP".as_slice(), b"scalar"][..],
            &[b"RPOP", b"scalar", b"1"],
        ] {
            assert!(client.command(command).unwrap().starts_with(b"-WRONGTYPE "));
        }
        assert_eq!(
            client.command(&[b"GET", b"scalar"]).unwrap(),
            b"$4\r\nkept\r\n"
        );
    }
}

#[test]
fn module_options_aliases_and_unknown_family_members_keep_their_handlers() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let cases: &[(&[&[u8]], &[u8])] = &[
            (&[b"SET", b"bits", b"\xff\x00"], b"+OK\r\n"),
            (&[b"bItCoUnT", b"bits"], b":8\r\n"),
            (&[b"BITCOUNT", b"bits", b"1", b"1", b"BYTE"], b":0\r\n"),
            (&[b"BITCOUNT", b"bits", b"0", b"0", b"BIT"], b":1\r\n"),
            (&[b"sUbStR", b"bits", b"0", b"0"], b"$1\r\n\xff\r\n"),
            (&[b"GETRANGE", b"bits", b"0", b"0"], b"$1\r\n\xff\r\n"),
            (&[b"zAdD", b"z", b"NX", b"1", b"a"], b":1\r\n"),
            (&[b"ZADD", b"z", b"NX", b"2", b"a"], b":0\r\n"),
            (&[b"ZADD", b"z", b"XX", b"CH", b"3", b"a"], b":1\r\n"),
            (&[b"ZADD", b"z", b"1", b"b"], b":1\r\n"),
            (
                &[b"zRaNgE", b"z", b"+inf", b"-inf", b"BYSCORE", b"REV"],
                b"*2\r\n$1\r\na\r\n$1\r\nb\r\n",
            ),
            (
                &[b"ZREVRANGEBYSCORE", b"z", b"+inf", b"-inf"],
                b"*2\r\n$1\r\na\r\n$1\r\nb\r\n",
            ),
            #[cfg(feature = "json")]
            (
                &[
                    b"jSoN.mSeT",
                    b"first",
                    b"$",
                    b"{\"x\":1}",
                    b"second",
                    b"$",
                    b"2",
                ],
                b"+OK\r\n",
            ),
            #[cfg(feature = "json")]
            (&[b"JSON.GET", b"first", b"$"], b"$9\r\n[{\"x\":1}]\r\n"),
            #[cfg(feature = "json")]
            (&[b"JSON.GET", b"second", b"$"], b"$3\r\n[2]\r\n"),
        ];
        for (args, expected) in cases {
            assert_eq!(client.command(args).unwrap(), *expected, "{args:?}");
        }
        // These families deliberately keep their own arity errors for unknown
        // short requests; they must still reach their family handler.
        let family_arity: &[&[&[u8]]] = &[
            #[cfg(feature = "probabilistic")]
            &[b"BF.UNKNOWN", b"key"],
            #[cfg(feature = "timeseries")]
            &[b"TS.UNKNOWN"],
            #[cfg(feature = "timeseries")]
            &[b"TS.UNKNOWN", b"key"],
            #[cfg(feature = "timeseries")]
            &[b"TS.UNKNOWN", b"key", b"0"],
        ];
        for args in family_arity {
            assert!(
                client
                    .command(args)
                    .unwrap()
                    .starts_with(b"-ERR wrong number of arguments"),
                "{args:?}"
            );
        }
        for args in [
            &[b"TS.UNKNOWN".as_slice(), b"key", b"0", b"0"][..],
            &[b"FT.SUGUNKNOWN"],
            &[b"JSON.UNKNOWN"],
            &[b"TIMESERIES.UNKNOWN"],
            &[b"BITCONVERT", b"key"],
            &[b"BITROAROP", b"AND", b"target", b"source"],
            &[b"LPUSH\0", b"key", b"value"],
            &[b"\xff"],
        ] {
            assert!(
                client
                    .command(args)
                    .unwrap()
                    .starts_with(b"-ERR unknown command "),
                "{args:?}"
            );
        }
    }
}

#[test]
fn large_limits_and_offsets_do_not_wrap_to_small_values() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    let large = b"4294967296";
    for (add, pop) in [
        (b"SADD".as_slice(), b"SPOP".as_slice()),
        (b"LPUSH", b"LPOP"),
    ] {
        c.command(&[add, b"k", b"a"])?;
        assert!(c.command(&[pop, b"k", b"-1"])?.starts_with(b"-ERR"));
        assert_eq!(c.command(&[pop, b"k", large])?, b"*1\r\n$1\r\na\r\n");
    }
    #[cfg(feature = "timeseries")]
    {
        c.command(&[b"TS.ADD", b"t", b"1", b"1"])?;
        assert!(
            c.command(&[b"TS.RANGE", b"t", b"-", b"+", b"COUNT", large])?
                .starts_with(b"*1\r\n")
        );
    }
    c.command(&[b"ZADD", b"z", b"1", b"a", b"2", b"b"])?;
    let mut range = |offset: &[u8], count: &[u8]| {
        c.command(&[b"ZRANGEBYSCORE", b"z", b"0", b"3", b"LIMIT", offset, count])
    };
    assert_eq!(range(large, b"1")?, b"*0\r\n");
    assert_eq!(range(b"0", large)?, b"*2\r\n$1\r\na\r\n$1\r\nb\r\n");
    assert!(
        c.command(&[b"ZPOPMIN", b"z", large])?
            .starts_with(b"*4\r\n")
    );
    c.command(&[b"XADD", b"s", b"MAXLEN", large, b"1-0", b"f", b"v"])?;
    assert!(
        c.command(&[b"XCFGSET", b"s", b"IDMP-MAXSIZE", b"4294967297"])?
            .starts_with(b"-ERR")
    );
    assert!(
        c.command(&[b"XREAD", b"COUNT", large, b"STREAMS", b"s", b"0"])?
            .starts_with(b"*1\r\n")
    );
    Ok(())
}

#[test]
fn xinfo_stream_and_full_keep_complete_nested_maps() -> std::io::Result<()> {
    use nazo_state_server::resp_codec::{Frame, decode};
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(2);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        client.command(&[b"XADD", b"s", b"1-0", b"f", b"v"])?;
        client.command(&[b"XGROUP", b"CREATE", b"s", b"g", b"0"])?;
        let read =
            client.command(&[b"XREADGROUP", b"GROUP", b"g", b"c", b"STREAMS", b"s", b">"])?;
        assert!(read.starts_with(if version == RespVersion::Resp2 {
            b"*1\r\n"
        } else {
            b"%1\r\n"
        }));
        for (args, pairs) in [
            (&[b"xInFo".as_slice(), b"sTrEaM", b"s"][..], 16),
            (
                &[
                    b"XINFO".as_slice(),
                    b"STREAM",
                    b"s",
                    b"FULL",
                    b"COUNT",
                    b"1",
                ][..],
                15,
            ),
        ] {
            let wire = client.command(args)?;
            let (frame, consumed) = decode(&wire, version, Default::default()).unwrap().unwrap();
            assert_eq!(consumed, wire.len());
            match (version, frame) {
                (RespVersion::Resp2, Frame::Array(values)) => assert_eq!(values.len(), 2 * pairs),
                (RespVersion::Resp3, Frame::Map(values)) => assert_eq!(values.len(), pairs),
                _ => panic!("unexpected XINFO reply"),
            }
        }
    }
    Ok(())
}

#[test]
fn streams_keyword_in_group_names_does_not_shift_keys() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for (group, consumer) in [(b"STREAMS".as_slice(), b"c".as_slice()), (b"g", b"STREAMS")] {
        assert_eq!(
            client.command(&[
                b"COMMAND",
                b"GETKEYS",
                b"XREADGROUP",
                b"COUNT",
                b"1",
                b"GROUP",
                group,
                consumer,
                b"STREAMS",
                b"s",
                b"t",
                b">",
                b">"
            ])?,
            b"*2\r\n$1\r\ns\r\n$1\r\nt\r\n"
        );
    }
    client.command(&[b"XADD", b"s", b"1-0", b"f", b"v"])?;
    client.command(&[b"XGROUP", b"CREATE", b"s", b"STREAMS", b"0"])?;
    client.command(&[b"MULTI"])?;
    assert_eq!(
        client.command(&[
            b"XREADGROUP",
            b"COUNT",
            b"1",
            b"GROUP",
            b"STREAMS",
            b"c",
            b"STREAMS",
            b"s",
            b">"
        ])?,
        b"+QUEUED\r\n"
    );
    assert!(
        client
            .command(&[b"EXEC"])?
            .starts_with(b"*1\r\n*1\r\n*2\r\n$1\r\ns\r\n")
    );
    Ok(())
}

#[cfg(any(feature = "timeseries", feature = "json"))]
#[test]
fn invalid_fixed_arity_poisoning_prevents_partial_exec() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let invalid: &[&[&[u8]]] = &[
        #[cfg(feature = "json")]
        &[b"JSON.ARRTRIM", b"key", b"$", b"0", b"1", b"extra"],
        #[cfg(feature = "timeseries")]
        &[b"TS.DEL", b"key", b"1", b"2", b"extra"],
    ];
    for args in invalid {
        let direct = client.command(args)?.to_vec();
        assert!(direct.starts_with(b"-ERR wrong number"), "{direct:?}");
        client.command(&[b"MULTI"])?;
        client.command(&[b"SET", b"before", b"v"])?;
        assert_eq!(client.command(args)?, direct);
        assert!(client.command(&[b"EXEC"])?.starts_with(b"-EXECABORT"));
        assert_eq!(client.command(&[b"GET", b"before"])?, b"$-1\r\n");
    }
    Ok(())
}

#[test]
fn execution_arity_errors_preserve_sibling_writes_without_partial_tuples() -> std::io::Result<()> {
    let invalid = [
        "MSET k v z",
        "MSETNX k v z",
        "HSET k a 1 b",
        "HMSET k a 1 b",
        "SPOP k 1 x",
        "SRANDMEMBER k 1 x",
        "HRANDFIELD k 1 WITHVALUES x",
        "ZRANDMEMBER k 1 WITHSCORES x",
        "BITCOUNT k 1 2 BYTE x",
        "BITPOS k 1 0 1 BYTE x",
        "GEODIST k a b m x",
        "ZRANK k a WITHSCORE x",
        "ZREVRANK k a WITHSCORE x",
        "ZPOPMIN k 1 x",
        "ZPOPMAX k 1 x",
        "LPOP k 1 x",
        "RPOP k 1 x",
        "XPENDING k g x",
        #[cfg(feature = "vector")]
        "VLINKS k a WITHSCORES x",
        #[cfg(feature = "vector")]
        "VRANDMEMBER k 1 x",
        #[cfg(feature = "search")]
        "FT.SUGGET k word x x x x x x x x",
        #[cfg(feature = "search")]
        "FT.SUGADD k word 1 x y z a b",
        #[cfg(feature = "probabilistic")]
        "CMS.INCRBY k a 1 b",
        #[cfg(feature = "probabilistic")]
        "TDIGEST.CREATE k COMPRESSION",
        #[cfg(feature = "json")]
        "JSON.ARRAPPEND k $",
        #[cfg(feature = "json")]
        "JSON.MSET k $ 1 z",
        #[cfg(feature = "json")]
        "JSON.ARRINDEX k $ 1 0 1 x",
        #[cfg(feature = "json")]
        "JSON.TYPE k $ x",
        #[cfg(feature = "timeseries")]
        "TS.MADD k 2 3 z",
        #[cfg(feature = "timeseries")]
        "TS.CREATERULE k z AGGREGATION avg 100 0 x",
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        for command in invalid {
            let args: Vec<_> = command
                .split_ascii_whitespace()
                .map(str::as_bytes)
                .collect();
            let direct = client.command(&args)?;
            assert!(direct.starts_with(b"-ERR "), "{command}: {direct:?}");
            client.command(&[b"MULTI"])?;
            client.command(&[b"SET", b"marker", b"1"])?;
            assert_eq!(client.command(&args)?, b"+QUEUED\r\n", "{command}");
            client.command(&[b"EXISTS", b"k", b"z"])?;
            assert_eq!(
                client.command(&[b"EXEC"])?,
                [b"*3\r\n+OK\r\n".as_slice(), &direct, b":0\r\n"].concat(),
                "{command}"
            );
            assert_eq!(
                client.command(&[b"GETDEL", b"marker"])?,
                b"$1\r\n1\r\n",
                "{command}"
            );
        }
    }
    Ok(())
}

#[cfg(feature = "timeseries")]
#[test]
fn range_without_matcher_is_a_runtime_error() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for verb in [b"TS.MRANGE".as_slice(), b"TS.MREVRANGE"] {
        let args: &[&[u8]] = &[verb, b"-", b"+", b"FILTER"];
        let direct = client.command(args)?.to_vec();
        assert!(direct.starts_with(b"-ERR TSDB:"));
        client.command(&[b"MULTI"])?;
        assert_eq!(client.command(args)?, b"+QUEUED\r\n");
        assert_eq!(
            client.command(&[b"EXEC"])?,
            [b"*1\r\n".as_slice(), &direct].concat()
        );
    }
    Ok(())
}

#[cfg(feature = "search")]
#[test]
fn load_aliases_become_visible_after_the_entire_stage() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    client.command(&[
        b"FT.CREATE",
        b"idx",
        b"ON",
        b"HASH",
        b"PREFIX",
        b"1",
        b"doc:",
        b"SCHEMA",
        b"a",
        b"TEXT",
        b"b",
        b"TEXT",
    ])?;
    client.command(&[b"HSET", b"doc:1", b"a", b"red", b"b", b"blue"])?;
    let mut args: Vec<&[u8]> = vec![
        b"FT.AGGREGATE",
        b"idx",
        b"*",
        b"LOAD",
        b"6",
        b"@a",
        b"AS",
        b"x",
        b"@b",
        b"AS",
        b"x",
    ];
    let direct = client.command(&args)?.to_vec();
    assert_eq!(direct, b"*2\r\n:1\r\n*2\r\n$1\r\nx\r\n$4\r\nblue\r\n");
    args.extend_from_slice(&[b"WITHCURSOR", b"COUNT", b"10"]);
    assert_eq!(
        client.command(&args)?,
        [b"*2\r\n".as_slice(), &direct, b":0\r\n"].concat()
    );
    Ok(())
}

#[test]
fn sscan_pages_preserve_empty_and_binary_members_before_matching() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    client.command(&[b"SADD", b"s", b"", b"a\0", b"b", b"c"])?;
    assert_eq!(
        client.command(&[b"SSCAN", b"s", b"0", b"COUNT", b"2"])?,
        b"*2\r\n$1\r\n2\r\n*2\r\n$0\r\n\r\n$2\r\na\0\r\n"
    );
    assert_eq!(
        client.command(&[b"SSCAN", b"s", b"0", b"COUNT", b"2", b"MATCH", b"c"])?,
        b"*2\r\n$1\r\n2\r\n*0\r\n"
    );
    assert_eq!(
        client.command(&[b"SSCAN", b"s", b"2", b"COUNT", b"2", b"MATCH", b"c"])?,
        b"*2\r\n$1\r\n0\r\n*1\r\n$1\r\nc\r\n"
    );
    Ok(())
}

#[test]
fn zscan_count_and_match_apply_to_ranks_before_filtering() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    client.command(&[
        b"ZADD", b"z", b"1", b"a", b"2", b"b", b"3", b"c", b"4", b"d",
    ])?;
    assert_eq!(
        client.command(&[b"ZSCAN", b"z", b"0", b"COUNT", b"2", b"MATCH", b"c"])?,
        b"*2\r\n$1\r\n2\r\n*0\r\n"
    );
    assert_eq!(
        client.command(&[b"ZSCAN", b"z", b"2", b"COUNT", b"2", b"MATCH", b"c"])?,
        b"*2\r\n$1\r\n0\r\n*2\r\n$1\r\nc\r\n$1\r\n3\r\n"
    );
    assert_eq!(
        client.command(&[b"ZSCAN", b"z", b"99", b"COUNT", b"2"])?,
        b"*2\r\n$1\r\n0\r\n*0\r\n"
    );
    Ok(())
}

#[test]
fn wide_mset_preserves_last_value_across_distinct_key_limits() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for n in [32, 33, 64, 65] {
        let names: Vec<_> = (0..n).rev().map(|i| format!("k{i}")).collect();
        for distinct in [1, n] {
            let mut args: Vec<&[u8]> = vec![b"MSET"];
            for i in 0..n {
                args.push(names[i % distinct].as_bytes());
                args.push(if i + 1 == n { b"\xffv" } else { b"v" });
            }
            assert_eq!(client.command(&args)?, b"+OK\r\n");
            assert_eq!(
                client.command(&[b"GET", names[(n - 1) % distinct].as_bytes()])?,
                b"$2\r\n\xffv\r\n"
            );
        }
    }
    Ok(())
}

#[test]
fn random_draws_with_replacement_keep_field_value_pairs() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    for ver in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut client = runtime.connect(ver);
        client.command(&[
            b"HSET", b"h", b"", b"1", b"\xff", b"2", b"ab", b"3", b"x\0y", b"4",
        ])?;
        let pairs: [&[u8]; 4] = [
            b"$0\r\n\r\n$1\r\n1\r\n",
            b"$1\r\n\xff\r\n$1\r\n2\r\n",
            b"$2\r\nab\r\n$1\r\n3\r\n",
            b"$3\r\nx\0y\r\n$1\r\n4\r\n",
        ];
        for (count, n) in [(b"-1", 1), (b"-3", 3), (b"-5", 5)] {
            let reply = client.command(&[b"HRANDFIELD", b"h", count, b"WITHVALUES"])?;
            let nested = ver == RespVersion::Resp3;
            let items = if nested { n } else { n * 2 };
            let mut reply = reply
                .strip_prefix(format!("*{items}\r\n").as_bytes())
                .unwrap();
            for _ in 0..n {
                if nested {
                    reply = reply.strip_prefix(b"*2\r\n").unwrap();
                }
                reply = pairs
                    .iter()
                    .find_map(|pair| reply.strip_prefix(*pair))
                    .unwrap();
            }
            assert!(reply.is_empty());
        }
    }
    Ok(())
}

#[test]
fn hmget_preserves_order_and_missing_fields_across_inline_capacity() -> std::io::Result<()> {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut client = runtime.connect(version);
        client.command(&[b"HSET", b"h", b"a\0", b"\xff", b"b", b""])?;
        let missing = match version {
            RespVersion::Resp2 => b"$-1\r\n".as_slice(),
            RespVersion::Resp3 => b"_\r\n",
        };
        let fields: &[&[u8]] = &[b"a\0", b"missing", b"b"];
        let replies: &[&[u8]] = &[b"$1\r\n\xff\r\n", missing, b"$0\r\n\r\n"];
        for n in [1, 8, 9] {
            let mut args = vec![b"HMGET".as_slice(), b"h"];
            args.extend(fields.iter().copied().cycle().take(n));
            let mut expected = format!("*{n}\r\n").into_bytes();
            for reply in replies.iter().cycle().take(n) {
                expected.extend_from_slice(reply);
            }
            assert_eq!(client.command(&args)?, expected);
        }
    }
    Ok(())
}

#[test]
fn full_hash_sample_keeps_pairs_across_key_blocks() -> std::io::Result<()> {
    use nazo_state_server::resp_codec::{Frame, Limits, decode};
    use std::collections::BTreeMap;

    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut expected = BTreeMap::new();
    for id in 0..34u8 {
        let field = vec![id; if id == 33 { 257 } else { 256 }];
        client.command(&[b"HSET", b"h", &field, &[id]])?;
        expected.insert(field, [id]);
    }
    let reply = client.command(&[b"HRANDFIELD", b"h", b"34", b"WITHVALUES"])?;
    let (frame, size) = decode(&reply, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(size, reply.len());
    let Frame::Array(items) = frame else {
        panic!("expected field/value pairs")
    };
    assert_eq!(items.len(), 2 * expected.len());
    for pair in items.as_chunks::<2>().0 {
        let [Frame::Bulk(key), Frame::Bulk(value)] = pair else {
            panic!("expected bulk strings")
        };
        assert_eq!(expected.remove(*key).unwrap(), *value);
    }
    Ok(())
}

fn sorted_command(
    client: &mut nazo_state_server::EmbeddedConnection<'_, '_>,
    command: &str,
) -> std::io::Result<Vec<u8>> {
    let args: Vec<_> = command
        .split_ascii_whitespace()
        .map(str::as_bytes)
        .collect();
    client.command(&args)
}

#[test]
fn sorted_routes_keep_arity_rank_and_value_boundaries() -> std::io::Result<()> {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut run = |command: &str| sorted_command(&mut client, command);
        for command in [
            "ZADD",
            "ZINCRBY",
            "ZMSCORE",
            "ZRANK",
            "ZREVRANK",
            "ZPOPMIN",
            "ZPOPMAX",
            "ZCOUNT",
            "ZLEXCOUNT",
            "ZREMRANGEBYSCORE",
            "ZREMRANGEBYLEX",
            "ZREMRANGEBYRANK",
            "ZRANGE",
            "ZREVRANGE",
            "ZRANGEBYSCORE",
            "ZREVRANGEBYSCORE",
            "ZRANGEBYLEX",
            "ZREVRANGEBYLEX",
            "ZMPOP",
            "ZMOVE",
            "ZMOVEMEMBER",
            "ZRANGESTORE",
        ] {
            assert!(
                run(command)?.starts_with(b"-ERR wrong number of arguments"),
                "{command}"
            );
        }
        assert!(run("ZUNKNOWN")?.starts_with(b"-ERR unknown command "));
        assert_eq!(run("ZADD z 1 d 2 b 2 c 3 a")?, b":4\r\n");
        let rows = b"*2\r\n$1\r\nb\r\n$1\r\nc\r\n";
        let reversed = b"*2\r\n$1\r\nc\r\n$1\r\nb\r\n";
        assert_eq!(run("ZRANGE z -3 -2")?, rows);
        assert_eq!(run("ZRANGE z -3 -2 REV")?, reversed);
        assert_eq!(run("ZRANGE z (1 2 BYSCORE")?, rows);
        assert_eq!(run("ZRANGE z 3 1 BYSCORE REV LIMIT 1 2")?, reversed);
        // Lexical outliers do not terminate a scan ordered by score.
        assert_eq!(run("ZRANGE z [b [c BYLEX")?, rows);
        assert_eq!(run("ZRANGE z [c [b BYLEX REV")?, reversed);
        assert_eq!(run("ZRANGE z [b [c BYLEX LIMIT -1 2")?, b"*0\r\n");
        assert_eq!(run("ZRANGE z 3 1 BYSCORE REV LIMIT 0 0")?, b"*0\r\n");
        assert_eq!(
            run("ZRANGE z -2 -2 REV WITHSCORES")?,
            if version == RespVersion::Resp3 {
                b"*1\r\n*2\r\n$1\r\nb\r\n,2\r\n".as_slice()
            } else {
                b"*2\r\n$1\r\nb\r\n$1\r\n2\r\n"
            }
        );
        assert_eq!(run("ZRANGESTORE z z -3 -2 REV")?, b":2\r\n");
        assert_eq!(run("ZRANGE z 0 -1")?, rows);
        run("MULTI")?;
        assert_eq!(run("ZADD z CH GT XX 3 b 2 b 4 b")?, b"+QUEUED\r\n");
        assert_eq!(run("ZREMRANGEBYRANK z -1 -1")?, b"+QUEUED\r\n");
        assert_eq!(run("EXEC")?, b"*2\r\n:2\r\n:1\r\n");
        assert_eq!(run("ZRANGE z 0 -1")?, b"*1\r\n$1\r\nc\r\n");
    }
    Ok(())
}

#[test]
fn geo_point_queries_and_store_keep_member_and_destination_order() -> std::io::Result<()> {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut run = |command: &str| sorted_command(&mut client, command);
        for name in ["ZADD", "GEOADD"] {
            assert!(run(&format!("{name} g NX CH XX 1 2 p"))?.starts_with(b"-ERR XX and NX"));
        }
        assert_eq!(run("GEOADD g CH NX 0 0 p")?, b":1\r\n");
        assert_eq!(run("GEOADD g XX CH 1 2 p")?, b":1\r\n");
        assert!(run("GEOADD g GT 1 2 p")?.starts_with(b"-ERR syntax error"));
        assert_eq!(run("GEODIST g p p km")?, b"$6\r\n0.0000\r\n");
        for name in ["GEOHASH", "GEOPOS"] {
            assert_eq!(run(&format!("{name} g"))?, b"*0\r\n");
            let one = run(&format!("{name} g p"))?;
            let row = one.strip_prefix(b"*1\r\n").unwrap();
            let missing = match (version, name) {
                (RespVersion::Resp3, _) => b"_\r\n".as_slice(),
                (_, "GEOPOS") => b"*-1\r\n",
                _ => b"$-1\r\n",
            };
            assert_ne!(row, missing);
            assert_eq!(
                run(&format!("{name} g p missing p"))?,
                [b"*3\r\n", row, missing, row].concat()
            );
            assert_eq!(
                run(&format!("{name} g{}", " p".repeat(128)))?,
                [b"*128\r\n".as_slice(), &row.repeat(128)].concat()
            );
        }
        run("MULTI")?;
        assert_eq!(
            run("gEoRaDiUs g 1 2 10 km COUNT 1 STORE first sToRe last")?,
            b"+QUEUED\r\n"
        );
        assert_eq!(run("EXEC")?, b"*1\r\n:1\r\n");
        assert_eq!(run("EXISTS first")?, b":0\r\n");
        assert_eq!(run("ZCARD last")?, b":1\r\n");
        assert!(run("GEORADIUS_Ro g 1 2 10 km STORE first")?.starts_with(b"-ERR syntax error"));
        assert_eq!(
            run("GEOSEARCHSTORE g g FROMMEMBER p BYRADIUS 10 km")?,
            b":1\r\n"
        );
        assert_eq!(run("GEODIST g p p")?, b"$6\r\n0.0000\r\n");
    }
    Ok(())
}

#[test]
fn geo_any_preserves_the_first_tied_member_when_storing_over_the_source() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let names = (0..256)
        .rev()
        .map(|i| format!("m{i:03}"))
        .collect::<Vec<_>>();
    let mut add: Vec<&[u8]> = vec![b"GEOADD", b"city"];
    for name in &names {
        add.extend([b"12".as_slice(), b"39", name.as_bytes()]);
    }
    assert_eq!(client.command(&add)?, b":256\r\n");
    let args: &[&[u8]] = &[
        b"FROMMEMBER",
        b"m140",
        b"BYRADIUS",
        b"1",
        b"km",
        b"COUNT",
        b"1",
        b"ANY",
    ];
    let mut query: Vec<&[u8]> = vec![b"GEOSEARCH", b"city"];
    query.extend_from_slice(args);
    let first = b"*1\r\n$4\r\nm000\r\n";
    assert_eq!(client.command(&query)?, first);
    let mut replace: Vec<&[u8]> = vec![b"GEOSEARCHSTORE", b"city", b"city"];
    replace.extend_from_slice(args);
    assert_eq!(client.command(&replace)?, b":1\r\n");
    assert_eq!(client.command(&[b"ZRANGE", b"city", b"0", b"-1"])?, first);
    Ok(())
}

#[test]
fn sorted_pop_and_blocking_exec_share_counts_and_errors() -> std::io::Result<()> {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut run = |command: &str| sorted_command(&mut client, command);
        for (args, prefix) in [
            ("1 z mAx", "*2"),
            ("1 z MiN cOuNt 4294967297", "*2"),
            ("1 z MIN COUNT 0", "-ERR count should"),
            ("1 z MIN COUNT -1", "-ERR count should"),
            ("1 z MIN COUNT 9223372036854775808", "-ERR count should"),
            ("0 z MIN", "-ERR numkeys should"),
            ("2 z MIN", "-ERR syntax error"),
            ("1 z top", "-ERR syntax error"),
            (
                "1 empty MIN",
                if version == RespVersion::Resp2 {
                    "*-1"
                } else {
                    "_"
                },
            ),
        ] {
            run("ZADD z 1 a 2 b")?;
            let direct = run(&format!("ZMPOP {args}"))?;
            assert!(direct.starts_with(prefix.as_bytes()), "{args}: {direct:?}");
            if args.contains("4294967297") {
                assert_eq!(run("ZCARD z")?, b":0\r\n");
            }
            run("ZADD z 1 a 2 b")?;
            run("MULTI")?;
            assert_eq!(run(&format!("BZMPOP 0 {args}"))?, b"+QUEUED\r\n");
            assert_eq!(
                run("EXEC")?,
                [b"*1\r\n".as_slice(), &direct].concat(),
                "{args}"
            );
        }
    }
    Ok(())
}

#[test]
fn sorted_intersection_limit_preserves_type_checks_and_duplicate_sources() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut run = |command: &str| sorted_command(&mut client, command);
    run("ZADD z 1 a 2 b 3 c 4 d")?;
    run("SADD s b c d e")?;
    run("SET string wrong")?;
    for (limit, count) in [(0, 3), (1, 1), (2, 2), (4, 3)] {
        assert_eq!(
            run(&format!("ZINTERCARD 3 z s z LIMIT {limit}"))?,
            format!(":{count}\r\n").as_bytes()
        );
    }
    assert_eq!(run("ZINTERCARD 1 z")?, b":4\r\n");
    assert_eq!(run("ZINTERCARD 2 missing z LIMIT 1")?, b":0\r\n");
    assert!(run("ZINTERCARD 2 missing string LIMIT 1")?.starts_with(b"-WRONGTYPE "));
    assert!(run("ZINTERCARD 2 missing string LIMIT -1")?.starts_with(b"-WRONGTYPE "));
    assert!(run("ZINTERCARD 2 z s LIMIT -1")?.starts_with(b"-ERR LIMIT"));
    assert_eq!(run("ZINTERSTORE out 2 z s WEIGHTS 2 3")?, b":3\r\n");
    assert_eq!(run("ZSCORE out b")?, b"$1\r\n7\r\n");
    assert_eq!(run("ZDIFF 2 z s")?, b"*1\r\n$1\r\na\r\n");
    Ok(())
}

#[test]
fn invalid_family_commands_abort_the_whole_queue() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for invalid in [
        &[b"CoNfIg".as_slice(), b"GeT"][..],
        &[b"BLESS", b"missing"],
        &[b"HIMPORT", b"DISCARDALL", b"unexpected"],
        &[b"PUBSUB", b"NUMPAT", b"unexpected"],
    ] {
        let direct = client.command(invalid)?;
        assert!(direct.starts_with(b"-ERR"), "{direct:?}");
        assert_eq!(client.command(&[b"MULTI"])?, b"+OK\r\n");
        assert_eq!(client.command(&[b"SET", b"key", b"value"])?, b"+QUEUED\r\n");
        assert_eq!(client.command(invalid)?, direct);
        assert!(client.command(&[b"EXEC"])?.starts_with(b"-EXECABORT"));
        assert_eq!(client.command(&[b"EXISTS", b"key"])?, b":0\r\n");
    }
    Ok(())
}

#[test]
fn scan_match_exhaustion_is_an_error_in_each_collection() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut member = vec![b'a'; 1_048_580];
    member.push(b'b');
    for (put, scan, key) in [
        (
            &[b"SADD".as_slice(), b"s", &member][..],
            b"SSCAN".as_slice(),
            b"s",
        ),
        (&[b"HSET", b"h", &member, b"x"], b"HSCAN", b"h"),
        (&[b"ZADD", b"z", b"1", &member], b"ZSCAN", b"z"),
    ] {
        assert_eq!(client.command(put)?, b":1\r\n");
        assert_eq!(
            client.command(&[scan, key, b"0", b"MATCH", b"*b"])?,
            b"-ERR SCAN pattern work exceeds service limit\r\n"
        );
        assert_eq!(
            client.command(&[scan, key, b"0", b"MATCH", b"x"])?,
            b"*2\r\n$1\r\n0\r\n*0\r\n"
        );
    }
    Ok(())
}

#[test]
fn exec_counts_controls_transfers_and_native_commands_once() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for command in [
        &[b"MULTI".as_slice()][..],
        &[b"SELECT", b"1"],
        &[b"RENAME", b"absent", b"other"],
        &[b"SET", b"key", b"value"],
    ] {
        assert!(!client.command(command)?.starts_with(b"-"));
    }
    assert!(
        client
            .command(&[b"EXEC"])?
            .starts_with(b"*3\r\n+OK\r\n-ERR")
    );
    let stats = String::from_utf8(client.command(&[b"INFO", b"COMMANDSTATS"])?).unwrap();
    for cmd in ["select", "rename", "set"] {
        let key = format!("cmdstat_{cmd}:calls=1,");
        let row = stats
            .lines()
            .find(|line| line.starts_with(&key))
            .unwrap_or_else(|| panic!("{stats}"));
        assert!(row.contains(if cmd == "rename" {
            "failed_calls=1"
        } else {
            "failed_calls=0"
        }));
    }
    Ok(())
}

#[cfg(feature = "lua")]
#[test]
fn script_collection_errors_count_the_encoded_child_error() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    client.command(&[b"SET", b"k", b"str"])?;
    let result = client.command(&[
        b"EVAL",
        b"return redis.pcall('HGETALL',KEYS[1])",
        b"1",
        b"k",
    ])?;
    assert!(result.starts_with(b"-WRONGTYPE"));
    let stats = String::from_utf8(client.command(&[b"INFO", b"COMMANDSTATS"])?).unwrap();
    assert!(
        stats
            .lines()
            .any(|line| line.starts_with("cmdstat_hgetall:calls=1,")
                && line.contains("failed_calls=1")),
        "{stats}"
    );
    Ok(())
}

#[cfg(feature = "timeseries")]
#[test]
fn madd_auto_timestamps_share_the_transaction_clock() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let keys: Vec<_> = (0..40).map(|i| format!("key-{i}")).collect();
    let mut args = vec![b"TS.MADD".as_slice()];
    for key in &keys {
        assert_eq!(client.command(&[b"TS.CREATE", key.as_bytes()])?, b"+OK\r\n");
        args.extend([key.as_bytes(), b"*", b"1"]);
    }
    client.command(&[b"MULTI"])?;
    assert_eq!(client.command(&args)?, b"+QUEUED\r\n");
    let result = String::from_utf8(client.command(&[b"EXEC"])?).unwrap();
    let times: Vec<_> = result.lines().skip(2).collect();
    assert_eq!(times.len(), keys.len(), "{result}");
    assert!(times[0].starts_with(':') && times.iter().all(|t| *t == times[0]));
    Ok(())
}

#[test]
fn argrep_reports_exhaustion_without_publishing_partial_matches() -> std::io::Result<()> {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let mut value = vec![b'a'; 1 << 20];
    *value.last_mut().unwrap() = b'z';
    assert_eq!(
        client.command(&[b"ARSET", b"a", b"0", b"z", &value])?,
        b":2\r\n"
    );
    for pattern in [b"*z".as_slice(), b"*Z"] {
        let mut args = vec![b"ARGREP".as_slice(), b"a", b"-", b"+", b"GLOB", pattern];
        if pattern == b"*Z" {
            args.push(b"NOCASE");
        }
        assert_eq!(
            client.command(&args)?,
            b"-ERR ARGREP pattern work exceeds service limit\r\n"
        );
        args.extend([b"LIMIT".as_slice(), b"1"]);
        assert_eq!(client.command(&args)?, b"*1\r\n:0\r\n");
    }
    Ok(())
}
