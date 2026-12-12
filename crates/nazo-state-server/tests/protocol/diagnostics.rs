use super::{Frame, Limits, RespVersion, Server, decode, frame, hello, message};
use std::{io::Write, net::TcpStream};

fn request(socket: &mut TcpStream, version: RespVersion, args: &[&[u8]]) -> Vec<u8> {
    socket.write_all(&frame(args)).unwrap();
    message(socket, version)
}

fn slow_arguments(socket: &mut TcpStream, version: RespVersion) -> Vec<Vec<Vec<u8>>> {
    let bytes = request(socket, version, &[b"SLOWLOG", b"GET", b"-1"]);
    let value = decode(&bytes, version, Limits::default())
        .unwrap()
        .unwrap()
        .0;
    let Frame::Array(entries) = value else {
        panic!("SLOWLOG GET array: {value:?}")
    };
    entries
        .into_iter()
        .map(|entry| {
            let Frame::Array(fields) = entry else {
                panic!("slowlog entry: {entry:?}")
            };
            assert_eq!(fields.len(), 8);
            let Frame::Array(args) = &fields[3] else {
                panic!("slowlog arguments: {:?}", fields[3])
            };
            args.iter()
                .map(|arg| match arg {
                    Frame::Bulk(bytes) => bytes.to_vec(),
                    other => panic!("slowlog argument: {other:?}"),
                })
                .collect()
        })
        .collect()
}

#[test]
fn slowlog_dynamic_threshold_and_zero_capacity_take_effect_over_tcp() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let server = Server::start(None);
        let mut socket = server.connect();
        hello(&mut socket, version);
        assert_eq!(
            request(
                &mut socket,
                version,
                &[
                    b"MSET",
                    b"slow-first",
                    b"value",
                    b"slow-disabled",
                    b"value",
                    b"slow-resumed",
                    b"value",
                    b"slow-zero-capacity",
                    b"value",
                    b"slow-restored",
                    b"value",
                ],
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(
                &mut socket,
                version,
                &[
                    b"CONFIG",
                    b"SET",
                    b"slowlog-log-slower-than",
                    b"0",
                    b"slowlog-max-len",
                    b"64"
                ],
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-first"]),
            b"$5\r\nvalue\r\n"
        );
        // SLOWLOG queries can themselves be logged at threshold zero. Select
        // the executed GET, rather than assuming a total retained entry count.
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-first".to_vec()])
        );

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"-1"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"RESET"]),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-disabled"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"LEN"]),
            b":0\r\n"
        );
        assert!(slow_arguments(&mut socket, version).is_empty());

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"0"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-resumed"]),
            b"$5\r\nvalue\r\n"
        );
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-resumed".to_vec()])
        );

        // A zero capacity must clear earlier entries and suppress new ones,
        // even while every completed command still meets the duration limit.
        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-max-len", b"0"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-zero-capacity"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SLOWLOG", b"LEN"]),
            b":0\r\n"
        );
        assert!(slow_arguments(&mut socket, version).is_empty());

        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"CONFIG", b"SET", b"slowlog-max-len", b"64"]
            ),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"slow-restored"]),
            b"$5\r\nvalue\r\n"
        );
        assert!(
            slow_arguments(&mut socket, version)
                .contains(&vec![b"GET".to_vec(), b"slow-restored".to_vec()])
        );
    }
}

#[cfg(feature = "lua")]
fn metric(reply: &[u8], row: &str, field: &str) -> u64 {
    let text = std::str::from_utf8(reply).unwrap();
    let fields = text
        .lines()
        .find_map(|line| line.strip_prefix(row))
        .unwrap_or_else(|| panic!("missing {row} in {text:?}"));
    fields
        .split(',')
        .find_map(|item| item.strip_prefix(field))
        .unwrap_or_else(|| panic!("missing {field} in {fields:?}"))
        .parse()
        .unwrap()
}

#[cfg(feature = "lua")]
fn monitor_until(
    socket: &mut TcpStream,
    version: RespVersion,
    end_command: &str,
) -> Vec<(String, String)> {
    let mut observed = Vec::new();
    // The ordinary ECHO is a command-order boundary, so no sleeps or timing
    // assertions are needed to decide whether an observation is missing.
    for _ in 0..16 {
        let bytes = message(socket, version);
        let value = decode(&bytes, version, Limits::default())
            .unwrap()
            .unwrap()
            .0;
        let Frame::Simple(line) = value else {
            panic!("MONITOR simple string: {value:?}")
        };
        let (prefix, command) = std::str::from_utf8(line).unwrap().split_once("] ").unwrap();
        let (_, location) = prefix.split_once(" [").unwrap();
        let (database, origin) = location.split_once(' ').unwrap();
        assert_eq!(database, "0");
        observed.push((origin.to_owned(), command.to_owned()));
        if command == end_command {
            return observed;
        }
    }
    panic!("MONITOR did not reach {end_command:?}: {observed:?}")
}

#[cfg(feature = "lua")]
#[test]
fn lua_errors_and_exec_restore_tcp_statistics_and_monitor() {
    // Keep the nested error objects identical to lua_cfg_closure's public
    // contract; TCP also crosses the Lua worker and reactor scopes.
    const MIXED: &[u8] = b"return {redis.pcall('INCR',KEYS[1]),{err='D_CLOSURE counted'},{err='D_CLOSURE ignored',ignore_error_stats_update=true}}";
    const IGNORED: &[u8] = b"return {{err='D_CLOSURE ignored',ignore_error_stats_update=true}}";
    const END: &str = r#""ECHO" "h-observations-finished""#;

    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let server = Server::start(None);
        let mut socket = server.connect();
        hello(&mut socket, version);
        assert_eq!(
            request(
                &mut socket,
                version,
                &[b"HSET", b"hash", b"field", b"value"]
            ),
            b":1\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"SET", b"kept", b"value"]),
            b"+OK\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"CONFIG", b"RESETSTAT"]),
            b"+OK\r\n"
        );
        let mut monitor = server.connect();
        hello(&mut monitor, version);
        assert_eq!(request(&mut monitor, version, &[b"MONITOR"]), b"+OK\r\n");

        assert_eq!(
            request(&mut socket, version, &[b"EVAL", MIXED, b"1", b"hash"]),
            b"*3\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n-D_CLOSURE counted\r\n-D_CLOSURE ignored\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"kept"]),
            b"$5\r\nvalue\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"EVAL", IGNORED, b"0"]),
            b"*1\r\n-D_CLOSURE ignored\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"kept"]),
            b"$5\r\nvalue\r\n"
        );

        assert_eq!(request(&mut socket, version, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            request(&mut socket, version, &[b"SET", b"kept", b"changed"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"kept"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"EXEC"]),
            b"*2\r\n+OK\r\n$7\r\nchanged\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"GET", b"kept"]),
            b"$7\r\nchanged\r\n"
        );
        assert_eq!(
            request(&mut socket, version, &[b"ECHO", b"h-observations-finished"]),
            b"$23\r\nh-observations-finished\r\n"
        );

        let origin = socket.local_addr().unwrap().to_string();
        let outer = |command: String| (origin.clone(), command);
        assert_eq!(
            monitor_until(&mut monitor, version, END),
            vec![
                outer(format!(
                    r#""EVAL" "{}" "1" "hash""#,
                    std::str::from_utf8(MIXED).unwrap()
                )),
                ("lua".to_owned(), r#""INCR" "hash""#.to_owned()),
                outer(r#""GET" "kept""#.to_owned()),
                outer(format!(
                    r#""EVAL" "{}" "0""#,
                    std::str::from_utf8(IGNORED).unwrap()
                )),
                outer(r#""GET" "kept""#.to_owned()),
                outer(r#""MULTI""#.to_owned()),
                outer(r#""SET" "kept" "changed""#.to_owned()),
                outer(r#""GET" "kept""#.to_owned()),
                outer(r#""EXEC""#.to_owned()),
                outer(r#""GET" "kept""#.to_owned()),
                outer(END.to_owned()),
            ]
        );
        assert_eq!(request(&mut monitor, version, &[b"RESET"]), b"+RESET\r\n");
        assert_eq!(request(&mut monitor, version, &[b"PING"]), b"+PONG\r\n");

        let errors = request(&mut socket, version, &[b"INFO", b"ERRORSTATS"]);
        assert_eq!(metric(&errors, "errorstat_WRONGTYPE:", "count="), 1);
        assert_eq!(metric(&errors, "errorstat_D_CLOSURE:", "count="), 1);
        let commands = request(&mut socket, version, &[b"INFO", b"COMMANDSTATS"]);
        for (row, calls, failures) in [
            ("cmdstat_eval:", 2, 4),
            ("cmdstat_incr:", 1, 1),
            ("cmdstat_get:", 4, 0),
            ("cmdstat_set:", 1, 0),
            ("cmdstat_exec:", 1, 0),
        ] {
            assert_eq!(metric(&commands, row, "calls="), calls, "{row}");
            assert_eq!(metric(&commands, row, "failed_calls="), failures, "{row}");
            assert_eq!(metric(&commands, row, "rejected_calls="), 0, "{row}");
        }
    }
}
