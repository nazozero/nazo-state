//! Common parent/candidate oracle for completion eligibility.
//! No listeners or background performance workload are started by these tests.
use super::*;
use crate::embedded::{EmbeddedCommands, EmbeddedConnection};
use nazo_state::ByteStore;
use std::{sync::mpsc, thread, time::Duration};

fn configured(hub: &Arc<Hub>, id: i64, mode: u8) -> Arc<Record> {
    let record = Record::new(id);
    record.attach_tracking(hub);
    hub.configure(
        &record,
        Some(Client {
            record: Arc::downgrade(&record),
            mode,
            caching: true,
            ..Client::default()
        }),
    );
    record
}

// A failed observation is asserted only after releasing the real Hub mutex and
// joining the worker. The parent may block here, but cannot leak that thread or
// self-deadlock this test by retaining the guard during panic/unwind.
fn completes_while_locked(
    hub: &Arc<Hub>,
    record: &Arc<Record>,
    client_command: bool,
    in_multi: bool,
) -> bool {
    let record = Arc::clone(record);
    let guard = hub.state.lock().unwrap();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        ready_tx.send(()).unwrap();
        record.complete_tracking(client_command, in_multi);
        done_tx.send(()).unwrap();
    });
    let started = ready_rx.recv_timeout(Duration::from_secs(2));
    let completed = if started.is_ok() {
        done_rx.recv_timeout(Duration::from_secs(1))
    } else {
        Err(mpsc::RecvTimeoutError::Timeout)
    };
    drop(guard);
    let joined = worker.join();
    assert!(
        started.is_ok(),
        "completion worker was not scheduled: {started:?}"
    );
    assert!(
        joined.is_ok(),
        "completion worker panicked after mutex release"
    );
    completed.is_ok()
}

#[test]
fn completion_inactive_record_skips_another_clients_locked_hub() {
    for previously_tracking in [false, true] {
        let hub = Arc::new(Hub::default());
        let _other = configured(&hub, 1, 0);
        let record = if previously_tracking {
            let record = configured(&hub, 2, 1);
            // OFF may leave old key slots in the Hub. This flag still denotes
            // the connection's current registration, not global Hub activity.
            {
                let mut state = hub.state.lock().unwrap();
                state
                    .keys
                    .entry(Arc::from(b"old".as_slice()))
                    .or_default()
                    .clients
                    .insert(record.id);
            }
            record.forget_tracking();
            record
        } else {
            let record = Record::new(2);
            record.attach_tracking(&hub);
            record
        };
        assert!(!record.tracking.load(Ordering::Relaxed));
        assert!(hub.enabled.load(Ordering::Relaxed));
        let completed = completes_while_locked(&hub, &record, false, false);
        assert!(
            completed,
            "inactive record waited for another client's Hub mutex; previously_tracking={previously_tracking}"
        );
    }
}

#[test]
fn completion_inactive_hub_missing_and_expired_trackers_are_noops() {
    Record::new(1).complete_tracking(false, false);
    let record = Record::new(2);
    let hub = Arc::new(Hub::default());
    record.attach_tracking(&hub);
    assert!(completes_while_locked(&hub, &record, false, false));
    drop(hub);
    record.complete_tracking(false, false);
}

#[test]
fn completion_client_and_multi_contexts_preserve_the_choice_without_locking() {
    for (client_command, in_multi) in [(true, false), (false, true), (true, true)] {
        let hub = Arc::new(Hub::default());
        let record = configured(&hub, 1, 1);
        assert!(completes_while_locked(
            &hub,
            &record,
            client_command,
            in_multi
        ));
        assert!(hub.state.lock().unwrap().clients[&record.id].caching);
    }
}

#[test]
fn completion_eligible_record_uses_the_hub_lock_and_consumes_the_choice() {
    let hub = Arc::new(Hub::default());
    let record = configured(&hub, 1, 1);
    // Positive control: eligible completion still synchronizes with Hub state.
    assert!(!completes_while_locked(&hub, &record, false, false));
    assert!(!hub.state.lock().unwrap().clients[&record.id].caching);
}

#[test]
fn completion_closed_flag_does_not_replace_registration_eligibility() {
    for mode in [0, 1, 2] {
        let hub = Arc::new(Hub::default());
        let record = configured(&hub, 1, mode);
        record.closed.store(true, Ordering::Release);
        record.complete_tracking(false, false);
        assert!(!hub.state.lock().unwrap().clients[&record.id].caching);
        record.forget_tracking();
        assert!(!record.tracking.load(Ordering::Relaxed));
        assert!(!hub.state.lock().unwrap().clients.contains_key(&record.id));
    }
}

#[test]
fn completion_observes_only_published_atomic_configuration() {
    let store = ByteStore::new(2);
    let hub = Arc::new(Hub::default());
    // A queued transaction owns this preparation until its atomic history has
    // either published or been discarded. Keep the same lifetime here.
    let _prepared = hub.ensure(&store).unwrap();
    let record = Record::new(1);
    record.attach_tracking(&hub);
    let _scope = hub.enter(&record, true);
    let next = Client {
        record: Arc::downgrade(&record),
        mode: 1,
        caching: true,
        ..Client::default()
    };
    {
        let _atomic = atomic();
        hub.configure(&record, Some(next.clone()));
        assert!(!record.tracking.load(Ordering::Relaxed));
        assert!(hub.current_client(record.id).unwrap().caching);
        assert!(!hub.state.lock().unwrap().clients.contains_key(&record.id));
        // Dropping the atomic history models rejection before publication.
    }
    assert!(!record.tracking.load(Ordering::Relaxed));
    assert!(hub.current_client(record.id).is_none());
    {
        let _atomic = atomic();
        hub.configure(&record, Some(next));
        published();
        assert!(record.tracking.load(Ordering::Relaxed));
        record.complete_tracking(false, false);
        assert!(!hub.current_client(record.id).unwrap().caching);
    }
    let mut rearmed = hub.current_client(record.id).unwrap();
    rearmed.caching = true;
    hub.configure(&record, Some(rearmed));
    {
        let _atomic = atomic();
        hub.configure(&record, None);
        assert!(record.tracking.load(Ordering::Relaxed));
        assert!(hub.current_client(record.id).is_none());
        // Rejected OFF keeps the earlier registration and its pending choice.
    }
    assert!(hub.current_client(record.id).unwrap().caching);
    record.complete_tracking(false, false);
    assert!(!hub.current_client(record.id).unwrap().caching);
    {
        let _atomic = atomic();
        hub.configure(&record, None);
        assert!(record.tracking.load(Ordering::Relaxed));
        published();
        assert!(!record.tracking.load(Ordering::Relaxed));
        record.complete_tracking(false, false);
        assert!(hub.current_client(record.id).is_none());
    }
}

fn ask(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]]) -> Vec<u8> {
    client
        .command(args)
        .unwrap_or_else(|error| panic!("{args:?}: {error}"))
}

fn ok(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]]) {
    assert_eq!(ask(client, args), resp::OK, "{args:?}");
}

fn choice(client: &mut EmbeddedConnection<'_, '_>, flag: &[u8], expected: bool) {
    // CLIENT TRACKINGINFO preserves the latch; a PING barrier would consume it
    // and could hide a missing reset in the immediately preceding command.
    let info = ask(client, &[b"CLIENT", b"TRACKINGINFO"]);
    assert_eq!(
        info.windows(flag.len()).any(|part| part == flag),
        expected,
        "flag={flag:?}, info={info:?}"
    );
}

fn modes() -> [(&'static [u8], &'static [u8], &'static [u8]); 2] {
    [
        (b"OPTIN", b"YES", b"caching-yes"),
        (b"OPTOUT", b"NO", b"caching-no"),
    ]
}

fn invalidation(key: &[u8]) -> Vec<u8> {
    let mut output = b">2\r\n$10\r\ninvalidate\r\n*1\r\n".to_vec();
    resp::bulk(&mut output, Some(key));
    output
}

fn write_and_check(
    writer: &mut EmbeddedConnection<'_, '_>,
    reader: &mut EmbeddedConnection<'_, '_>,
    key: &[u8],
    registered: bool,
) {
    ok(writer, &[b"SET", key, b"changed"]);
    let expected = if registered {
        invalidation(key)
    } else {
        Vec::new()
    };
    assert_eq!(reader.drain_pushes().unwrap(), expected, "key={key:?}");
}

fn queue(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]]) {
    assert_eq!(ask(client, args), b"+QUEUED\r\n", "{args:?}");
}

#[test]
fn completion_client_commands_and_client_errors_preserve_one_shot_choice() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for (mode, setting, flag) in modes() {
            let store = ByteStore::new(2);
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(version);
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            assert!(ask(&mut reader, &[b"CLIENT", b"ID"]).starts_with(b":"));
            choice(&mut reader, flag, true);
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            choice(&mut reader, flag, true);
            let wrong: &[u8] = if setting == b"YES" { b"NO" } else { b"YES" };
            let errors: &[&[&[u8]]] = &[
                &[b"CLIENT", b"CACHING", wrong],
                &[b"CLIENT", b"CACHING", b"invalid"],
                &[b"CLIENT", b"CACHING"],
                &[b"CLIENT", b"TRACKING", b"ON", b"invalid"],
                &[b"CLIENT", b"no-such-subcommand"],
            ];
            for args in errors {
                assert!(ask(&mut reader, args).starts_with(b"-"), "{args:?}");
                choice(&mut reader, flag, true);
            }
        }
    }
}

#[test]
fn completion_ordinary_commands_and_errors_consume_one_shot_choice() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for (mode, setting, flag) in modes() {
            let store = ByteStore::new(2);
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(version);
            let mut writer = runtime.connect(RespVersion::Resp2);
            assert_eq!(ask(&mut writer, &[b"LPUSH", b"list", b"item"]), b":1\r\n");
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            let cases: &[(&[&[u8]], &[u8])] = &[
                (&[b"PING"], b"+PONG\r\n"),
                (&[b"GET"], b"-ERR"),
                (&[b"GET", b"list"], b"-WRONGTYPE"),
                (&[b"no-such-command"], b"-ERR"),
            ];
            for (args, prefix) in cases {
                ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
                let reply = ask(&mut reader, args);
                assert!(reply.starts_with(prefix), "{args:?}: {reply:?}");
                choice(&mut reader, flag, false);
            }
        }
    }
}

#[test]
fn completion_consecutive_reads_have_exactly_one_choice_override() {
    for (mode, setting, flag) in modes() {
        let store = ByteStore::new(2);
        let runtime = EmbeddedCommands::memory(&store);
        let mut reader = runtime.connect(RespVersion::Resp3);
        let mut writer = runtime.connect(RespVersion::Resp2);
        ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
        ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
        assert_eq!(ask(&mut reader, &[b"GET", b"first"]), b"_\r\n");
        assert_eq!(ask(&mut reader, &[b"GET", b"second"]), b"_\r\n");
        choice(&mut reader, flag, false);
        let optin = mode == b"OPTIN";
        write_and_check(&mut writer, &mut reader, b"first", optin);
        write_and_check(&mut writer, &mut reader, b"second", !optin);
    }
}

#[test]
fn completion_exec_applies_choice_to_all_children_and_consumes_it_once() {
    for scoped in [false, true] {
        for (mode, setting, flag) in modes() {
            let store = ByteStore::new(2);
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(RespVersion::Resp3);
            let mut writer = runtime.connect(RespVersion::Resp2);
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            ok(&mut reader, &[b"MULTI"]);
            queue(&mut reader, &[b"GET", b"exec-first"]);
            queue(&mut reader, &[b"GET", b"exec-second"]);
            if scoped {
                queue(&mut reader, &[b"CLIENT", b"TRACKINGINFO"]);
            }
            let reply = ask(&mut reader, &[b"EXEC"]);
            if scoped {
                assert!(reply.starts_with(b"*3\r\n_\r\n_\r\n"));
                assert!(reply.windows(flag.len()).any(|part| part == flag));
            } else {
                assert_eq!(reply, b"*2\r\n_\r\n_\r\n");
            }
            choice(&mut reader, flag, false);
            assert_eq!(ask(&mut reader, &[b"GET", b"after-exec"]), b"_\r\n");
            let optin = mode == b"OPTIN";
            write_and_check(&mut writer, &mut reader, b"exec-first", optin);
            write_and_check(&mut writer, &mut reader, b"exec-second", optin);
            write_and_check(&mut writer, &mut reader, b"after-exec", !optin);
        }
    }
}

#[test]
fn completion_exec_publishes_staged_on_off_and_mode_changes_before_finishing() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut writer = runtime.connect(RespVersion::Resp2);
    // First enable happens inside EXEC, not in a prior ordinary command.
    ok(&mut reader, &[b"MULTI"]);
    queue(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", b"OPTIN"]);
    queue(&mut reader, &[b"CLIENT", b"CACHING", b"YES"]);
    queue(&mut reader, &[b"GET", b"new-registration"]);
    assert_eq!(ask(&mut reader, &[b"EXEC"]), b"*3\r\n+OK\r\n+OK\r\n_\r\n");
    choice(&mut reader, b"caching-yes", false);
    write_and_check(&mut writer, &mut reader, b"new-registration", true);

    ok(&mut reader, &[b"MULTI"]);
    queue(&mut reader, &[b"CLIENT", b"TRACKING", b"OFF"]);
    queue(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", b"OPTOUT"]);
    queue(&mut reader, &[b"CLIENT", b"CACHING", b"NO"]);
    queue(&mut reader, &[b"GET", b"suppressed"]);
    assert_eq!(
        ask(&mut reader, &[b"EXEC"]),
        b"*4\r\n+OK\r\n+OK\r\n+OK\r\n_\r\n"
    );
    choice(&mut reader, b"caching-no", false);
    assert_eq!(ask(&mut reader, &[b"GET", b"restored"]), b"_\r\n");
    write_and_check(&mut writer, &mut reader, b"suppressed", false);
    write_and_check(&mut writer, &mut reader, b"restored", true);

    // A final CLIENT child does not turn the outer EXEC into client_command.
    ok(&mut reader, &[b"MULTI"]);
    queue(&mut reader, &[b"CLIENT", b"CACHING", b"NO"]);
    assert_eq!(ask(&mut reader, &[b"EXEC"]), b"*1\r\n+OK\r\n");
    choice(&mut reader, b"caching-no", false);
    ok(&mut reader, &[b"MULTI"]);
    queue(&mut reader, &[b"CLIENT", b"TRACKING", b"OFF"]);
    assert_eq!(ask(&mut reader, &[b"EXEC"]), b"*1\r\n+OK\r\n");
    assert_eq!(ask(&mut reader, &[b"CLIENT", b"GETREDIR"]), b":-1\r\n");
}

#[test]
fn completion_watch_abort_poisoned_exec_and_discard_consume_prior_choice() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for (mode, setting, flag) in modes() {
            let store = ByteStore::new(2);
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(version);
            let mut writer = runtime.connect(RespVersion::Resp2);
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            // WATCH itself consumes a prior latch, so arm only after WATCH.
            ok(&mut reader, &[b"WATCH", b"conflict"]);
            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            ok(&mut reader, &[b"MULTI"]);
            queue(&mut reader, &[b"GET", b"aborted"]);
            ok(&mut writer, &[b"SET", b"conflict", b"changed"]);
            let null: &[u8] = if version == RespVersion::Resp2 {
                b"*-1\r\n"
            } else {
                b"_\r\n"
            };
            assert_eq!(ask(&mut reader, &[b"EXEC"]), null);
            choice(&mut reader, flag, false);

            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            ok(&mut reader, &[b"MULTI"]);
            assert!(ask(&mut reader, &[b"GET"]).starts_with(b"-ERR"));
            assert!(ask(&mut reader, &[b"EXEC"]).starts_with(b"-EXECABORT"));
            choice(&mut reader, flag, false);

            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            ok(&mut reader, &[b"MULTI"]);
            queue(&mut reader, &[b"GET", b"discarded"]);
            ok(&mut reader, &[b"DISCARD"]);
            choice(&mut reader, flag, false);
        }
    }
}

#[cfg(feature = "lua")]
#[test]
fn completion_script_consumes_choice_after_nested_reads_before_next_command() {
    let store = ByteStore::new(2);
    let runtime = EmbeddedCommands::memory(&store);
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut writer = runtime.connect(RespVersion::Resp2);
    ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", b"OPTIN"]);
    ok(&mut reader, &[b"CLIENT", b"CACHING", b"YES"]);
    assert_eq!(
        ask(
            &mut reader,
            &[
                b"EVAL_RO",
                b"return redis.call('GET', KEYS[1])",
                b"1",
                b"script-key"
            ]
        ),
        b"_\r\n"
    );
    assert_eq!(ask(&mut reader, &[b"GET", b"after-script"]), b"_\r\n");
    choice(&mut reader, b"caching-yes", false);
    write_and_check(&mut writer, &mut reader, b"script-key", true);
    write_and_check(&mut writer, &mut reader, b"after-script", false);
}

#[test]
fn completion_reset_and_connection_close_remove_tracking_state() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for (mode, setting, flag) in modes() {
            let store = ByteStore::new(2);
            let runtime = EmbeddedCommands::memory(&store);
            let mut reader = runtime.connect(version);
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", mode]);
            ok(&mut reader, &[b"CLIENT", b"CACHING", setting]);
            ok(&mut reader, &[b"MULTI"]);
            queue(&mut reader, &[b"GET", b"discarded-by-reset"]);
            assert_eq!(ask(&mut reader, &[b"RESET"]), b"+RESET\r\n");
            assert_eq!(ask(&mut reader, &[b"CLIENT", b"GETREDIR"]), b":-1\r\n");
            choice(&mut reader, flag, false);
            // Re-enabling the opposite mode proves RESET removed prior config.
            let (next_mode, next_setting): (&[u8], &[u8]) = if mode == b"OPTIN" {
                (b"OPTOUT", b"NO")
            } else {
                (b"OPTIN", b"YES")
            };
            ok(&mut reader, &[b"CLIENT", b"TRACKING", b"ON", next_mode]);
            ok(&mut reader, &[b"CLIENT", b"CACHING", next_setting]);
            ok(&mut reader, &[b"MULTI"]);
            queue(&mut reader, &[b"GET", b"discarded-by-quit"]);
            ok(&mut reader, &[b"QUIT"]);
            assert_eq!(
                reader.command(&[b"PING"]).unwrap_err().kind(),
                io::ErrorKind::NotConnected
            );
            drop(reader);
        }
    }
}
