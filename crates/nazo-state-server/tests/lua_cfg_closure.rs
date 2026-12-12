use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};

fn ask(client: &mut EmbeddedConnection<'_, '_>, command: &[&[u8]]) -> Vec<u8> {
    client.command(command).unwrap()
}

#[test]
fn memory_pressure_preserves_ordinary_and_exec_admission_after_lua_cfg_closure() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut control = runtime.connect(version);
        assert_eq!(ask(&mut client, &[b"SET", b"kept", b"value"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"SET", b"queued", b"must-not-commit"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(
            ask(
                &mut control,
                &[
                    b"CONFIG",
                    b"SET",
                    b"maxmemory-policy",
                    b"noeviction",
                    b"maxmemory",
                    b"1",
                ]
            ),
            b"+OK\r\n"
        );
        assert!(ask(&mut client, &[b"EXEC"]).starts_with(b"-EXECABORT "));
        assert_eq!(ask(&mut client, &[b"GET", b"kept"]), b"$5\r\nvalue\r\n");
        let nil = if version == RespVersion::Resp2 {
            b"$-1\r\n".as_slice()
        } else {
            b"_\r\n"
        };
        assert_eq!(ask(&mut client, &[b"GET", b"queued"]), nil);
        assert!(ask(&mut client, &[b"SET", b"blocked", b"v"]).starts_with(b"-OOM "));
        #[cfg(feature = "lua")]
        {
            // The Lua admission snapshot must still observe the outer pressure
            // guard. A no-writes script is allowed under that same pressure.
            assert!(ask(&mut client, &[b"EVAL", b"#!lua\nreturn 17", b"0"]).starts_with(b"-OOM "));
            assert_eq!(
                ask(
                    &mut client,
                    &[
                        b"EVAL",
                        b"#!lua flags=no-writes\nreturn redis.call('GET',KEYS[1])",
                        b"1",
                        b"kept",
                    ]
                ),
                b"$5\r\nvalue\r\n"
            );
            assert!(ask(&mut client, &[b"SET", b"blocked", b"v"]).starts_with(b"-OOM "));
        }
        assert_eq!(
            ask(&mut control, &[b"CONFIG", b"SET", b"maxmemory", b"0"]),
            b"+OK\r\n"
        );
        assert_eq!(ask(&mut client, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"SET", b"after", b"committed"]),
            b"+QUEUED\r\n"
        );
        assert_eq!(ask(&mut client, &[b"GET", b"after"]), b"+QUEUED\r\n");
        assert_eq!(
            ask(&mut client, &[b"EXEC"]),
            b"*2\r\n+OK\r\n$9\r\ncommitted\r\n"
        );
        assert_eq!(ask(&mut client, &[b"GET", b"blocked"]), nil);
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
#[test]
fn nested_lua_error_provenance_keeps_ignored_errors_out_of_errorstats() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        assert_eq!(
            ask(&mut client, &[b"HSET", b"hash", b"field", b"value"]),
            b":1\r\n"
        );
        assert_eq!(ask(&mut client, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"EVAL", b"return {redis.pcall('INCR',KEYS[1]),{err='D_CLOSURE counted'},{err='D_CLOSURE ignored',ignore_error_stats_update=true}}", b"1", b"hash"]),
            b"*3\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n-D_CLOSURE counted\r\n-D_CLOSURE ignored\r\n"
        );
        let errors = ask(&mut client, &[b"INFO", b"ERRORSTATS"]);
        assert_eq!(metric(&errors, "errorstat_WRONGTYPE:", "count="), 1);
        assert_eq!(metric(&errors, "errorstat_D_CLOSURE:", "count="), 1);
        assert_eq!(
            metric(
                &ask(&mut client, &[b"INFO", b"COMMANDSTATS"]),
                "cmdstat_eval:",
                "failed_calls="
            ),
            3
        );
        assert_eq!(ask(&mut client, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
        assert_eq!(
            ask(
                &mut client,
                &[
                    b"EVAL",
                    b"return {{err='D_CLOSURE ignored',ignore_error_stats_update=true}}",
                    b"0"
                ]
            ),
            b"*1\r\n-D_CLOSURE ignored\r\n"
        );
        let errors = ask(&mut client, &[b"INFO", b"ERRORSTATS"]);
        assert!(
            !String::from_utf8(errors)
                .unwrap()
                .contains("errorstat_D_CLOSURE:")
        );
        assert_eq!(
            metric(
                &ask(&mut client, &[b"INFO", b"COMMANDSTATS"]),
                "cmdstat_eval:",
                "failed_calls="
            ),
            1
        );
    }
}
