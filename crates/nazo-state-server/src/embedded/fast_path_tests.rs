use super::*;
use std::time::{Duration, Instant};

fn ask(c: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]]) -> String {
    String::from_utf8(c.command(args).unwrap()).unwrap()
}

fn wait_for_tsc_calibration() {
    let _ = crate::diagnostics::clock::ready();
    std::thread::sleep(Duration::from_millis(4));
    let _ = crate::diagnostics::clock::ready();
}

#[test]
fn fast_path_preserves_commandstats_histogram_slowlog_hotkeys_and_reset() {
    wait_for_tsc_calibration();
    let store = ByteStore::new(16);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);
    let mut reader = runtime.connect(RespVersion::Resp2);

    // Exercise >4 distinct fast commands (hits inline slots AND overflow map).
    for _ in 0..50 {
        assert_eq!(c.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
        assert_eq!(c.command(&[b"SET", b"k1", b"val"]).unwrap(), b"+OK\r\n");
        assert_eq!(c.command(&[b"GET", b"k1"]).unwrap(), b"$3\r\nval\r\n");
        assert_eq!(c.command(&[b"EXISTS", b"k1"]).unwrap(), b":1\r\n");
        assert_eq!(c.command(&[b"STRLEN", b"k1"]).unwrap(), b":3\r\n");
        assert_eq!(c.command(&[b"ECHO", b"hi"]).unwrap(), b"$2\r\nhi\r\n");
        assert_eq!(c.command(&[b"INCR", b"ctr"]).unwrap(), b":1\r\n");
        assert_eq!(c.command(&[b"DECR", b"ctr"]).unwrap(), b":0\r\n");
        assert_eq!(c.command(&[b"EXPIRE", b"k1", b"60"]).unwrap(), b":1\r\n");
        assert!(ask(&mut c, &[b"TTL", b"k1"]).starts_with(':'));
        assert_eq!(c.command(&[b"PERSIST", b"k1"]).unwrap(), b":1\r\n");
        assert_eq!(
            c.command(&[b"MGET", b"k1", b"missing"]).unwrap(),
            b"*2\r\n$3\r\nval\r\n$-1\r\n"
        );
        assert_eq!(c.command(&[b"GETDEL", b"k1"]).unwrap(), b"$3\r\nval\r\n");
        assert_eq!(c.command(&[b"DEL", b"ctr"]).unwrap(), b":1\r\n");
    }

    // Arity error -> rejected_calls, NOT calls.
    assert!(ask(&mut c, &[b"GET"]).starts_with("-ERR wrong number of arguments"));
    // WRONGTYPE error -> failed_calls AND calls.
    assert_eq!(c.command(&[b"LPUSH", b"listk", b"a"]).unwrap(), b":1\r\n");
    assert!(ask(&mut c, &[b"GET", b"listk"]).starts_with("-WRONGTYPE"));

    let stats = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    for cmd in [
        "ping", "set", "exists", "strlen", "echo", "incr", "decr", "expire", "ttl", "persist",
        "mget", "getdel", "del",
    ] {
        assert!(
            stats.contains(&format!("cmdstat_{cmd}:calls=50,")),
            "missing {cmd} in {stats}"
        );
    }
    assert!(
        stats.contains("cmdstat_get:calls=51,")
            && stats.contains("rejected_calls=1,failed_calls=1"),
        "unexpected get stats: {stats}"
    );
    let errstats = ask(&mut reader, &[b"INFO", b"ERRORSTATS"]);
    assert!(
        errstats.contains("errorstat_WRONGTYPE:count=1"),
        "{errstats}"
    );

    // Slowlog threshold = 0 must log fast-path commands.
    assert_eq!(ask(&mut reader, &[b"SLOWLOG", b"RESET"]), "+OK\r\n");
    assert_eq!(
        ask(
            &mut reader,
            &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"0"]
        ),
        "+OK\r\n"
    );
    assert_eq!(c.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    let slow_entries = ask(&mut reader, &[b"SLOWLOG", b"GET", b"10"]);
    assert!(slow_entries.contains("PING"), "{slow_entries}");
    assert_eq!(
        ask(
            &mut reader,
            &[b"CONFIG", b"SET", b"slowlog-log-slower-than", b"10000"]
        ),
        "+OK\r\n"
    );

    // Hotkeys must observe fast-path commands.
    assert_eq!(
        ask(
            &mut reader,
            &[b"HOTKEYS", b"START", b"METRICS", b"1", b"NET"]
        ),
        "+OK\r\n"
    );
    assert_eq!(c.command(&[b"SET", b"hotk", b"v"]).unwrap(), b"+OK\r\n");
    let hot = ask(&mut reader, &[b"HOTKEYS", b"GET"]);
    assert!(hot.contains("hotk"), "{hot}");
    assert_eq!(ask(&mut reader, &[b"HOTKEYS", b"STOP"]), "+OK\r\n");
    assert_eq!(ask(&mut reader, &[b"HOTKEYS", b"RESET"]), "+OK\r\n");

    // Reset must clear both active and retired connections.
    drop(c);
    assert_eq!(ask(&mut reader, &[b"CONFIG", b"RESETSTAT"]), "+OK\r\n");
    let after_reset = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    assert!(!after_reset.contains("cmdstat_ping:"), "{after_reset}");
    assert!(!after_reset.contains("cmdstat_get:"), "{after_reset}");
    let mut c2 = runtime.connect(RespVersion::Resp2);
    assert_eq!(c2.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    let fresh = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    assert!(fresh.contains("cmdstat_ping:calls=1,"), "{fresh}");
}

#[test]
fn fast_path_disengages_on_modes_and_preserves_client_list_and_resp3() {
    wait_for_tsc_calibration();
    let store = ByteStore::new(16);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp3);
    let mut ctl = runtime.connect(RespVersion::Resp2);

    // RESP3 nil replies on fast path.
    assert_eq!(c.command(&[b"GET", b"absent"]).unwrap(), b"_\r\n");
    assert_eq!(c.command(&[b"GETDEL", b"absent"]).unwrap(), b"_\r\n");
    assert_eq!(
        c.command(&[b"MGET", b"absent1", b"absent2"]).unwrap(),
        b"*2\r\n_\r\n_\r\n"
    );
    assert_eq!(c.command(&[b"SET", b"k", b"v"]).unwrap(), b"+OK\r\n");
    assert_eq!(c.command(&[b"SET", b"k", b"v2", b"NX"]).unwrap(), b"_\r\n");

    // CLIENT LIST cmd= across fast -> slow -> fast transitions.
    assert_eq!(c.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
    assert!(ask(&mut ctl, &[b"CLIENT", b"LIST"]).contains(" cmd=get "));
    let _ = c.command(&[b"INFO", b"SERVER"]).unwrap();
    assert!(ask(&mut ctl, &[b"CLIENT", b"LIST"]).contains(" cmd=info "));
    assert_eq!(c.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
    assert!(ask(&mut ctl, &[b"CLIENT", b"LIST"]).contains(" cmd=get "));

    // CLIENT REPLY OFF / SKIP / ON.
    assert_eq!(c.command(&[b"CLIENT", b"REPLY", b"OFF"]).unwrap(), b"");
    assert_eq!(c.command(&[b"PING"]).unwrap(), b"");
    assert_eq!(
        c.command(&[b"CLIENT", b"REPLY", b"ON"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(c.command(&[b"CLIENT", b"REPLY", b"SKIP"]).unwrap(), b"");
    assert_eq!(c.command(&[b"PING"]).unwrap(), b"");
    assert_eq!(c.command(&[b"PING"]).unwrap(), b"+PONG\r\n");

    // ACL restriction immediately blocks fast-path commands.
    assert_eq!(
        ctl.command(&[b"ACL", b"SETUSER", b"default", b"-get"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert!(ask(&mut c, &[b"GET", b"k"]).starts_with("-NOPERM"));
    assert_eq!(
        ctl.command(&[b"ACL", b"SETUSER", b"default", b"+get"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(c.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");

    // MONITOR observes fast-path commands.
    let mut mon = runtime.connect(RespVersion::Resp2);
    assert_eq!(mon.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
    assert_eq!(c.command(&[b"SET", b"mk", b"mv"]).unwrap(), b"+OK\r\n");
    let pushed = String::from_utf8(mon.drain_pushes().unwrap()).unwrap();
    assert!(pushed.contains("\"SET\" \"mk\" \"mv\""), "{pushed}");
    assert_eq!(mon.command(&[b"RESET"]).unwrap(), b"+RESET\r\n");

    // Concurrent CLIENT PAUSE + UNPAUSE with active fast-path worker (exercises membarrier).
    let runtime_ref = &runtime;
    std::thread::scope(|scope| {
        let paused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let p2 = std::sync::Arc::clone(&paused);
        let s2 = std::sync::Arc::clone(&stop);
        let worker = scope.spawn(move || {
            let mut w = runtime_ref.connect(RespVersion::Resp2);
            let mut i = 0_u64;
            while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                assert_eq!(w.command(&[b"SET", b"pk", b"v"]).unwrap(), b"+OK\r\n");
                i += 1;
                if i == 20 {
                    p2.store(true, std::sync::atomic::Ordering::Release);
                }
            }
            i
        });
        while !paused.load(std::sync::atomic::Ordering::Acquire) {
            std::thread::yield_now();
        }
        let t0 = Instant::now();
        assert_eq!(
            ctl.command(&[b"CLIENT", b"PAUSE", b"200", b"WRITE"])
                .unwrap(),
            b"+OK\r\n"
        );
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(ctl.command(&[b"CLIENT", b"UNPAUSE"]).unwrap(), b"+OK\r\n");
        stop.store(true, std::sync::atomic::Ordering::Release);
        let completed = worker.join().unwrap();
        assert!(completed >= 20 && t0.elapsed() < Duration::from_secs(5));
    });
}

#[test]
fn fast_path_case_insensitive_and_all_core_commands() {
    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp2);

    assert_eq!(c.command(&[b"ping"]).unwrap(), b"+PONG\r\n");
    assert_eq!(c.command(&[b"PiNg"]).unwrap(), b"+PONG\r\n");
    assert_eq!(c.command(&[b"echo", b"hi"]).unwrap(), b"$2\r\nhi\r\n");
    assert_eq!(c.command(&[b"set", b"a", b"1"]).unwrap(), b"+OK\r\n");
    assert_eq!(c.command(&[b"Get", b"a"]).unwrap(), b"$1\r\n1\r\n");
    assert_eq!(c.command(&[b"strlen", b"a"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"exists", b"a"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"incr", b"a"]).unwrap(), b":2\r\n");
    assert_eq!(c.command(&[b"decr", b"a"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"incrby", b"a", b"4"]).unwrap(), b":5\r\n");
    assert_eq!(c.command(&[b"decrby", b"a", b"2"]).unwrap(), b":3\r\n");
    assert_eq!(c.command(&[b"expire", b"a", b"60"]).unwrap(), b":1\r\n");
    assert!(ask(&mut c, &[b"ttl", b"a"]).starts_with(':'));
    assert!(ask(&mut c, &[b"pttl", b"a"]).starts_with(':'));
    assert_eq!(c.command(&[b"persist", b"a"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"pexpire", b"a", b"60000"]).unwrap(), b":1\r\n");
    assert_eq!(
        c.command(&[b"getex", b"a", b"persist"]).unwrap(),
        b"$1\r\n3\r\n"
    );
    assert_eq!(
        c.command(&[b"setex", b"b", b"60", b"v"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[b"psetex", b"c", b"60000", b"w"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[b"mset", b"d", b"1", b"e", b"2"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        c.command(&[b"mget", b"d", b"e"]).unwrap(),
        b"*2\r\n$1\r\n1\r\n$1\r\n2\r\n"
    );
    assert_eq!(c.command(&[b"getdel", b"d"]).unwrap(), b"$1\r\n1\r\n");
    assert_eq!(c.command(&[b"del", b"e"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"unlink", b"b"]).unwrap(), b":1\r\n");

    let stats = ask(&mut c, &[b"INFO", b"COMMANDSTATS"]);
    assert!(stats.contains("cmdstat_ping:calls=2,"), "{stats}");
    assert!(stats.contains("cmdstat_get:calls=1,"), "{stats}");
    assert!(stats.contains("cmdstat_set:calls=1,"), "{stats}");
    assert!(stats.contains("cmdstat_mget:calls=1,"), "{stats}");
    assert!(stats.contains("cmdstat_getdel:calls=1,"), "{stats}");
    assert!(stats.contains("cmdstat_unlink:calls=1,"), "{stats}");
}

#[test]
fn idle_connections_stay_lazy_and_thread_exit_retires_stats() {
    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut idle = Vec::with_capacity(128);
    for _ in 0..128 {
        idle.push(runtime.connect(RespVersion::Resp2));
    }
    let mut reader = runtime.connect(RespVersion::Resp2);
    let before = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    assert!(!before.contains("cmdstat_get:"), "{before}");
    drop(idle);

    let runtime_ref = &runtime;
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                let mut w = runtime_ref.connect(RespVersion::Resp2);
                assert_eq!(w.command(&[b"SET", b"k", b"v"]).unwrap(), b"+OK\r\n");
                assert_eq!(w.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
                assert_eq!(w.command(&[b"EXISTS", b"k"]).unwrap(), b":1\r\n");
                assert_eq!(w.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
                assert_eq!(w.command(&[b"STRLEN", b"k"]).unwrap(), b":1\r\n");
                assert_eq!(w.command(&[b"DEL", b"k"]).unwrap(), b":1\r\n");
            })
            .join()
            .unwrap();
    });

    let after = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    assert!(after.contains("cmdstat_set:calls=1,"), "{after}");
    assert!(after.contains("cmdstat_get:calls=1,"), "{after}");
    assert!(after.contains("cmdstat_exists:calls=1,"), "{after}");
    assert!(after.contains("cmdstat_ping:calls=1,"), "{after}");
    assert!(after.contains("cmdstat_strlen:calls=1,"), "{after}");
    assert!(after.contains("cmdstat_del:calls=1,"), "{after}");

    assert_eq!(
        reader.command(&[b"CONFIG", b"RESETSTAT"]).unwrap(),
        b"+OK\r\n"
    );
    let reset = ask(&mut reader, &[b"INFO", b"COMMANDSTATS"]);
    assert!(!reset.contains("cmdstat_get:"), "{reset}");
}

// Signal before scope joins its workers, including when a controller assertion fails.
// Paused commands can still leave via the finite CLIENT PAUSE deadline.
struct StopOnExit<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for StopOnExit<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

fn wait_for_progress(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "pause test worker made no progress"
        );
        std::thread::yield_now();
    }
}

#[test]
fn pause_write_and_all_linearizability_under_fast_path_contention() {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut ctl = runtime.connect(RespVersion::Resp2);
    assert_eq!(ctl.command(&[b"SET", b"k", b"v"]).unwrap(), b"+OK\r\n");

    let stop = AtomicBool::new(false);
    let completed = [const { AtomicU64::new(0) }; 4];
    let records = [const { OnceLock::new() }; 4];
    std::thread::scope(|scope| {
        let _stop = StopOnExit(&stop);
        for (t, (counter, record)) in completed.iter().zip(&records).enumerate() {
            let rt = &runtime;
            let stop = &stop;
            scope.spawn(move || {
                let mut w = rt.connect(RespVersion::Resp2);
                record.get_or_init(|| w.client.session.record.clone());
                let key = format!("pk:{t}");
                let mut i = 0_u64;
                while !stop.load(Ordering::Acquire) {
                    if t < 2 {
                        assert_eq!(
                            w.command(&[b"SET", key.as_bytes(), &i.to_le_bytes()])
                                .unwrap(),
                            b"+OK\r\n"
                        );
                    } else {
                        assert_eq!(w.command(&[b"GET", b"k"]).unwrap(), b"$1\r\nv\r\n");
                    }
                    i += 1;
                    counter.store(i, Ordering::Release);
                }
            });
        }

        let counts = || completed.each_ref().map(|n| n.load(Ordering::Acquire));
        let values = || [store.get_owned(b"pk:0"), store.get_owned(b"pk:1")];
        wait_for_progress(|| counts().iter().all(|&n| n >= 20));
        for round in 0..12 {
            let all = round % 2 != 0;
            let mode: &[u8] = if all { b"ALL" } else { b"WRITE" };
            assert_eq!(
                ctl.command(&[b"CLIENT", b"PAUSE", b"2000", mode]).unwrap(),
                b"+OK\r\n"
            );
            // Check actual mutations from PAUSE acknowledgement onward. A worker
            // can be descheduled between returning from command and reporting it.
            let frozen = values();
            let start = counts();
            let blocked = if all { 4 } else { 2 };
            let waiting = || {
                records[..blocked]
                    .iter()
                    .all(|record| record.get().unwrap().waiting.load(Ordering::Acquire))
            };
            wait_for_progress(|| {
                waiting() && (all || (counts()[2] > start[2] + 1 && counts()[3] > start[3] + 1))
            });
            let parked = counts();
            // At most one pre-pause reply per worker can still be unreported.
            for i in 0..blocked {
                assert!(parked[i] <= start[i] + 1, "command admitted during pause");
            }
            std::thread::sleep(Duration::from_millis(8));
            assert_eq!(values(), frozen, "mutation during CLIENT PAUSE {round}");
            assert_eq!(&counts()[..blocked], &parked[..blocked]);
            assert!(waiting());
            assert_eq!(ctl.command(&[b"CLIENT", b"UNPAUSE"]).unwrap(), b"+OK\r\n");
            wait_for_progress(|| counts().iter().zip(parked).all(|(&n, old)| n > old));
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
fn membarrier_expedited_failure_downgrades_safely() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    // The downgrade is process-wide. Exercise it in a fresh process so other
    // tests cannot consume the injection or inherit a degraded configuration.
    const CHILD: &str = "NAZO_TEST_PRIVATE_BARRIER_FAILURE";
    if std::env::var_os(CHILD).is_none() {
        let name = std::thread::current().name().unwrap().to_owned();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
        return;
    }

    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut ctl = runtime.connect(RespVersion::Resp2);

    if !crate::client::pause::membarrier_enabled() {
        eprintln!("private membarrier unavailable; only strong admission is applicable");
        return;
    }
    let stop = AtomicBool::new(false);
    let writes = AtomicU64::new(0);
    let record = std::sync::OnceLock::new();
    std::thread::scope(|scope| {
        let rt = &runtime;
        let _stop = StopOnExit(&stop);
        let stop_ref = &stop;
        let writes_ref = &writes;
        let slot = &record;
        let worker = scope.spawn(move || {
            let mut w = rt.connect(RespVersion::Resp2);
            slot.get_or_init(|| w.client.session.record.clone());
            while !stop_ref.load(Ordering::Acquire) {
                assert_eq!(w.command(&[b"SET", b"mk", b"v"]).unwrap(), b"+OK\r\n");
                writes_ref.fetch_add(1, Ordering::Release);
            }
        });
        wait_for_progress(|| writes.load(Ordering::Acquire) >= 10);
        crate::client::pause::FORCE_EXPEDITED_FAILURE_FOR_TEST.store(true, Ordering::SeqCst);
        assert_eq!(
            ctl.command(&[b"CLIENT", b"PAUSE", b"2000", b"WRITE"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert!(!crate::client::pause::FORCE_EXPEDITED_FAILURE_FOR_TEST.load(Ordering::SeqCst));
        crate::client::pause::init_membarrier();
        assert!(
            !crate::client::pause::membarrier_enabled(),
            "runtime expedited failure must permanently downgrade membarrier mode"
        );
        wait_for_progress(|| record.get().unwrap().waiting.load(Ordering::Acquire));
        let w0 = writes.load(Ordering::Acquire);
        std::thread::sleep(Duration::from_millis(8));
        let w1 = writes.load(Ordering::Acquire);
        assert_eq!(
            w0, w1,
            "write completed during downgraded CLIENT PAUSE WRITE"
        );
        assert_eq!(ctl.command(&[b"CLIENT", b"UNPAUSE"]).unwrap(), b"+OK\r\n");
        stop.store(true, Ordering::Release);
        worker.join().unwrap();
    });
}

#[test]
fn unified_inline_feature_isolation_preserves_acl_oom_tracking_and_monitor() {
    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut admin = runtime.connect(RespVersion::Resp2);
    let mut reader = runtime.connect(RespVersion::Resp3);
    let mut tracker = runtime.connect(RespVersion::Resp3);
    let mut monitor = runtime.connect(RespVersion::Resp2);

    // 1. ACL isolation: restricted user alice vs unrestricted default user.
    assert_eq!(
        admin
            .command(&[
                b"ACL", b"SETUSER", b"alice", b"on", b">secret", b"+get", b"+ping", b"~a:*"
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(admin.command(&[b"SET", b"a:1", b"ok"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        admin.command(&[b"SET", b"b:1", b"secret"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        reader.command(&[b"AUTH", b"alice", b"secret"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(reader.command(&[b"GET", b"a:1"]).unwrap(), b"$2\r\nok\r\n");
    assert_eq!(reader.command(&[b"GET", b"a:missing"]).unwrap(), b"_\r\n");
    let denied_key = String::from_utf8(reader.command(&[b"GET", b"b:1"]).unwrap()).unwrap();
    assert!(denied_key.starts_with("-NOPERM"), "{denied_key}");
    let denied_cmd =
        String::from_utf8(reader.command(&[b"SET", b"a:1", b"nope"]).unwrap()).unwrap();
    assert!(denied_cmd.starts_with("-NOPERM"), "{denied_cmd}");
    // Unrestricted default user still executes freely on unified path.
    assert_eq!(
        admin.command(&[b"GET", b"b:1"]).unwrap(),
        b"$6\r\nsecret\r\n"
    );

    // 2. TRACKING isolation: tracker tracks a:1, admin modifies it -> tracker gets push.
    assert_eq!(
        tracker.command(&[b"CLIENT", b"TRACKING", b"ON"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(tracker.command(&[b"GET", b"a:1"]).unwrap(), b"$2\r\nok\r\n");
    assert_eq!(admin.command(&[b"SET", b"a:1", b"v2"]).unwrap(), b"+OK\r\n");
    let push = String::from_utf8(tracker.drain_pushes().unwrap()).unwrap();
    assert!(
        push.contains("invalidate") && push.contains("a:1"),
        "{push}"
    );

    // 3. MONITOR isolation: receives admitted fast-path commands, skips ACL-rejected ones.
    assert_eq!(monitor.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
    assert_eq!(admin.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert_eq!(admin.command(&[b"GET", b"a:1"]).unwrap(), b"$2\r\nv2\r\n");
    let _ = reader.command(&[b"SET", b"a:1", b"denied"]).unwrap();
    let mon = String::from_utf8(monitor.drain_pushes().unwrap()).unwrap();
    assert!(mon.contains("\"PING\""), "{mon}");
    assert!(mon.contains("\"GET\" \"a:1\""), "{mon}");
    assert!(!mon.contains("denied"), "{mon}");

    // 4. MEMORY_LIMIT isolation: under limit passes, over limit denies denyoom writes only.
    assert_eq!(
        admin
            .command(&[b"CONFIG", b"SET", b"maxmemory-policy", b"noeviction"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        admin
            .command(&[b"CONFIG", b"SET", b"maxmemory", b"1073741824"])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        admin.command(&[b"SET", b"m:1", b"under"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        admin
            .command(&[b"CONFIG", b"SET", b"maxmemory", b"1"])
            .unwrap(),
        b"+OK\r\n"
    );
    let oom = String::from_utf8(admin.command(&[b"SET", b"m:2", b"over"]).unwrap()).unwrap();
    assert!(oom.starts_with("-OOM"), "{oom}");
    assert_eq!(
        admin.command(&[b"GET", b"m:1"]).unwrap(),
        b"$5\r\nunder\r\n"
    );
    assert_eq!(admin.command(&[b"DEL", b"m:1"]).unwrap(), b":1\r\n");
    let stats = ask(&mut admin, &[b"INFO", b"COMMANDSTATS"]);
    assert!(stats.contains("rejected_calls="), "{stats}");
}

#[test]
fn tracking_one_shot_caching_is_consumed_on_inline_oom_and_acl_rejection() {
    for mode in [b"OPTOUT".as_slice(), b"OPTIN".as_slice()] {
        for use_extended in [false, true] {
            let store = ByteStore::new(64);
            let runtime = EmbeddedCommands::memory(&store);
            let mut client = runtime.connect(RespVersion::Resp3);
            let mut writer = runtime.connect(RespVersion::Resp3);
            let payload = vec![b'k'; 1024];
            assert_eq!(
                client.command(&[b"SET", b"a", &payload]).unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                client
                    .command(&[b"CONFIG", b"SET", b"maxmemory", b"1"])
                    .unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                client
                    .command(&[b"CLIENT", b"TRACKING", b"ON", mode])
                    .unwrap(),
                b"+OK\r\n"
            );
            let flag: &[u8] = if mode == b"OPTIN" { b"YES" } else { b"NO" };
            assert_eq!(
                client.command(&[b"CLIENT", b"CACHING", flag]).unwrap(),
                b"+OK\r\n"
            );
            let rejected = if use_extended {
                client.command(&[b"HSET", b"h", b"f", b"1"]).unwrap()
            } else {
                client.command(&[b"SET", b"b", b"1"]).unwrap()
            };
            assert!(
                rejected.starts_with(b"-OOM"),
                "{mode:?} ext={use_extended} {rejected:?}"
            );
            let info = ask(&mut client, &[b"CLIENT", b"TRACKINGINFO"]);
            assert!(
                !info.contains("caching-yes") && !info.contains("caching-no"),
                "{mode:?} ext={use_extended} stale caching flag: {info}"
            );
            let got = client.command(&[b"GET", b"a"]).unwrap();
            assert!(got.starts_with(b"$1024\r\n"));
            assert_eq!(writer.command(&[b"DEL", b"a"]).unwrap(), b":1\r\n");
            let push = String::from_utf8(client.drain_pushes().unwrap()).unwrap();
            if mode == b"OPTOUT" {
                assert!(
                    push.contains("invalidate") && push.contains("a"),
                    "OPTOUT ext={use_extended} missed invalidation: {push}"
                );
            } else {
                assert!(
                    push.is_empty(),
                    "OPTIN ext={use_extended} unexpected invalidation: {push}"
                );
            }
        }
    }

    // Same verification for inline ACL rejection on both core SET and extended HSET.
    for mode in [b"OPTOUT".as_slice(), b"OPTIN".as_slice()] {
        for use_extended in [false, true] {
            let store = ByteStore::new(64);
            let runtime = EmbeddedCommands::memory(&store);
            let mut admin = runtime.connect(RespVersion::Resp3);
            let mut reader = runtime.connect(RespVersion::Resp3);
            assert_eq!(admin.command(&[b"SET", b"a", b"val"]).unwrap(), b"+OK\r\n");
            assert_eq!(
                admin
                    .command(&[
                        b"ACL", b"SETUSER", b"bob", b"on", b">pw", b"~*", b"+get", b"+client",
                    ])
                    .unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                reader.command(&[b"AUTH", b"bob", b"pw"]).unwrap(),
                b"+OK\r\n"
            );
            assert_eq!(
                reader
                    .command(&[b"CLIENT", b"TRACKING", b"ON", mode])
                    .unwrap(),
                b"+OK\r\n"
            );
            let flag: &[u8] = if mode == b"OPTIN" { b"YES" } else { b"NO" };
            assert_eq!(
                reader.command(&[b"CLIENT", b"CACHING", flag]).unwrap(),
                b"+OK\r\n"
            );
            let rejected = if use_extended {
                reader.command(&[b"HSET", b"h", b"f", b"1"]).unwrap()
            } else {
                reader.command(&[b"SET", b"b", b"1"]).unwrap()
            };
            assert!(
                rejected.starts_with(b"-NOPERM"),
                "{mode:?} ext={use_extended} {rejected:?}"
            );
            let info = ask(&mut reader, &[b"CLIENT", b"TRACKINGINFO"]);
            assert!(
                !info.contains("caching-yes") && !info.contains("caching-no"),
                "{mode:?} ext={use_extended} stale caching flag after ACL reject: {info}"
            );
            assert_eq!(reader.command(&[b"GET", b"a"]).unwrap(), b"$3\r\nval\r\n");
            assert_eq!(admin.command(&[b"DEL", b"a"]).unwrap(), b":1\r\n");
            let push = String::from_utf8(reader.drain_pushes().unwrap()).unwrap();
            if mode == b"OPTOUT" {
                assert!(
                    push.contains("invalidate") && push.contains("a"),
                    "ACL OPTOUT ext={use_extended} missed invalidation: {push}"
                );
            } else {
                assert!(
                    push.is_empty(),
                    "ACL OPTIN ext={use_extended} unexpected invalidation: {push}"
                );
            }
        }
    }
}

#[test]
fn extended_native_commands_share_unified_stats_reset_and_isolation() {
    let store = ByteStore::new(64);
    let runtime = EmbeddedCommands::memory(&store);
    let mut c = runtime.connect(RespVersion::Resp3);
    let mut mon = runtime.connect(RespVersion::Resp2);

    assert_eq!(
        c.command(&[b"HSET", b"h1", b"f1", b"v1"]).unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        c.command(&[b"HGET", b"h1", b"f1"]).unwrap(),
        b"$2\r\nv1\r\n"
    );
    assert_eq!(c.command(&[b"HGET", b"h1", b"missing"]).unwrap(), b"_\r\n");
    assert_eq!(c.command(&[b"LPUSH", b"l1", b"x"]).unwrap(), b":1\r\n");
    assert_eq!(c.command(&[b"SADD", b"s1", b"m1"]).unwrap(), b":1\r\n");
    assert_eq!(
        c.command(&[b"ZADD", b"z1", b"1.5", b"a"]).unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        c.command(&[b"APPEND", b"str1", b"hello"]).unwrap(),
        b":5\r\n"
    );
    assert_eq!(c.command(&[b"TYPE", b"h1"]).unwrap(), b"+hash\r\n");

    let cmdstats = ask(&mut c, &[b"INFO", b"COMMANDSTATS"]);
    for expected in [
        "cmdstat_hset:calls=1,",
        "cmdstat_hget:calls=2,",
        "cmdstat_lpush:calls=1,",
        "cmdstat_sadd:calls=1,",
        "cmdstat_zadd:calls=1,",
        "cmdstat_append:calls=1,",
        "cmdstat_type:calls=1,",
    ] {
        assert!(
            cmdstats.contains(expected),
            "missing {expected} in {cmdstats}"
        );
    }

    let hist = ask(&mut c, &[b"LATENCY", b"HISTOGRAM", b"hset", b"hget"]);
    assert!(hist.contains("hset") && hist.contains("hget"), "{hist}");

    // MONITOR receives extended native commands with accurate DB id.
    assert_eq!(mon.command(&[b"MONITOR"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        c.command(&[b"HSET", b"h1", b"f2", b"v2"]).unwrap(),
        b":1\r\n"
    );
    let m = String::from_utf8(mon.drain_pushes().unwrap()).unwrap();
    assert!(m.contains("\"HSET\" \"h1\" \"f2\" \"v2\""), "{m}");

    // RESETSTAT clears both fast and extra thread-shard counters.
    assert_eq!(c.command(&[b"CONFIG", b"RESETSTAT"]).unwrap(), b"+OK\r\n");
    let after_reset = ask(&mut c, &[b"INFO", b"COMMANDSTATS"]);
    assert!(
        !after_reset.contains("cmdstat_hset:") && !after_reset.contains("cmdstat_lpush:"),
        "{after_reset}"
    );
}
