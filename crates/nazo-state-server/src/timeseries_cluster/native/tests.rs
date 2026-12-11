use super::*;
use crate::{
    EmbeddedCommands, EmbeddedConnection,
    resp_codec::{Decoder, Limits, RespVersion},
};
use nazo_state::{ByteStore, native::timeseries::TimeSeries};

#[path = "transport_tests.rs"]
mod transport;

struct Operation {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
}
impl Operation {
    fn new(args: &[&[u8]]) -> Self {
        let mut data = Vec::new();
        let spans = args
            .iter()
            .map(|arg| {
                let start = data.len();
                data.extend_from_slice(arg);
                (start, data.len())
            })
            .collect();
        Self { data, spans }
    }
    fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
    fn request(&self, mode: u8, multi: bool) -> Request<'_> {
        Request {
            operation: self.args(),
            database: 0,
            mode,
            multi,
            column_count: if multi { 3 } else { 0 },
            labels: true,
            skip_denied: false,
            filters: Vec::new(),
            command: Vec::new(),
        }
    }
}
fn decoded(bytes: &[u8]) -> Frame<'_> {
    let (frame, consumed) = Decoder::default()
        .decode(bytes, RespVersion::Resp2, Limits::default())
        .unwrap()
        .unwrap();
    assert_eq!(consumed, bytes.len());
    frame
}
fn bits(samples: &[Sample]) -> Vec<(u64, u64)> {
    samples
        .iter()
        .map(|&(time, value)| (time, value.to_bits()))
        .collect()
}
fn local<'a>(operation: &[&'a [u8]]) -> Vec<&'a [u8]> {
    local_version(operation, WireFormat::V2)
}
fn local_version<'a>(operation: &[&'a [u8]], format: WireFormat) -> Vec<&'a [u8]> {
    let mut args = vec![LOCAL, format.version(), b"5000".as_slice()];
    args.extend_from_slice(operation);
    args
}
fn ok(client: &mut EmbeddedConnection<'_, '_>, operation: &[&[u8]]) {
    let reply = client.command(operation).unwrap();
    assert!(
        !reply.starts_with(b"-"),
        "{operation:?}: {}",
        String::from_utf8_lossy(&reply)
    );
}

#[test]
fn native_sample_blocks_preserve_all_timestamp_and_float_bits() {
    let operation = Operation::new(&[b"TS.MRANGE", b"-", b"+", b"FILTER", b"x=y"]);
    let request = operation.request(2, false);
    let floats = [
        0,
        1,
        0x8000_0000_0000_0000,
        f64::INFINITY.to_bits(),
        f64::NEG_INFINITY.to_bits(),
        0x7ff8_1234_5678_9abc,
        0xfff8_0000_0000_0001,
        0x7ff0_0000_0000_0001,
        1.234_567_890_123_456_7f64.to_bits(),
    ];
    let timestamps = [
        0,
        1,
        (1 << 53) - 1,
        1 << 53,
        (1 << 53) + 1,
        i64::MAX as u64,
        u64::MAX,
    ];
    let expected: Vec<_> = timestamps
        .into_iter()
        .flat_map(|time| {
            floats
                .into_iter()
                .map(move |value| (time, f64::from_bits(value)))
        })
        .collect();
    let labels = vec![(b"binary\0".to_vec(), vec![0xff, 0, b'=', b','])];
    let columns = vec![
        expected.clone(),
        Vec::new(),
        expected.iter().rev().copied().collect(),
    ];
    for format in [WireFormat::V1, WireFormat::V2] {
        let mut wire = Vec::new();
        begin(&mut wire, 1, format).unwrap();
        row(&mut wire, b"key\xff", &labels, &expected, None, format).unwrap();
        let result = parse(decoded(&wire), &request, format).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].key, b"key\xff");
        assert_eq!(result[0].labels, labels);
        assert_eq!(bits(&result[0].samples), bits(&expected));
        assert!(result[0].encoded.is_none() && result[0].source.is_none());

        let mut wire = Vec::new();
        begin(&mut wire, 1, format).unwrap();
        row(&mut wire, b"key", &[], &[], Some(&columns), format).unwrap();
        let result = parse(decoded(&wire), &operation.request(2, true), format).unwrap();
        let actual = result[0].columns.as_ref().unwrap();
        assert_eq!(actual.len(), columns.len());
        for (actual, expected) in actual.iter().zip(&columns) {
            assert_eq!(bits(actual), bits(expected));
        }
    }
}

#[test]
fn native_v1_keeps_its_original_raw_bytes_and_v2_keeps_short_blocks_raw() {
    let cases = [
        Vec::new(),
        vec![(u64::MAX, f64::from_bits(0x7ff8_1234_5678_9abc))],
        vec![(0, -0.), (u64::MAX, f64::NEG_INFINITY)],
        (0..128).map(|i| ((1 << 53) + i, 42.)).collect(),
    ];
    for samples in cases {
        let mut original = format!("${}\r\n", samples.len() * 16).into_bytes();
        for &(timestamp, value) in &samples {
            original.extend_from_slice(&timestamp.to_le_bytes());
            original.extend_from_slice(&value.to_bits().to_le_bytes());
        }
        original.extend_from_slice(b"\r\n");
        let mut v1 = Vec::new();
        emit_samples(&mut v1, &samples, WireFormat::V1).unwrap();
        assert_eq!(v1, original);

        let mut v2 = Vec::new();
        emit_samples(&mut v2, &samples, WireFormat::V2).unwrap();
        assert!(v2.len() <= original.len());
        if samples.len() <= 2 {
            assert_eq!(v2, original);
        } else {
            assert!(matches!(decoded(&v2), Frame::Array(_)));
            assert!(
                self::samples(decoded(&v2), &mut QueryBudget::default(), WireFormat::V1).is_err()
            );
        }
        let decoded =
            self::samples(decoded(&v2), &mut QueryBudget::default(), WireFormat::V2).unwrap();
        assert_eq!(bits(&decoded), bits(&samples));
    }
}

#[test]
fn native_v1_and_v2_exec_keep_range_order_and_aligned_count() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for i in 0..96 {
        ok(
            &mut client,
            &[
                b"TS.ADD",
                b"series",
                (9_007_199_254_740_993u64 + i * 10).to_string().as_bytes(),
                b"1.25",
                b"LABELS",
                b"site",
                b"packed",
            ],
        );
    }
    for (multi, args) in [
        (
            false,
            vec![
                b"TS.MRANGE".as_slice(),
                b"-",
                b"+",
                b"FILTER",
                b"site=packed",
            ],
        ),
        (
            false,
            vec![
                b"TS.MREVRANGE".as_slice(),
                b"-",
                b"+",
                b"COUNT",
                b"32",
                b"FILTER",
                b"site=packed",
            ],
        ),
        (
            true,
            vec![
                b"TS.MRANGE".as_slice(),
                b"-",
                b"+",
                b"COUNT",
                b"9",
                b"AGGREGATION",
                b"sum,avg,count",
                b"10",
                b"FILTER",
                b"site=packed",
            ],
        ),
    ] {
        let owned = Operation::new(&args);
        let request = owned.request(2, multi);
        let mut previous = None;
        for format in [WireFormat::V1, WireFormat::V2] {
            ok(&mut client, &[b"MULTI"]);
            assert_eq!(
                client.command(&local_version(&args, format)).unwrap(),
                b"+QUEUED\r\n"
            );
            let reply = client.command(&[b"EXEC"]).unwrap();
            let Frame::Array(mut children) = decoded(&reply) else {
                panic!("missing EXEC array")
            };
            assert_eq!(children.len(), 1);
            let rows = parse(children.pop().unwrap(), &request, format).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].key, b"series");
            let selected = (
                bits(&rows[0].samples),
                rows[0].columns.as_ref().map(|columns| {
                    columns
                        .iter()
                        .map(|column| bits(column))
                        .collect::<Vec<_>>()
                }),
            );
            if let Some((original, original_len)) = &previous {
                assert_eq!(&selected, original);
                assert!(reply.len() < *original_len, "compressible range stayed raw");
            } else {
                previous = Some((selected, reply.len()));
            }
        }
    }
}

#[test]
fn native_decoder_rejects_wrong_versions_shapes_and_truncated_blocks() {
    let operation = Operation::new(&[b"TS.MGET", b"FILTER", b"x=y"]);
    let request = operation.request(1, false);
    for format in [WireFormat::V1, WireFormat::V2] {
        let marker = format.marker();
        let other = match format {
            WireFormat::V1 => WireFormat::V2,
            WireFormat::V2 => WireFormat::V1,
        };
        for frame in [
            Frame::Array(vec![Frame::Bulk(other.marker()), Frame::Array(Vec::new())]),
            Frame::Array(vec![Frame::Bulk(marker)]),
            Frame::Array(vec![
                Frame::Bulk(marker),
                Frame::Array(Vec::new()),
                Frame::NullBulk,
            ]),
            Frame::Array(vec![
                Frame::Bulk(marker),
                Frame::Array(vec![Frame::Array(vec![
                    Frame::Bulk(b"key"),
                    Frame::Array(Vec::new()),
                    Frame::Bulk(&[0; 15]),
                    Frame::Array(Vec::new()),
                ])]),
            ]),
            Frame::Array(vec![
                Frame::Bulk(marker),
                Frame::Array(vec![Frame::Array(vec![
                    Frame::Bulk(b"key"),
                    Frame::Array(Vec::new()),
                    Frame::Bulk(&[0; 32]),
                    Frame::Array(Vec::new()),
                ])]),
            ]),
            Frame::Array(vec![
                Frame::Bulk(marker),
                Frame::Array(vec![Frame::Array(vec![
                    Frame::Bulk(b"key"),
                    Frame::Array(Vec::new()),
                    Frame::Bulk(b""),
                    Frame::Array(vec![Frame::Bulk(b"")]),
                ])]),
            ]),
        ] {
            assert!(parse(frame, &request, format).is_err());
        }
        let request = operation.request(2, true);
        for width in [0, 1, 2, 4] {
            let frame = Frame::Array(vec![
                Frame::Bulk(marker),
                Frame::Array(vec![Frame::Array(vec![
                    Frame::Bulk(b"key"),
                    Frame::Array(Vec::new()),
                    Frame::Bulk(b""),
                    Frame::Array((0..width).map(|_| Frame::Bulk(b"")).collect()),
                ])]),
            ]);
            assert!(
                parse(frame, &request, format).is_err(),
                "accepted {width} columns for a three-aggregation request"
            );
        }
    }
    for message in [
        b"NOPERM unknown command 'TS._LOCAL'".as_slice(),
        b"CLUSTERDOWN The cluster is down",
        b"ERR reply exceeds service limit",
        b"ERR unknown command 'OTHER'",
        b"ERR Invalid native shard version",
        b"NAZOTS_DISABLED Time-series capability is unavailable in this build",
    ] {
        assert_eq!(unsupported_command(&[LOCAL], message), None);
    }
    assert_eq!(
        unsupported_command(&[LOCAL], b"ERR command not supported in MULTI"),
        Some(Unsupported::CommandMissing)
    );
    assert_eq!(
        unsupported_command(
            &[LOCAL],
            b"ERR unknown command 'TS._LOCAL', with args beginning with: '2'"
        ),
        Some(Unsupported::CommandMissing)
    );
    assert_eq!(
        unsupported_command(&[LOCAL], UNSUPPORTED),
        Some(Unsupported::VersionUnsupported)
    );
    assert_eq!(
        unsupported_command(&[b"ACL"], b"ERR command not supported in MULTI"),
        None
    );
    for reason in [Unsupported::CommandMissing, Unsupported::VersionUnsupported] {
        assert_eq!(unsupported_reason(&unsupported(reason)), Some(reason));
    }
    assert_eq!(
        unsupported_reason(&error("ERR reply exceeds service limit")),
        None
    );
    assert!(room(&[], usize::MAX).is_err());
    assert!(begin(&mut Vec::new(), usize::MAX, WireFormat::V2).is_err());
}

fn retained_source(client: &mut EmbeddedConnection<'_, '_>, first: u8) {
    const T: u64 = 9_007_199_254_740_993;
    ok(
        client,
        &[
            b"TS.CREATE",
            b"source",
            b"ENCODING",
            b"UNCOMPRESSED",
            b"CHUNK_SIZE",
            b"48",
            b"RETENTION",
            b"1",
            b"LABELS",
            b"site",
            b"source",
        ],
    );
    ok(
        client,
        &[b"TS.CREATE", b"destination", b"LABELS", b"site", b"rollup"],
    );
    ok(
        client,
        &[
            b"TS.CREATERULE",
            b"source",
            b"destination",
            b"AGGREGATION",
            b"sum",
            b"1000",
            T.to_string().as_bytes(),
        ],
    );
    for i in 0..7 {
        ok(
            client,
            &[
                b"TS.ADD",
                b"source",
                (T + i * 10).to_string().as_bytes(),
                (if i == 0 { u64::from(first) } else { i + 1 })
                    .to_string()
                    .as_bytes(),
            ],
        );
    }
}

#[test]
fn native_latest_keeps_retired_contributions_that_both_dumps_omit() {
    const T: u64 = 9_007_199_254_740_993;
    let mut previous_dumps = None;
    for (first, expected) in [(1, 28f64), (10, 37f64)] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        retained_source(&mut client, first);
        let raw = store.get_owned(b"source").unwrap();
        let source = TimeSeries::open(&raw).unwrap();
        assert_eq!(source.len, 4);
        assert_eq!(source.samples().next().unwrap().unwrap().0, T + 30);
        let raw = store.get_owned(b"destination").unwrap();
        assert_eq!(TimeSeries::open(&raw).unwrap().last, None);
        let dumps = [
            client.command(&[b"DUMP", b"source"]).unwrap(),
            client.command(&[b"DUMP", b"destination"]).unwrap(),
        ];
        if let Some(previous) = &previous_dumps {
            assert_eq!(previous, &dumps);
        }
        previous_dumps = Some(dumps);
        for (mode, operation) in [
            (
                1,
                vec![b"TS.MGET".as_slice(), b"LATEST", b"FILTER", b"site=rollup"],
            ),
            (
                2,
                vec![
                    b"TS.MRANGE".as_slice(),
                    b"-",
                    b"+",
                    b"LATEST",
                    b"FILTER",
                    b"site=rollup",
                ],
            ),
            (
                2,
                vec![
                    b"TS.MREVRANGE".as_slice(),
                    b"-",
                    b"+",
                    b"LATEST",
                    b"COUNT",
                    b"1",
                    b"FILTER",
                    b"site=rollup",
                ],
            ),
        ] {
            for format in [WireFormat::V1, WireFormat::V2] {
                let reply = client.command(&local_version(&operation, format)).unwrap();
                let owned = Operation::new(&operation);
                let rows = parse(decoded(&reply), &owned.request(mode, false), format).unwrap();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].samples, vec![(T, expected)]);
            }
        }
    }
}

// Keep the legacy Lua oracle separate from the native-only contract. A build
// without Lua can omit this test while still running every native assertion.
#[test]
fn legacy_latest_rejects_unrepresentable_open_compaction_context() {
    for first in [1, 10] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        retained_source(&mut client, first);
        let reply = client
            .command(&[
                b"EVAL_RO",
                super::super::QUERY,
                b"0",
                b"1",
                b"1",
                b"0",
                b"site",
                b"0",
                b"1",
                b"rollup",
                b"TS.GET",
                b"LATEST",
            ])
            .unwrap();
        assert!(
            String::from_utf8_lossy(&reply)
                .contains("requires native protocol for exact LATEST compaction state"),
            "{reply:?}"
        );
    }
}

#[test]
fn native_envelope_inherits_command_and_key_permissions_without_source_grants() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut admin = runtime.connect(RespVersion::Resp2);
    retained_source(&mut admin, 1);
    ok(
        &mut admin,
        &[
            b"ACL",
            b"SETUSER",
            b"reader",
            b"on",
            b"nopass",
            b"resetkeys",
            b"-@all",
            b"+ts.mget",
            b"+ts.mrange",
            b"+ts.querylabels",
            b"+multi",
            b"+exec",
            b"%R~destination",
        ],
    );
    let mut reader = runtime.connect(RespVersion::Resp2);
    ok(&mut reader, &[b"AUTH", b"reader", b""]);
    let operation = [b"TS.MGET".as_slice(), b"LATEST", b"FILTER", b"site=rollup"];
    let reply = reader.command(&local(&operation)).unwrap();
    let owned = Operation::new(&operation);
    let rows = parse(decoded(&reply), &owned.request(1, false), WireFormat::V2).unwrap();
    assert_eq!(rows[0].samples, vec![(9_007_199_254_740_993, 28.)]);
    let denied = reader
        .command(&local(&[b"TS.MGET", b"FILTER", b"site=(source,rollup)"]))
        .unwrap();
    assert!(denied.starts_with(b"-NOPERM "), "{denied:?}");
    let denied = reader
        .command(&local(&[b"TS.QUERYINDEX", b"site=rollup"]))
        .unwrap();
    assert!(denied.starts_with(b"-NOPERM "), "{denied:?}");
    let labels = [b"TS.QUERYLABELS".as_slice(), b"LABELS"];
    let reply = reader.command(&local(&labels)).unwrap();
    let owned = Operation::new(&labels);
    let rows = parse(decoded(&reply), &owned.request(0, false), WireFormat::V2).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, b"destination");

    ok(&mut reader, &[b"MULTI"]);
    assert_eq!(reader.command(&local(&operation)).unwrap(), b"+QUEUED\r\n");
    ok(&mut admin, &[b"ACL", b"SETUSER", b"reader", b"-ts.mget"]);
    let reply = reader.command(&[b"EXEC"]).unwrap();
    let Frame::Array(children) = decoded(&reply) else {
        panic!("missing EXEC array")
    };
    assert!(matches!(&children[0], Frame::Error(message) if message.starts_with(b"NOPERM ")));
    let invalid = reader
        .command(&[LOCAL, b"2", b"5000", b"SET", b"forbidden", b"x"])
        .unwrap();
    assert!(invalid.starts_with(b"-ERR Invalid native"));
    assert_eq!(admin.command(&[b"GET", b"forbidden"]).unwrap(), resp::NIL);
    ok(
        &mut admin,
        &[b"CONFIG", b"SET", b"requirepass", b"test-password"],
    );
    let mut unauthenticated = runtime.connect(RespVersion::Resp2);
    let reply = unauthenticated.command(&local(&operation)).unwrap();
    assert!(reply.starts_with(b"-NOAUTH "), "{reply:?}");
}

#[test]
fn legacy_lua_rejects_the_native_shard_envelope_in_script_context() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut admin = runtime.connect(RespVersion::Resp2);
    // Prove that this is an active Lua engine. An absent EVAL_RO command must
    // not satisfy the private-command rejection assertion below.
    assert_eq!(
        admin
            .command(&[b"EVAL_RO", b"return redis.call('PING')", b"0"])
            .unwrap(),
        b"+PONG\r\n"
    );
    let script = admin
        .command(&[
            b"EVAL_RO",
            b"return redis.call('TS._LOCAL','1','5000','TS.QUERYINDEX','site=rollup')",
            b"0",
        ])
        .unwrap();
    // script_access uses the public named catalog, so it rejects this private
    // envelope before the native handler's defensive script_mode check.
    assert!(
        script.starts_with(b"-ERR Unknown Redis command called from script"),
        "{script:?}"
    );
}

#[test]
fn native_unknown_protocol_version_replies_explicitly_directly_and_in_exec() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let args = [LOCAL, b"3", b"5000", b"TS.QUERYINDEX", b"site=rollup"];
    let direct = client.command(&args).unwrap();
    assert!(matches!(decoded(&direct), Frame::Error(message) if message == UNSUPPORTED));
    ok(&mut client, &[b"MULTI"]);
    assert_eq!(client.command(&args).unwrap(), b"+QUEUED\r\n");
    let reply = client.command(&[b"EXEC"]).unwrap();
    assert_eq!(
        decoded(&reply),
        Frame::Array(vec![Frame::Error(UNSUPPORTED)])
    );
}

#[test]
fn nested_deadlines_never_extend_an_arrival_budget() {
    let before = Instant::now();
    let maximum = deadline(u64::MAX);
    assert!(maximum <= Instant::now() + Duration::from_secs(5));
    let past = before - Duration::from_secs(1);
    let previous = super::super::DEADLINE.get();
    {
        let _arrival = Deadline::enter(past);
        {
            let _handler = Deadline::enter(deadline(5_000));
            assert_eq!(super::super::DEADLINE.get(), Some(past));
            assert!(super::super::check_deadline().is_err());
        }
        assert_eq!(super::super::DEADLINE.get(), Some(past));
    }
    assert_eq!(super::super::DEADLINE.get(), previous);
}

#[test]
fn local_queries_keep_the_logical_database_and_exact_filter_syntax() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(2);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        ok(
            &mut client,
            &[b"TS.ADD", b"zero", b"1", b"1", b"LABELS", b"x", b"a,b"],
        );
        ok(&mut client, &[b"SELECT", b"7"]);
        ok(
            &mut client,
            &[
                b"TS.ADD",
                b"seven",
                b"9007199254740993",
                b"-0",
                b"LABELS",
                b"x",
                b"a,b",
            ],
        );
        let operation = [b"TS.MGET".as_slice(), b"WITHLABELS", b"FILTER", b"x=a,b"];
        let reply = client.command(&local(&operation)).unwrap();
        let owned = Operation::new(&operation);
        let rows = parse(decoded(&reply), &owned.request(1, false), WireFormat::V2).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, b"seven");
        assert_eq!(
            bits(&rows[0].samples),
            vec![(9_007_199_254_740_993, (-0.0f64).to_bits())]
        );
    }
}
