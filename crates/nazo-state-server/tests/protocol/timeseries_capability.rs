use super::request;
use super::{RespVersion, Server, expect, hello};

#[test]
fn timeseries_capability_inventory_matches_its_documented_module() {
    let expected = super::documented_commands("timeseries");
    assert_eq!(expected.len(), 23);
    let server = Server::start(None);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut socket = server.connect();
        hello(&mut socket, version);
        super::assert_inventory(&mut socket, version, b"timeseries", &expected, |_| {
            cfg!(feature = "timeseries")
        });
        super::assert_modules(
            &mut socket,
            version,
            &[
                (b"timeseries", cfg!(feature = "timeseries")),
                (b"search", cfg!(feature = "search")),
            ],
        );
        // XREAD shares its wait broker with TS.READ. Its route stays available.
        expect(
            &mut socket,
            &[
                &[b"XADD", b"ordinary-stream", b"1-0", b"field", b"value"],
                &[b"XREAD", b"STREAMS", b"ordinary-stream", b"0-0"],
            ],
            if version == RespVersion::Resp2 {
                b"$3\r\n1-0\r\n*1\r\n*2\r\n$15\r\nordinary-stream\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$5\r\nfield\r\n$5\r\nvalue\r\n"
            } else {
                b"$3\r\n1-0\r\n%1\r\n$15\r\nordinary-stream\r\n*1\r\n*2\r\n$3\r\n1-0\r\n*2\r\n$5\r\nfield\r\n$5\r\nvalue\r\n"
            },
        );
        expect(&mut socket, &[&[b"DEL", b"ordinary-stream"]], b":1\r\n");
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_capability_keeps_compaction_atomic_in_multi() {
    let server = Server::start(None);
    let mut socket = server.connect();
    expect(&mut socket, &[
        &[b"TS.CREATE", b"source"], &[b"TS.CREATE", b"sum"],
        &[b"TS.CREATERULE", b"source", b"sum", b"AGGREGATION", b"SUM", b"10"],
        &[b"MULTI"], &[b"TS.ADD", b"source", b"1", b"2"],
        &[b"TS.ADD", b"source", b"2", b"4"], &[b"TS.ADD", b"source", b"11", b"6"],
        &[b"EXEC"], &[b"TS.RANGE", b"sum", b"-", b"+"],
    ], b"+OK\r\n+OK\r\n+OK\r\n+OK\r\n+QUEUED\r\n+QUEUED\r\n+QUEUED\r\n*3\r\n:1\r\n:2\r\n:11\r\n*1\r\n*2\r\n:0\r\n+6\r\n");
}

#[cfg(not(feature = "timeseries"))]
#[test]
fn timeseries_capability_absence_rejects_every_execution_entry() {
    let server = Server::start(None);
    let mut socket = server.connect();
    for command in [
        &[b"TS.CREATE".as_slice(), b"blocked"][..],
        &[b"TS.READ", b"blocked", b"-", b"BLOCK", b"1", b"1"],
        &[b"TS.QUERYINDEX", b"label=value"],
        &[b"TIMESERIES.REFRESHCLUSTER"],
    ] {
        let reply = request(&mut socket, RespVersion::Resp2, command);
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    }
    let unavailable = request(&mut socket, RespVersion::Resp2, &[b"TS.CREATE", b"blocked"]);
    expect(&mut socket, &[&[b"MULTI"]], b"+OK\r\n");
    let reply = request(&mut socket, RespVersion::Resp2, &[b"TS.CREATE", b"blocked"]);
    assert_eq!(reply, unavailable);
    let reply = request(&mut socket, RespVersion::Resp2, &[b"EXEC"]);
    assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
    let reply = request(
        &mut socket,
        RespVersion::Resp2,
        &[
            b"EVAL",
            b"return redis.call('TS.CREATE', KEYS[1])",
            b"1",
            b"blocked",
        ],
    );
    assert!(reply.starts_with(b"-ERR"), "{reply:?}");

    let expected = if cfg!(feature = "lua") {
        b"-ERR Unknown Redis command called from script".as_slice()
    } else {
        b"-ERR unknown command 'EVAL'"
    };
    assert!(reply.starts_with(expected), "{reply:?}");

    expect(
        &mut socket,
        &[&[b"EXISTS", b"blocked"], &[b"PING"]],
        b":0\r\n+PONG\r\n",
    );
}

#[cfg(feature = "timeseries")]
fn check_series_replies(cases: &[(&str, &str)]) {
    let server = Server::start(None);
    let mut socket = server.connect();
    for &(command, expected) in cases {
        let args: Vec<_> = command
            .split_ascii_whitespace()
            .map(str::as_bytes)
            .collect();
        assert_eq!(
            request(&mut socket, RespVersion::Resp2, &args),
            expected.as_bytes(),
            "{command}"
        );
    }
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_delete_recomputes_the_aligned_bucket_from_retained_samples() {
    check_series_replies(&[
        ("TS.ADD s 0 1", ":0\r\n"),
        ("TS.ADD s 1 3", ":1\r\n"),
        ("TS.CREATE d LABELS kind agg", "+OK\r\n"),
        ("TS.CREATERULE s d AGGREGATION avg 4 1", "+OK\r\n"),
        ("TS.ADD s 3 5", ":3\r\n"),
        ("TS.ADD s 7 7", ":7\r\n"),
        ("TS.RANGE d - +", "*1\r\n*2\r\n:1\r\n+5\r\n"),
        ("TS.DEL s 3 3", ":1\r\n"),
        (
            "TS.RANGE d - + LATEST",
            "*2\r\n*2\r\n:1\r\n+3\r\n*2\r\n:5\r\n+7\r\n",
        ),
        (
            "TS.MRANGE - + LATEST FILTER kind=agg",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*2\r\n*2\r\n:1\r\n+3\r\n*2\r\n:5\r\n+7\r\n",
        ),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_get_checks_arity_before_lookup_and_option_after_lookup() {
    check_series_replies(&[
        ("TS.GET s BAD", "-ERR TSDB: the key does not exist\r\n"),
        (
            "TS.GET s LATEST extra",
            "-ERR wrong number of arguments for 'ts.get' command\r\n",
        ),
        ("TS.ADD s 1 2", ":1\r\n"),
        ("TS.GET s", "*2\r\n:1\r\n+2\r\n"),
        ("TS.GET s latest", "*2\r\n:1\r\n+2\r\n"),
        ("TS.GET s BAD", "-ERR TSDB: wrong 3rd argument\r\n"),
        (
            "TS.GET s LATEST extra",
            "-ERR wrong number of arguments for 'ts.get' command\r\n",
        ),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_counts_filter_nan_before_grouping_and_limit_after_alignment() {
    check_series_replies(&[
        ("TS.ADD a 1 1 LABELS g x", ":1\r\n"),
        ("TS.ADD b 1 2 LABELS g x", ":1\r\n"),
        (
            "TS.MADD a 2 NaN b 2 NaN a 3 2 b 3 NaN",
            "*4\r\n:2\r\n:2\r\n:3\r\n:3\r\n",
        ),
        (
            "TS.RANGE a - + AGGREGATION count,countall,countnan 10",
            "*1\r\n*4\r\n:0\r\n+2\r\n+3\r\n+1\r\n",
        ),
        ("TS.RANGE a 2 2 AGGREGATION count 10", "*0\r\n"),
        (
            "TS.RANGE a 2 2 AGGREGATION count 10 EMPTY",
            "*1\r\n*2\r\n:0\r\n+0\r\n",
        ),
        (
            "TS.MRANGE - + FILTER g=x GROUPBY g REDUCE count",
            "*1\r\n*3\r\n$3\r\ng=x\r\n*0\r\n*3\r\n*2\r\n:1\r\n+2\r\n*2\r\n:2\r\n+NaN\r\n*2\r\n:3\r\n+1\r\n",
        ),
        (
            "TS.MRANGE - + FILTER g=x GROUPBY g REDUCE countall",
            "-ERR TSDB: Invalid reducer type\r\n",
        ),
        (
            "TS.NREVRANGE 2 a b - + FILTER_BY_TS 1 2 3 COUNT 1 AGGREGATION count countnan 2",
            "*1\r\n*2\r\n:2\r\n*2\r\n+1\r\n+2\r\n",
        ),
        (
            "TS.NREVRANGE 2 a b - + COUNT 1",
            "*1\r\n*2\r\n:3\r\n*2\r\n+2\r\n+NaN\r\n",
        ),
        ("TS.QUERYLABELS LABELS", "*1\r\n$1\r\ng\r\n"),
        (
            "TS.QUERYLABELS VALUES g FILTER",
            "-ERR TSDB: FILTER given with no filter expressions\r\n",
        ),
        (
            "TS.QUERYINDEX g!=y",
            "-ERR TSDB: please provide at least one matcher\r\n",
        ),
        (
            "TS.QUERYLABELS LABELS FILTER g=",
            "-ERR TSDB: please provide at least one matcher\r\n",
        ),
        ("TS.QUERYINDEX g=x g!=y", "*2\r\n$1\r\na\r\n$1\r\nb\r\n"),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_latest_counts_shared_sources_once_and_explicit_keys_by_position() {
    let page = "*1\r\n*2\r\n:10\r\n*2\r\n+3\r\n+3\r\n";
    check_series_replies(&[
        ("TS.CREATE s", "+OK\r\n"),
        ("TS.CREATE d", "+OK\r\n"),
        ("TS.CREATE e", "+OK\r\n"),
        ("TS.CREATERULE s d AGGREGATION sum 10", "+OK\r\n"),
        ("TS.CREATERULE s e AGGREGATION sum 10", "+OK\r\n"),
        ("TS.ADD s 11 3", ":11\r\n"),
        (
            "CONFIG SET maxmemory-policy allkeys-lfu lfu-log-factor 0 lfu-decay-time 0",
            "+OK\r\n",
        ),
        ("TS.NRANGE 2 d e - + LATEST", page),
        ("OBJECT FREQ s", ":6\r\n"),
        ("OBJECT FREQ d", ":6\r\n"),
        ("OBJECT FREQ e", ":6\r\n"),
        ("TS.NREVRANGE 2 d d - + LATEST", page),
        ("OBJECT FREQ s", ":7\r\n"),
        ("OBJECT FREQ d", ":8\r\n"),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_multi_query_resolves_latest_only_with_a_live_source() {
    check_series_replies(&[
        ("TS.CREATE s", "+OK\r\n"),
        ("TS.CREATE d LABELS g x", "+OK\r\n"),
        ("TS.CREATERULE s d AGGREGATION sum 10", "+OK\r\n"),
        ("TS.ADD s 11 3", ":11\r\n"),
        ("TS.MGET FILTER g=x", "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*0\r\n"),
        (
            "TS.MGET LATEST FILTER g=x",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*2\r\n:10\r\n+3\r\n",
        ),
        (
            "TS.MREVRANGE - + LATEST AGGREGATION count,sum 10 FILTER g=x",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*1\r\n*3\r\n:10\r\n+1\r\n+3\r\n",
        ),
        ("DEL s", ":1\r\n"),
        (
            "TS.MGET LATEST FILTER g=x",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*0\r\n",
        ),
        ("SET s replacement", "+OK\r\n"),
        ("TS.RANGE d - + LATEST", "*0\r\n"),
        ("TS.NRANGE 1 d - + LATEST", "*0\r\n"),
        ("TS.NREVRANGE 1 d - + LATEST", "*0\r\n"),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn timeseries_latest_uses_the_current_source_when_destination_is_recreated() {
    check_series_replies(&[
        ("TS.CREATE a", "+OK\r\n"),
        ("TS.CREATE b", "+OK\r\n"),
        ("TS.CREATE d LABELS g x", "+OK\r\n"),
        ("TS.CREATERULE a d AGGREGATION sum 10", "+OK\r\n"),
        ("TS.ADD a 11 3", ":11\r\n"),
        ("DEL d", ":1\r\n"),
        ("TS.CREATE d LABELS g x", "+OK\r\n"),
        ("TS.CREATERULE b d AGGREGATION sum 10", "+OK\r\n"),
        ("TS.ADD b 21 5", ":21\r\n"),
        (
            "TS.MGET LATEST FILTER g=x",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*2\r\n:20\r\n+5\r\n",
        ),
        ("DEL d", ":1\r\n"),
        ("TS.CREATE d LABELS g x", "+OK\r\n"),
        ("TS.CREATERULE a d AGGREGATION sum 10", "+OK\r\n"),
        ("TS.ADD a 31 7", ":31\r\n"),
        (
            "TS.MRANGE - + LATEST FILTER g=x",
            "*1\r\n*3\r\n$1\r\nd\r\n*0\r\n*1\r\n*2\r\n:30\r\n+7\r\n",
        ),
    ]);
}

#[cfg(feature = "timeseries")]
#[test]
fn parked_reads_record_only_the_final_reply_and_flush_after_pause() {
    use std::{
        io::Write,
        time::{Duration, Instant},
    };
    let server = Server::start(None);
    let mut admin = server.connect();
    let mut reader = server.connect();
    let version = RespVersion::Resp2;
    let block =
        |admin: &mut std::net::TcpStream, reader: &mut std::net::TcpStream, timeout: &[u8]| {
            reader
                .write_all(&super::frame(&[
                    b"TS.READ", b"t", b"-", b"BLOCK", timeout, b"2",
                ]))
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let list = request(admin, version, &[b"CLIENT", b"LIST"]);
                if list.windows(7).any(|part| part == b"flags=b") {
                    break;
                }
                assert!(Instant::now() < deadline, "{list:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
    block(&mut admin, &mut reader, b"5000");
    let stats = |admin: &mut std::net::TcpStream| {
        let rows = request(admin, version, &[b"INFO", b"COMMANDSTATS"]);
        String::from_utf8(rows)
            .unwrap()
            .lines()
            .find(|row| row.starts_with("cmdstat_ts.read:"))
            .map(str::to_owned)
    };
    assert!(stats(&mut admin).is_none());
    assert_eq!(
        request(&mut admin, version, &[b"SET", b"t", b"str"]),
        b"+OK\r\n"
    );
    assert!(super::message(&mut reader, version).starts_with(b"-WRONGTYPE"));
    let row = stats(&mut admin).unwrap();
    assert!(
        row.contains("calls=1,") && row.contains("failed_calls=1"),
        "{row}"
    );
    assert_eq!(request(&mut admin, version, &[b"DEL", b"t"]), b":1\r\n");
    assert_eq!(
        request(&mut admin, version, &[b"TS.ADD", b"t", b"1", b"11"]),
        b":1\r\n"
    );
    block(&mut admin, &mut reader, b"250");
    assert_eq!(
        request(&mut admin, version, &[b"CLIENT", b"PAUSE", b"400", b"ALL"]),
        b"+OK\r\n"
    );
    assert_eq!(
        super::message(&mut reader, version),
        b"*1\r\n*2\r\n:1\r\n+11\r\n"
    );
    let row = stats(&mut admin).unwrap();
    assert!(
        row.contains("calls=2,") && row.contains("failed_calls=1"),
        "{row}"
    );
    let id = request(&mut reader, version, &[b"CLIENT", b"ID"]);
    let id = &id[1..id.len() - 2];
    for kind in [b"TIMEOUT".as_slice(), b"ERROR"] {
        block(&mut admin, &mut reader, b"0");
        assert_eq!(
            request(&mut admin, version, &[b"CLIENT", b"UNBLOCK", id, kind]),
            b":1\r\n"
        );
        let reply = super::message(&mut reader, version);
        if kind == b"TIMEOUT" {
            assert_eq!(reply, b"*1\r\n*2\r\n:1\r\n+11\r\n");
        } else {
            assert!(reply.starts_with(b"-UNBLOCKED"));
        }
    }
}
