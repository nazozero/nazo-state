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
        ];
        for args in family_arity {
            assert!(
                client
                    .command(args)
                    .unwrap()
                    .starts_with(b"-ERR wrong number of arguments")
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
