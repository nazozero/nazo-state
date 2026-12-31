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

#[cfg(any(feature = "json", feature = "timeseries"))]
#[test]
fn module_arity_rejections_include_incomplete_tuples_and_excess_arguments() {
    let cases: &[(&str, &[&[u8]])] = &[
        #[cfg(feature = "json")]
        ("json.mset", &[b"JSON.MSET", b"k", b"$", b"1", b"other"]),
        #[cfg(feature = "json")]
        ("json.objlen", &[b"JSON.OBJLEN", b"k", b"$", b"extra"]),
        #[cfg(feature = "timeseries")]
        ("ts.madd", &[b"TS.MADD", b"k", b"1", b"2", b"other"]),
    ];
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut client = runtime.connect(version);
        for &(name, command) in cases {
            expect(&mut client, &[command], name, &[(name, [0, 1, 0])], 1);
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
fn admission_identity_does_not_escape_into_exec_children_or_unknown_verbs() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        assert_eq!(ask(&mut c, &[b"MULTI"]), b"+OK\r\n");
        assert_eq!(ask(&mut c, &[b"SET", b"k", b"v"]), b"+QUEUED\r\n");
        assert_eq!(ask(&mut c, &[b"gEt", b"k"]), b"+QUEUED\r\n");
        assert_eq!(ask(&mut c, &[b"EXEC"]), b"*2\r\n+OK\r\n$1\r\nv\r\n");
        assert_eq!(ask(&mut c, &[b"GET", b"k"]), b"$1\r\nv\r\n");
        assert!(ask(&mut c, &[b"GET\0", b"k"]).starts_with(b"-"));
        assert!(ask(&mut c, &[b"GET"]).starts_with(b"-"));
        assert_eq!(
            counters(&mut c, &["exec", "set", "get"]),
            BTreeMap::from([
                ("exec".into(), [1, 0, 0]),
                ("get".into(), [2, 1, 0]),
                ("set".into(), [1, 0, 0]),
            ])
        );
    }
}

#[test]
fn memory_info_leaves_the_global_allocator_choice_to_the_host() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let info = String::from_utf8(ask(&mut client, &[b"INFO", b"MEMORY"])).unwrap();
    assert!(info.lines().any(|line| line == "mem_allocator:rust-global"));
}
