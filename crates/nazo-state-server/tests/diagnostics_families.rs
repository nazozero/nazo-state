use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use std::collections::BTreeMap;

fn ask(client: &mut EmbeddedConnection<'_, '_>, command: &[&[u8]]) -> Vec<u8> {
    client.command(command).unwrap()
}

fn counters(
    client: &mut EmbeddedConnection<'_, '_>,
    families: &[&str],
) -> BTreeMap<String, [u64; 3]> {
    let reply = ask(client, &[b"INFO", b"COMMANDSTATS"]);
    String::from_utf8(reply)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let (name, values) = line.strip_prefix("cmdstat_")?.split_once(':')?;
            let lower = name.to_ascii_lowercase();
            if !families.iter().any(|family| {
                lower == *family
                    || lower
                        .strip_prefix(family)
                        .is_some_and(|rest| rest.starts_with('|'))
            }) {
                return None;
            }
            let values = values
                .split(',')
                .filter_map(|item| item.split_once('='))
                .collect::<BTreeMap<_, _>>();
            Some((
                name.to_owned(),
                [
                    values["calls"].parse().unwrap(),
                    values["rejected_calls"].parse().unwrap(),
                    values["failed_calls"].parse().unwrap(),
                ],
            ))
        })
        .collect()
}

fn expect(
    client: &mut EmbeddedConnection<'_, '_>,
    commands: &[&[&[u8]]],
    family: &str,
    expected: &[(&str, [u64; 3])],
    errors: u64,
) {
    assert_eq!(ask(client, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
    for command in commands {
        ask(client, command);
    }
    assert_eq!(
        counters(client, &[family]),
        expected
            .iter()
            .map(|(name, counts)| (name.to_string(), *counts))
            .collect()
    );
    let reply = String::from_utf8(ask(client, &[b"INFO", b"ERRORSTATS"])).unwrap();
    if errors == 0 {
        assert!(!reply.contains("errorstat_ERR:"), "{reply}");
    } else {
        assert!(
            reply.contains(&format!("errorstat_ERR:count={errors}\r\n")),
            "{reply}"
        );
    }
}

#[test]
fn family_counters_survive_unknown_subcommands_and_parent_arity_errors() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        expect(
            &mut client,
            &[
                &[b"CLIENT", b"bad"],
                &[b"CLIENT", b"ID"],
                &[b"CLIENT", b"GETNAME"],
            ],
            "client",
            &[("client|id", [1, 0, 0]), ("client|getname", [1, 0, 0])],
            1,
        );
        expect(
            &mut client,
            &[&[b"CLIENT"], &[b"CLIENT", b"ID"], &[b"CLIENT", b"GETNAME"]],
            "client",
            &[
                ("client", [0, 1, 0]),
                ("client|id", [1, 0, 0]),
                ("client|getname", [1, 0, 0]),
            ],
            1,
        );
        expect(
            &mut client,
            &[
                &[b"CONFIG", b"bad"],
                &[b"CONFIG", b"GET", b"timeout"],
                &[b"CONFIG", b"SET", b"timeout", b"0"],
            ],
            "config",
            &[
                ("config|resetstat", [1, 0, 0]),
                ("config|get", [1, 0, 0]),
                ("config|set", [1, 0, 0]),
            ],
            1,
        );
        expect(
            &mut client,
            &[&[b"ACL", b"bad"], &[b"ACL", b"WHOAMI"], &[b"ACL", b"USERS"]],
            "acl",
            &[("acl|whoami", [1, 0, 0]), ("acl|users", [1, 0, 0])],
            1,
        );
        expect(
            &mut client,
            &[&[b"COMMAND", b"bad"], &[b"COMMAND", b"COUNT"]],
            "command",
            &[("command|count", [1, 0, 0])],
            1,
        );
        expect(
            &mut client,
            &[&[b"COMMAND"], &[b"COMMAND", b"COUNT"]],
            "command",
            &[("command", [1, 0, 0]), ("command|count", [1, 0, 0])],
            0,
        );
        for commands in [
            [&[b"CLIENT".as_slice(), b""][..], &[b"CLIENT"]],
            [&[b"CLIENT".as_slice()][..], &[b"CLIENT", b""]],
        ] {
            expect(
                &mut client,
                &commands,
                "client",
                &[("client", [0, 1, 0])],
                2,
            );
        }
        for commands in [
            [&[b"COMMAND".as_slice(), b""][..], &[b"COMMAND"]],
            [&[b"COMMAND".as_slice()][..], &[b"COMMAND", b""]],
        ] {
            expect(
                &mut client,
                &commands,
                "command",
                &[("command", [1, 0, 0])],
                1,
            );
        }
    }
}

#[test]
fn top_level_counters_use_registered_names_and_case_insensitive_lookup() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        assert_eq!(ask(&mut client, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");
        for command in [
            &[b"SET".as_slice(), b"core", b"value"][..],
            &[b"GET", b"core"],
            &[b"gEt", b"absent"],
            #[cfg(feature = "probabilistic")]
            &[b"BF.ADD", b"bloom", b"a"],
            #[cfg(feature = "probabilistic")]
            &[b"bf.add", b"bloom", b"b"],
            #[cfg(feature = "probabilistic")]
            &[b"BF.EXISTS", b"bloom", b"a"],
            #[cfg(feature = "search")]
            &[b"FT._LIST"],
            #[cfg(feature = "search")]
            &[b"fT._lIsT"],
            #[cfg(feature = "search")]
            &[b"FT.SEARCH", b"missing-index", b"*"],
        ] {
            ask(&mut client, command);
        }
        assert_eq!(
            counters(
                &mut client,
                &["get", "set", "bf.add", "bf.exists", "ft._list", "ft.search"]
            ),
            BTreeMap::from([
                ("set".into(), [1, 0, 0]),
                ("get".into(), [2, 0, 0]),
                #[cfg(feature = "probabilistic")]
                ("bf.add".into(), [2, 0, 0]),
                #[cfg(feature = "probabilistic")]
                ("bf.exists".into(), [1, 0, 0]),
                #[cfg(feature = "search")]
                ("FT._LIST".into(), [2, 0, 0]),
                #[cfg(feature = "search")]
                ("FT.SEARCH".into(), [1, 0, 1]),
            ])
        );
        let reply = String::from_utf8(ask(&mut client, &[b"INFO", b"ERRORSTATS"])).unwrap();
        #[cfg(feature = "search")]
        assert!(reply.contains("errorstat_SEARCH_INDEX_NOT_FOUND:count=1\r\n"));
        #[cfg(not(feature = "search"))]
        assert!(!reply.contains("errorstat_SEARCH_INDEX_NOT_FOUND:"));
    }
}

#[test]
fn admitted_identity_preserves_children_errors_rename_and_database_controls() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        let mut observer = runtime.connect(version);
        assert_eq!(
            ask(&mut client, &[b"HSET", b"typed", b"field", b"value"]),
            b":1\r\n"
        );
        assert_eq!(ask(&mut client, &[b"CONFIG", b"RESETSTAT"]), b"+OK\r\n");

        assert_eq!(ask(&mut client, &[b"SET", b"base", b"v"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"gEt", b"base"]), b"$1\r\nv\r\n");
        assert!(ask(&mut client, &[b"GET", b"typed"]).starts_with(b"-WRONGTYPE "));
        assert_eq!(
            ask(&mut client, &[b"SET"]),
            b"-ERR wrong number of arguments for 'set' command\r\n"
        );
        assert_eq!(
            ask(&mut client, &[b"ReNaMe", b"base", b"renamed"]),
            b"+OK\r\n"
        );
        assert_eq!(ask(&mut client, &[b"GET", b"renamed"]), b"$1\r\nv\r\n");

        assert_eq!(ask(&mut client, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"SET", b"tx", b"t"]), b"+QUEUED\r\n");
        assert_eq!(ask(&mut client, &[b"GET", b"tx"]), b"+QUEUED\r\n");
        // Queued commands are admitted but have not acquired execution counts.
        assert_eq!(
            counters(&mut observer, &["get", "set"]),
            BTreeMap::from([("get".into(), [3, 0, 1]), ("set".into(), [1, 1, 0])])
        );
        assert_eq!(ask(&mut client, &[b"EXEC"]), b"*2\r\n+OK\r\n$1\r\nt\r\n");
        #[cfg(feature = "lua")]
        assert_eq!(
            ask(
                &mut client,
                &[
                    b"EVAL",
                    b"redis.call('SET','lua','l');return redis.call('GET','lua')",
                    b"0",
                ],
            ),
            b"$1\r\nl\r\n"
        );

        assert_eq!(ask(&mut client, &[b"SELECT", b"2"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"SET", b"selected", b"s"]), b"+OK\r\n");
        assert_eq!(ask(&mut client, &[b"GET", b"selected"]), b"$1\r\ns\r\n");
        assert_eq!(ask(&mut client, &[b"SELECT", b"0"]), b"+OK\r\n");
        assert_eq!(
            ask(&mut client, &[b"GET", b"selected"]),
            match version {
                RespVersion::Resp2 => b"$-1\r\n".as_slice(),
                RespVersion::Resp3 => b"_\r\n",
            }
        );
        assert_eq!(
            counters(
                &mut observer,
                &[
                    "get",
                    "set",
                    "rename",
                    "multi",
                    "exec",
                    #[cfg(feature = "lua")]
                    "eval",
                    "select",
                ],
            ),
            BTreeMap::from([
                ("get".into(), [6 + u64::from(cfg!(feature = "lua")), 0, 1]),
                ("set".into(), [3 + u64::from(cfg!(feature = "lua")), 1, 0]),
                ("rename".into(), [1, 0, 0]),
                ("multi".into(), [1, 0, 0]),
                ("exec".into(), [1, 0, 0]),
                #[cfg(feature = "lua")]
                ("eval".into(), [1, 0, 0]),
                ("select".into(), [2, 0, 0]),
            ])
        );
        let errors = String::from_utf8(ask(&mut observer, &[b"INFO", b"ERRORSTATS"])).unwrap();
        assert!(errors.contains("errorstat_ERR:count=1\r\n"), "{errors}");
        assert!(
            errors.contains("errorstat_WRONGTYPE:count=1\r\n"),
            "{errors}"
        );
    }
}
