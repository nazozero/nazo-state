use super::*;

fn ask(c: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(c.command(args).unwrap(), expected, "{args:?}");
}
fn transaction(c: &mut EmbeddedConnection<'_, '_>, commands: &[&[&[u8]]]) -> Vec<u8> {
    ask(c, &[b"MULTI"], b"+OK\r\n");
    for command in commands {
        ask(c, command, b"+QUEUED\r\n");
    }
    c.command(&[b"EXEC"]).unwrap()
}

#[cfg(feature = "lua")]
#[test]
fn script_management_in_exec_does_not_require_running_script_admission() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut c = runtime.connect(version);
        for command in [
            &[b"SCRIPT".as_slice(), b"HELP"][..],
            &[b"SCRIPT", b"DEBUG", b"NO"],
            &[b"SCRIPT", b"KILL"],
            &[b"SCRIPT", b"FLUSH", b"SYNC"],
            &[b"FUNCTION", b"HELP"],
        ] {
            let direct = c.command(command).unwrap();
            assert!(!direct.starts_with(b"-ERR unknown"));
            let mut expected = b"*1\r\n".to_vec();
            expected.extend(direct);
            assert_eq!(transaction(&mut c, &[command]), expected, "{command:?}");
        }
        let loaded = c.command(&[b"SCRIPT", b"LOAD", b"return 17"]).unwrap();
        assert!(loaded.starts_with(b"$40\r\n"));
        let digest = &loaded[5..45];
        ask(&mut c, &[b"SCRIPT", b"FLUSH"], b"+OK\r\n");
        let mut expected = b"*2\r\n".to_vec();
        expected.extend(&loaded);
        expected.extend(b"*1\r\n:1\r\n");
        assert_eq!(
            transaction(
                &mut c,
                &[
                    &[b"SCRIPT", b"LOAD", b"return 17"],
                    &[b"SCRIPT", b"EXISTS", digest],
                ]
            ),
            expected
        );
        ask(&mut c, &[b"EVALSHA", digest, b"0"], b":17\r\n");
    }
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
        let mut script: Vec<&[u8]> = vec![b"EVAL", b"return redis.call(unpack(ARGV))", b"0"];
        script.extend_from_slice(command);
        let reply = c.command(&script).unwrap();
        if cfg!(feature = "lua") {
            assert!(
                String::from_utf8_lossy(&reply).contains("Unknown Redis command"),
                "{reply:?}"
            );
        } else {
            assert!(
                reply.starts_with(b"-ERR unknown command 'EVAL'"),
                "{reply:?}"
            );
        }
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
    #[cfg(feature = "lua")]
    assert_eq!(
        transaction(
            &mut c,
            &[
                &[b"AUTH", b"default", b"unused"],
                &[
                    b"EVAL",
                    b"return redis.call('SET','outside-prefix','v')",
                    b"0"
                ],
                &[b"ACL", b"WHOAMI"]
            ]
        ),
        b"*3\r\n+OK\r\n+OK\r\n$7\r\ndefault\r\n"
    );
    #[cfg(not(feature = "lua"))]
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
        for scoped in [false, true] {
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
            if scoped && cfg!(feature = "lua") {
                ask(
                    &mut c,
                    &[b"CONFIG", b"SET", b"array-slice-size", b"256"],
                    b"+OK\r\n",
                );
                assert_eq!(
                    transaction(
                        &mut c,
                        &[
                            set,
                            &[
                                b"EVAL",
                                b"redis.call('ARSET',KEYS[1],700,'v'); return redis.call('ARINFO',KEYS[1])[14]",
                                b"1",
                                b"array",
                            ],
                        ]
                    ),
                    b"*2\r\n+OK\r\n:512\r\n"
                );
                ask(&mut c, &[b"DEL", b"array"], b":1\r\n");
            }
            ask(&mut c, &[b"DEL", b"bitmap"], b":1\r\n");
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
    const ERROR: &[u8] = b"-ERR atomic slot migration is not supported by Nazo-State\r\n";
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
            ask(&mut connection, command, ERROR);
        }
        ask(&mut connection, &[b"GET", b"counter"], b"$1\r\n1\r\n");
        let mut expected = b"*4\r\n:2\r\n".to_vec();
        expected.extend_from_slice(ERROR);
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
            let witness = Arc::clone(&c.session.record);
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
