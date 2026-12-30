use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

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
        #[cfg(feature = "json")]
        &[b"JSON.ARRAPPEND", b"key", b"$"],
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
