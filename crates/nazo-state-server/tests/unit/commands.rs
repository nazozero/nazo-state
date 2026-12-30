use super::{Aggregate, Args, PlainRead, RespVersion, groups, resp, score};

#[test]
fn map_header_checks_the_remaining_frame_before_writing() {
    let mut out = vec![0; resp::MAX_FRAME];
    for (version, header) in [
        (RespVersion::Resp2, b"*12\r\n".as_slice()),
        (RespVersion::Resp3, b"%6\r\n"),
    ] {
        let start = resp::MAX_FRAME - header.len();
        out.truncate(start + 1);
        let mut reply = Aggregate {
            out: &mut out,
            start: 0,
        };
        assert!(reply.map_header(6, version).is_err());
        assert_eq!(reply.out.len(), start + 1);
        reply.out.truncate(start);
        reply.map_header(6, version).unwrap();
        assert_eq!(&reply.out[start..], header);
    }
}

#[test]
fn stream_inputs_keep_key_and_id_order_for_plain_and_group_reads() {
    let plain = PlainRead::parse(Args::Borrowed(&[
        b"XREAD", b"STREAMS", b"b", b"a", b"b", b"0", b"$", b"2-0",
    ]))
    .unwrap();
    assert_eq!(plain.keys, [b"b".as_slice(), b"a", b"b"]);
    assert_eq!(plain.ids, [b"0".as_slice(), b"$", b"2-0"]);
    let grouped = groups::Read::parse(Args::Borrowed(&[
        b"XREADGROUP",
        b"GROUP",
        b"STREAMS",
        b"STREAMS",
        b"BLOCK",
        b"23",
        b"STREAMS",
        b"b",
        b"a",
        b"b",
        b">",
        b"0",
        b"2-0",
    ]))
    .unwrap();
    assert_eq!(grouped.block, Some(23));
    assert_eq!(grouped.delivery.group, b"STREAMS");
    assert_eq!(grouped.delivery.consumer, b"STREAMS");
    assert!(grouped.has_history());
    assert!(grouped.streams.keys().eq(plain.keys));
    assert!(grouped.streams.ids().eq([b">".as_slice(), b"0", b"2-0"]));
}

#[test]
fn stream_dispatch_keeps_declared_arity_and_option_errors_distinct() {
    let db = crate::memory::Memory::new(2);
    let cases: &[(&[&[u8]], &[u8])] = &[
        (
            &[b"xRaNgE", b"s", b"-"],
            b"-ERR wrong number of arguments for 'xrange' command\r\n",
        ),
        (
            &[b"xReVrAnGe"],
            b"-ERR wrong number of arguments for 'xrevrange' command\r\n",
        ),
        (
            &[b"xGrOuP", b"cReAtE", b"s", b"g"],
            b"-ERR wrong number of arguments for 'xgroup|create' command\r\n",
        ),
        (
            &[b"XGROUP", b"destroy", b"s", b"g", b"extra"],
            b"-ERR wrong number of arguments for 'xgroup|destroy' command\r\n",
        ),
        (
            &[b"XINFO", b"groups"],
            b"-ERR wrong number of arguments for 'xinfo|groups' command\r\n",
        ),
        (
            &[b"XINFO", b"consumers", b"s"],
            b"-ERR wrong number of arguments for 'xinfo|consumers' command\r\n",
        ),
        (
            &[b"XINFO", b"stream", b"s", b"FULL", b"COUNT"],
            b"-ERR syntax error\r\n",
        ),
        (
            &[b"XINFO", b"stream", b"s", b"other"],
            b"-ERR syntax error\r\n",
        ),
        (&[b"XGROUP", b"other"], b"-ERR syntax error\r\n"),
    ];
    for &(argv, expected) in cases {
        let mut out = Vec::new();
        assert!(
            super::execute(
                &db,
                &argv[0].to_ascii_uppercase(),
                Args::Borrowed(argv),
                &mut out,
                RespVersion::Resp2
            )
            .unwrap()
        );
        assert_eq!(out, expected, "{argv:?}");
    }
}

#[test]
fn scores_allow_explicit_infinity_and_representable_subnormals() {
    assert_eq!(score(b"+infinity").unwrap(), f64::INFINITY);
    assert_eq!(score(b"-inf").unwrap(), f64::NEG_INFINITY);
    assert_eq!(score(b"5e-324").unwrap().to_bits(), 1);
    assert_eq!(score(b"0e-99999").unwrap(), 0.0);
    for invalid in [b"1e99999".as_slice(), b"-1e-99999", b"NaN", b" 1", b"12x"] {
        assert!(score(invalid).is_err());
    }
}
