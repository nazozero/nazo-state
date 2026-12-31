use super::*;

use super::test_support::ask;

fn transaction(c: &mut EmbeddedConnection<'_, '_>, commands: &[&[&[u8]]]) -> Vec<u8> {
    ask(c, &[b"MULTI"], b"+OK\r\n");
    for command in commands {
        ask(c, command, b"+QUEUED\r\n");
    }
    c.command(&[b"EXEC"]).unwrap()
}

fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut c = runtime.connect(version);
    assert_eq!(transaction(&mut c, &[&[b"AUTH",b"bad"],&[b"ACL",b"WHOAMI"]]),
        b"*2\r\n-ERR AUTH <password> called without any password configured for the default user. Are you sure your configuration is correct?\r\n$7\r\ndefault\r\n");
    let reply = transaction(
        &mut c,
        &[
            &[b"HELLO", b"3", b"SETNAME", b"three"],
            &[b"GET", b"absent"],
            &[b"CLIENT", b"GETNAME"],
            &[b"HELLO", b"2"],
            &[b"GET", b"absent"],
        ],
    );
    assert!(reply.starts_with(b"*5\r\n%7\r\n"));
    assert!(
        reply
            .windows(b"_\r\n$5\r\nthree\r\n*14\r\n".len())
            .any(|part| part == b"_\r\n$5\r\nthree\r\n*14\r\n")
    );
    assert!(reply.ends_with(b"$-1\r\n"));
    ask(&mut c, &[b"GET", b"absent"], b"$-1\r\n");
    assert_eq!(
        transaction(
            &mut c,
            &[
                &[b"CLIENT", b"SETNAME", b"new"],
                &[b"CLIENT", b"GETNAME"],
                &[b"CLIENT", b"SETNAME", b""],
                &[b"CLIENT", b"GETNAME"]
            ]
        ),
        b"*4\r\n+OK\r\n$3\r\nnew\r\n+OK\r\n$-1\r\n"
    );
    let controls: &[&[&[u8]]] = &[
        #[cfg(feature = "cluster")]
        &[b"ASKING"],
        #[cfg(feature = "cluster")]
        &[b"READONLY"],
        #[cfg(feature = "cluster")]
        &[b"READWRITE"],
        #[cfg(feature = "cluster")]
        &[b"CLUSTER", b"INFO"],
        #[cfg(feature = "replication")]
        &[b"REPLCONF", b"listening-port", b"0"],
    ];
    let mut expected = format!("*{}\r\n", controls.len()).into_bytes();
    for command in controls {
        expected.extend_from_slice(if command[0] == b"REPLCONF" {
            b"+OK\r\n"
        } else {
            b"-ERR This instance has cluster support disabled\r\n"
        });
    }
    assert_eq!(transaction(&mut c, controls), expected);
    #[cfg(not(feature = "cluster"))]
    for command in [
        &[b"CLUSTER".as_slice(), b"INFO"][..],
        &[b"ASKING"],
        &[b"READONLY"],
        &[b"READWRITE"],
        &[b"SEARCH.CLUSTERINFO"],
        &[b"SEARCH.CLUSTERREFRESH"],
    ] {
        let reply = c.command(command).unwrap();
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        let unavailable = reply;
        ask(&mut c, &[b"MULTI"], b"+OK\r\n");
        ask(
            &mut c,
            &[b"SET", b"must-not-commit", b"value"],
            b"+QUEUED\r\n",
        );
        ask(&mut c, command, &unavailable);
        let reply = c.command(&[b"EXEC"]).unwrap();
        assert!(reply.starts_with(b"-EXECABORT"), "{reply:?}");
        ask(&mut c, &[b"GET", b"must-not-commit"], b"$-1\r\n");
        let mut script: Vec<&[u8]> = vec![b"EVAL", b"return redis.call(table.unpack(ARGV))", b"0"];
        script.extend_from_slice(command);
        let reply = c.command(&script).unwrap();

        #[cfg(not(feature = "lua"))]
        assert!(
            reply.starts_with(b"-ERR unknown command 'EVAL'"),
            "{reply:?}"
        );
        #[cfg(feature = "lua")]
        assert!(
            reply.starts_with(b"-ERR Unknown Redis command called from script"),
            "{reply:?}"
        );
    }
    ask(
        &mut c,
        &[
            b"CONFIG",
            b"SET",
            b"maxmemory-policy",
            b"allkeys-lfu",
            b"lfu-log-factor",
            b"0",
            b"lfu-decay-time",
            b"0",
        ],
        b"+OK\r\n",
    );
    ask(&mut c, &[b"SET", b"frequency", b"1"], b"+OK\r\n");
    assert_eq!(
        transaction(
            &mut c,
            &[
                &[b"CLIENT", b"NO-TOUCH", b"ON"],
                &[b"GET", b"frequency"],
                &[b"OBJECT", b"FREQ", b"frequency"],
                &[b"CLIENT", b"NO-TOUCH", b"OFF"],
                &[b"GET", b"frequency"],
                &[b"OBJECT", b"FREQ", b"frequency"]
            ]
        ),
        b"*6\r\n+OK\r\n$1\r\n1\r\n:5\r\n+OK\r\n$1\r\n1\r\n:6\r\n"
    );
    ask(&mut c, &[b"CLIENT", b"NO-TOUCH", b"ON"], b"+OK\r\n");
    assert_eq!(
        transaction(
            &mut c,
            &[
                &[b"GET", b"frequency"],
                &[b"CLIENT", b"NO-TOUCH", b"OFF"],
                &[b"GET", b"frequency"],
                &[b"OBJECT", b"FREQ", b"frequency"]
            ]
        ),
        b"*4\r\n$1\r\n1\r\n+OK\r\n$1\r\n1\r\n:7\r\n"
    );
    ask(
        &mut c,
        &[
            b"ACL",
            b"SETUSER",
            b"limited",
            b"reset",
            b"on",
            b">secret",
            b"+@all",
            b"-set",
            b"~allowed*",
            b"&*",
        ],
        b"+OK\r\n",
    );
    assert_eq!(transaction(&mut c,&[&[b"AUTH",b"limited",b"secret"],&[b"ACL",b"WHOAMI"],&[b"SET",b"allowed-key",b"blocked"],&[b"AUTH",b"default",b"unused"],&[b"SET",b"allowed-key",b"written"],&[b"ACL",b"WHOAMI"]]),b"*6\r\n+OK\r\n$7\r\nlimited\r\n-NOPERM ACLs rules changed between the moment the transaction was accumulated and the EXEC call. This command is no longer allowed for the following reason: no permission to execute the command or subcommand\r\n+OK\r\n+OK\r\n$7\r\ndefault\r\n");
    ask(&mut c, &[b"GET", b"allowed-key"], b"$7\r\nwritten\r\n");
    ask(&mut c, &[b"AUTH", b"limited", b"secret"], b"+OK\r\n");

    ask(&mut c, &[b"AUTH", b"default", b"unused"], b"+OK\r\n");
    ask(&mut c, &[b"MULTI"], b"+OK\r\n");
    ask(
        &mut c,
        &[b"SET", b"discarded-by-quit", b"v"],
        b"+QUEUED\r\n",
    );
    ask(&mut c, &[b"QUIT"], b"+OK\r\n");
    assert_eq!(
        c.command(&[b"PING"]).unwrap_err().kind(),
        std::io::ErrorKind::NotConnected
    );
    ask(
        &mut runtime.connect(RespVersion::Resp2),
        &[b"GET", b"discarded-by-quit"],
        b"$-1\r\n",
    );
}

#[test]
fn exec_controls_change_connection_state_before_the_next_child() {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            check(&EmbeddedCommands::memory(&store), version);
            let root = std::env::temp_dir().join(format!(
                "nazo-session-controls-{}-{version:?}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let write = WriteStore::open(root.join("write")).unwrap();
            check(&EmbeddedCommands::write(&write), version);
            let sync = DurableStore::open(root.join("sync")).unwrap();
            check(&EmbeddedCommands::sync(&sync), version);
            drop((write, sync));
            std::fs::remove_dir_all(root).unwrap();
        }
        send.send(()).unwrap();
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("EXEC connection controls re-entered held storage locks");
    worker.join().unwrap();
}

#[test]
fn mixed_native_config_is_visible_to_following_exec_children() {
    fn check_config(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
        let mut c = runtime.connect(version);
        {
            ask(&mut c, &[b"DEL", b"bitmap", b"array"], b":0\r\n");
            ask(
                &mut c,
                &[
                    b"CONFIG",
                    b"SET",
                    b"bitmap-default-roaring",
                    b"no",
                    b"array-slice-size",
                    b"256",
                ],
                b"+OK\r\n",
            );
            let set: &[&[u8]] = &[
                b"CONFIG",
                b"SET",
                b"appendonly",
                b"no",
                b"bitmap-default-roaring",
                b"yes",
                b"array-slice-size",
                b"512",
            ];
            let config_get = match version {
                RespVersion::Resp2 => b"*2\r\n".as_slice(),
                RespVersion::Resp3 => b"%1\r\n".as_slice(),
            };
            let mut expected = b"*4\r\n+OK\r\n:0\r\n+bitmap\r\n".to_vec();
            expected.extend_from_slice(config_get);
            expected.extend_from_slice(b"$16\r\narray-slice-size\r\n$3\r\n512\r\n");
            assert_eq!(
                transaction(
                    &mut c,
                    &[
                        set,
                        &[b"SETBIT", b"bitmap", b"256", b"1"],
                        &[b"TYPE", b"bitmap"],
                        &[b"CONFIG", b"GET", b"array-slice-size"],
                    ]
                ),
                expected
            );

            ask(&mut c, &[b"DEL", b"bitmap"], b":1\r\n");

            // A zero/nonzero transition switches allocation accounting. Both
            // the declared-key and whole-store EXEC paths already own rows.
            for scoped in [false, true] {
                for limit in [b"104857600".as_slice(), b"0"] {
                    let set: &[&[u8]] = &[
                        b"CONFIG",
                        b"SET",
                        b"maxmemory-policy",
                        b"noeviction",
                        b"MaxMemory",
                        limit,
                    ];
                    let commands: &[&[&[u8]]] = &[
                        set,
                        &[b"SET", b"key", limit],
                        &[b"CONFIG", b"GET", b"maxmemory"],
                        &[b"DBSIZE"],
                    ];
                    let commands = if scoped { commands } else { &commands[..3] };
                    let mut expected =
                        format!("*{}\r\n+OK\r\n+OK\r\n", commands.len()).into_bytes();
                    expected.extend_from_slice(config_get);
                    expected.extend_from_slice(b"$9\r\nmaxmemory\r\n");
                    crate::resp::bulk(&mut expected, Some(limit));
                    if scoped {
                        expected.extend_from_slice(b":1\r\n");
                    }
                    assert_eq!(transaction(&mut c, commands), expected);
                    let mut value = Vec::new();
                    crate::resp::bulk(&mut value, Some(limit));
                    ask(&mut c, &[b"GET", b"key"], &value);
                }
            }
            ask(&mut c, &[b"DEL", b"key"], b":1\r\n");
        }
    }
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            check_config(&EmbeddedCommands::memory(&store), version);
            let root = std::env::temp_dir().join(format!(
                "nazo-config-exec-{}-{version:?}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let write = WriteStore::open(root.join("write")).unwrap();
            check_config(&EmbeddedCommands::write(&write), version);
            let sync = DurableStore::open(root.join("sync")).unwrap();
            check_config(&EmbeddedCommands::sync(&sync), version);
            drop((write, sync));
            std::fs::remove_dir_all(root).unwrap();
        }
        send.send(()).unwrap();
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("mixed CONFIG in EXEC re-entered held storage locks");
    worker.join().unwrap();
}

#[cfg(feature = "cluster")]
#[test]
fn atomic_slot_migration_is_rejected_without_changing_embedded_state() {
    const DISABLED: &[u8] = b"-ERR This instance has cluster support disabled\r\n";
    const ERROR: &[u8] = b"-ERR atomic slot migration is not supported by NazoState\r\n";
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(1);
        let runtime = EmbeddedCommands::memory(&store);
        let mut connection = runtime.connect(version);
        ask(&mut connection, &[b"SET", b"counter", b"1"], b"+OK\r\n");
        for command in [
            &[b"CLUSTER".as_slice(), b"MIGRATION", b"STATUS", b"ALL"][..],
            &[b"CLUSTER", b"MIGRATION", b"IMPORT", b"0", b"16383"],
            &[b"CLUSTER", b"MIGRATION", b"CANCEL", b"ALL"],
            &[b"CLUSTER", b"SYNCSLOTS", b"CONF", b"NODE-ID", b"source"],
            &[b"CLUSTER", b"SYNCSLOTS", b"SYNC", b"task", b"0", b"16383"],
            &[b"cluster", b"syncslots", b"RDBCHANNEL", b"task"],
        ] {
            ask(
                &mut connection,
                command,
                if command[1] == b"MIGRATION" {
                    DISABLED
                } else {
                    ERROR
                },
            );
        }
        ask(&mut connection, &[b"GET", b"counter"], b"$1\r\n1\r\n");
        let mut expected = b"*4\r\n:2\r\n".to_vec();
        expected.extend_from_slice(DISABLED);
        expected.extend_from_slice(ERROR);
        expected.extend_from_slice(b":3\r\n");
        assert_eq!(
            transaction(
                &mut connection,
                &[
                    &[b"INCR", b"counter"],
                    &[b"CLUSTER", b"MIGRATION", b"STATUS", b"ALL"],
                    &[b"CLUSTER", b"SYNCSLOTS", b"SYNC", b"task", b"0", b"16383"],
                    &[b"INCR", b"counter"],
                ],
            ),
            expected
        );
        ask(&mut connection, &[b"GET", b"counter"], b"$1\r\n3\r\n");
        ask(
            &mut connection,
            &[b"CLUSTER", b"INFO"],
            b"-ERR This instance has cluster support disabled\r\n",
        );
    }
}

#[test]
fn closed_embedded_clients_release_registration_without_listing() {
    use std::sync::Arc;
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut live = runtime.connect(RespVersion::Resp2);
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        for kind in 0..4 {
            let mut c = runtime.connect(v);
            let witness = Arc::clone(&c.client.session.record);
            match kind {
                0 => (),
                1 => ask(&mut c, &[b"PING"], b"+PONG\r\n"),
                2 => ask(&mut c, &[b"MONITOR"], b"+OK\r\n"),
                _ => {
                    ask(&mut c, &[b"MULTI"], b"+OK\r\n");
                    ask(&mut c, &[b"SET", b"uncommitted", b"1"], b"+QUEUED\r\n");
                }
            }
            drop(c);
            assert!(witness.closed.load(std::sync::atomic::Ordering::Acquire));
            assert_eq!(Arc::weak_count(&witness), 0);
            assert!(!runtime.waiters.clients.diagnostics.monitors.active());
            ask(&mut live, &[b"GET", b"uncommitted"], b"$-1\r\n");
        }
    }
}

#[test]
fn an_idle_handle_does_not_extend_the_runtime_borrow() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(&mut c, &[b"PING"], b"+PONG\r\n");
    drop(runtime);
    drop(store);
}

#[test]
fn borrowed_multi_reads_keep_key_order_duplicates_and_binary_values() {
    let db = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&db);
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut c = runtime.connect(version);
        ask(&mut c, &[b"SET", b"", b""], b"+OK\r\n");
        ask(&mut c, &[b"SET", b"\0k", b"\xff\0"], b"+OK\r\n");
        let nil: &[u8] = match version {
            RespVersion::Resp2 => b"$-1\r\n",
            RespVersion::Resp3 => b"_\r\n",
        };
        for count in [
            1,
            4,
            nazo_state::MAX_READ_KEYS,
            nazo_state::MAX_READ_KEYS + 1,
        ] {
            let mut args: Vec<&[u8]> = vec![b"mGeT"];
            let mut expected = format!("*{count}\r\n").into_bytes();
            for i in 0..count {
                let (key, reply): (&[u8], &[u8]) = match i % 3 {
                    0 => (b"\0k", b"$2\r\n\xff\0\r\n"),
                    1 => (b"missing", nil),
                    _ => (b"", b"$0\r\n\r\n"),
                };
                args.push(key);
                expected.extend_from_slice(reply);
            }
            ask(&mut c, &args, &expected);
            args[0] = b"EXISTS";
            let live = count - (count + 1) / 3;
            ask(&mut c, &args, format!(":{live}\r\n").as_bytes());
        }
    }
}

#[test]
fn argrep_repeated_regex_preserves_boolean_mode_and_validation() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[b"ARSET", b"a", b"0", b"Foo", b"bar", b"foo\0"],
        b":3\r\n",
    );
    for (mode, reply) in [
        (b"AND".as_slice(), b"*0\r\n".as_slice()),
        (b"OR", b"*2\r\n:0\r\n:1\r\n"),
    ] {
        ask(
            &mut c,
            &[
                b"ARGREP", b"a", b"-", b"+", b"RE", b"^foo$", b"EXACT", b"bar", b"RE", b"^foo$",
                mode, b"NOCASE",
            ],
            reply,
        );
    }
    let mut args: Vec<&[u8]> = vec![b"ARGREP", b"a", b"-", b"+"];
    for _ in 0..251 {
        args.extend([b"RE".as_slice(), b"["]);
    }
    ask(
        &mut c,
        &args,
        b"-ERR too many predicates, maximum is 250\r\n",
    );
    args.truncate(8);
    assert!(c.command(&args).unwrap().starts_with(b"-"));
}

#[cfg(feature = "json")]
#[test]
fn jsonpath_scalar_comparisons_preserve_types_and_missing_fields() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    let rows = br#"[{},{"v":null},{"v":"10"},{"v":10},{"v":2}]"#;
    ask(&mut c, &[b"JSON.SET", b"rows", b"$", rows], b"+OK\r\n");
    for (path, expected) in [
        (
            b"$[?(@.v == null)]".as_slice(),
            b"$12\r\n[{\"v\":null}]\r\n".as_slice(),
        ),
        (b"$[?(@.v == 10)].v", b"$4\r\n[10]\r\n"),
        (b"$[?(@.v < 10)].v", b"$3\r\n[2]\r\n"),
        (br#"$[?(@.v < "2")].v"#, b"$6\r\n[\"10\"]\r\n"),
    ] {
        ask(&mut c, &[b"JSON.GET", b"rows", path], expected);
    }
}

#[test]
fn acl_distinguishes_literal_prefix_and_escaped_star() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[
            b"ACL", b"SETUSER", b"reader", b"on", b"+get", b"~one", b"~two:*", br"~x:\*",
        ],
        b"+OK\r\n",
    );
    for key in [b"one".as_slice(), b"two:", b"two:\xff", b"x:*"] {
        ask(
            &mut c,
            &[b"ACL", b"DRYRUN", b"reader", b"GET", key],
            b"+OK\r\n",
        );
    }
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"GET", b"ones"],
        b"$55\r\nUser reader has no permissions to access the 'ones' key\r\n",
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"GET", b"x:1"],
        b"$54\r\nUser reader has no permissions to access the 'x:1' key\r\n",
    );
}

#[test]
fn acl_globs_follow_rule_updates_and_preserve_subscription_identity() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[
            b"ACL", b"SETUSER", b"reader", b"on", b"+@all", b"%R~d:*", b"&news:*",
        ],
        b"+OK\r\n",
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"GET", b"d:1"],
        b"+OK\r\n",
    );
    let denied = b"$54\r\nUser reader has no permissions to access the 'd:1' key\r\n";
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"SET", b"d:1", b"v"],
        denied,
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"SUBSCRIBE", b"news:x"],
        b"+OK\r\n",
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"PSUBSCRIBE", b"news:**"],
        b"$62\r\nUser reader has no permissions to access the 'news:**' channel\r\n",
    );
    ask(
        &mut c,
        &[
            b"ACL",
            b"SETUSER",
            b"reader",
            b"resetkeys",
            b"~x:*",
            b"resetchannels",
        ],
        b"+OK\r\n",
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"GET", b"d:1"],
        denied,
    );
    ask(
        &mut c,
        &[b"ACL", b"DRYRUN", b"reader", b"SUBSCRIBE", b"news:x"],
        b"$61\r\nUser reader has no permissions to access the 'news:x' channel\r\n",
    );
}

#[test]
fn argrep_glob_folds_ascii_only_and_honors_trailing_options() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    ask(
        &mut c,
        &[
            b"ARSET", b"a", b"0", b"Az*\xff", b"az*\xff", b"aA*\xff", b"az*\xfe",
        ],
        b":4\r\n",
    );
    let pattern = b"A[^A]\\*\xff";
    ask(
        &mut c,
        &[b"ARGREP", b"a", b"-", b"+", b"GLOB", pattern],
        b"*1\r\n:0\r\n",
    );
    ask(
        &mut c,
        &[
            b"ARGREP", b"a", b"-", b"+", b"GLOB", pattern, b"RE", b"^a", b"AND", b"NOCASE",
        ],
        b"*2\r\n:0\r\n:1\r\n",
    );
}
