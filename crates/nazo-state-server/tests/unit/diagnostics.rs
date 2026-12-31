use super::*;

#[test]
fn slow_log_uses_the_current_limit_at_publication() {
    let stats = Stats::default();
    let limit = |slow_len| {
        stats.configure(Options {
            slow_len,
            ..Options::default()
        })
    };
    let client = Record::new(1);
    let log = || {
        stats.slow_entry(
            &client,
            Args::from_spans(b"GETk", &[(0, 3), (3, 4)]),
            1,
            None,
        )
    };
    limit(2);
    log();
    log();
    let capacity = stats.slow.lock().unwrap().capacity();
    limit(capacity);
    for _ in 2..capacity {
        log();
    }
    log();
    let delayed = {
        let mut entries = stats.slow.lock().unwrap();
        assert_eq!(entries.len(), capacity);
        assert_eq!(entries.capacity(), capacity);
        assert!(entries.front().unwrap().id > entries.back().unwrap().id);
        entries.pop_front().unwrap()
    };
    // An admitted command can reach publication after another client has
    // changed the limit. The old entry must not repopulate a disabled log.
    limit(0);
    stats.retain_slow(delayed);
    assert!(stats.slow.lock().unwrap().is_empty());
    limit(1);
    log();
    log();
    assert_eq!(stats.slow.lock().unwrap().len(), 1);
}

#[test]
fn registered_observation_restores_its_owner_and_releases_it_with_the_client() {
    fn scope(registry: &Registry, record: &Arc<Record>) -> Scope {
        enter(
            registry,
            record,
            #[cfg(feature = "cluster")]
            &None,
        )
    }
    fn check(registry: &Registry) {
        CONTEXT.with_borrow(|ctx| {
            assert!(std::ptr::eq(
                ctx.as_ref().unwrap().stats(),
                registry.diagnostics.as_ref()
            ));
        });
    }
    let home = Registry::default();
    let other = Registry::default();
    let client = Record::new(123);
    let weak = Arc::downgrade(&home.diagnostics);
    {
        let _guard = scope(&other, &client);
        home.register(&client);
        check(&other);
    }
    let owners = Arc::strong_count(&home.diagnostics);
    {
        let _guard = scope(&home, &client);
        assert_eq!(Arc::strong_count(&home.diagnostics), owners);
        let inspected = Cell::new(false);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _nested = scope(&other, &client);
            check(&other);
            inspected.set(true);
            panic!("unwind nested observation");
        }));
        assert!(result.is_err() && inspected.get());
        check(&home);
    }
    assert!(CONTEXT.with_borrow(Option::is_none));
    drop(home);
    assert!(weak.upgrade().is_some());
    drop(client);
    assert!(weak.upgrade().is_none());
}

#[test]
fn calls_include_untracked_intervals_without_reconstructing_latency() {
    let stats = Stats::default();
    let client = Record::new(1);
    let args = Args::from_spans(b"GETk", &[(0, 3), (3, 4)]);
    let tracking = |enabled| {
        stats.configure(Options {
            tracking: enabled,
            slow_us: -1,
            ..Options::default()
        })
    };
    let observe = |ns, reply: &[u8]| {
        stats.record(
            &client,
            args,
            Duration::from_nanos(ns),
            reply,
            0,
            true,
            None,
        )
    };
    tracking(true);
    for ns in [0, 999, 1_999, 2_000, 3_999, 4_000, (1_u64 << 32) * 1000] {
        observe(ns, b"+OK\r\n");
    }
    tracking(false);
    observe(10, b"-ERR failure\r\n");
    observe(5_000, b"+OK\r\n");
    stats.reject(args, b"-ERR denied\r\n");
    tracking(true);
    observe(17, b"+OK\r\n");
    for with_histogram in [false, true] {
        let rows = stats.totals(with_histogram, |name| name == "get");
        let t = &rows[0].1;
        assert_eq!(
            (t.summary.calls, t.summary.failures, t.summary.rejected),
            (10, 1, 1)
        );
        assert_eq!(t.summary.nanos, (1_u64 << 32) * 1000 + 18_024);
        if with_histogram {
            assert_eq!(t.histogram[..3], [4, 2, 1]);
            assert_eq!(t.histogram[BUCKETS - 1], 1);
            assert_eq!(t.histogram.iter().sum::<u64>(), 8);
        }
    }
    stats.reset();
    assert!(stats.totals(true, |_| true).is_empty());
}

#[test]
fn rejected_and_retired_counters_agree_across_info_and_histograms() {
    let stats = Arc::new(Stats::default());
    let get = Args::Borrowed(&[b"GET", b"k"]);
    let set = Args::Borrowed(&[b"SET", b"k", b"v"]);
    let client = Record::new(1);
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                start.wait();
                stats.reject(set, b"-ERR rejected\r\n");
                stats.record(
                    &client,
                    get,
                    Duration::from_nanos(1999),
                    b"+OK\r\n",
                    0,
                    false,
                    None,
                );
                stats.record_fast_nanos(
                    crate::engine::FastCmd::Get,
                    2000,
                    get,
                    b"-ERR failure\r\n",
                    0,
                    &client,
                    None,
                );
            });
        }
    });
    // Keep one live shard alongside the four that just retired.
    stats.record_fast_nanos(
        crate::engine::FastCmd::Get,
        999,
        get,
        b"+OK\r\n",
        0,
        &client,
        None,
    );
    stats.reject(get, b"-ERR rejected\r\n");
    assert_eq!(stats.total_calls_only(), 9);
    let info = |latency| {
        stats.info(InfoSections {
            commands: true,
            latency,
            stats: true,
        })
    };
    for text in [info(false), info(true)] {
        assert!(text.contains("total_commands_processed:9\r\n"), "{text}");
        assert!(
            text.contains(
                "cmdstat_get:calls=9,usec=16,usec_per_call=1.89,rejected_calls=1,failed_calls=4\r\n"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "cmdstat_set:calls=0,usec=0,usec_per_call=0.00,rejected_calls=4,failed_calls=0\r\n"
            ),
            "{text}"
        );
    }
    let histogram = || {
        let mut out = Vec::new();
        stats.latency_command(
            Args::Borrowed(&[b"LATENCY", b"HISTOGRAM", b"get", b"set"]),
            RespVersion::Resp2,
            &mut out,
        );
        out
    };
    assert_eq!(histogram(), b"*2\r\n$3\r\nget\r\n*4\r\n$5\r\ncalls\r\n:9\r\n$14\r\nhistogram_usec\r\n*4\r\n:1\r\n:5\r\n:3\r\n:9\r\n");
    stats.reset();
    assert_eq!(stats.total_calls_only(), 0);
    assert!(stats.summaries().is_empty());
    assert_eq!(histogram(), b"*0\r\n");
}

#[test]
fn config_and_hotkeys_publish_independent_observation_flags() {
    let stats = Stats::default();
    let phase = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for round in 0..64 {
                phase.wait();
                stats.set_hot_active(round % 2 == 0);
                phase.wait();
            }
        });
        let mut observed = Vec::new();
        for round in 0..64 {
            phase.wait();
            stats.configure(Options {
                tracking: round % 4 < 2,
                slow_us: -1,
                ..Options::default()
            });
            phase.wait();
            observed.push(stats.obs_flags());
        }
        for (round, flags) in observed.into_iter().enumerate() {
            assert_eq!(flags & OBS_TRACKING != 0, round % 4 < 2);
            assert_eq!(flags & OBS_HOT_ACTIVE != 0, round % 2 == 0);
        }
    });
}

#[test]
fn short_observations_still_honor_slowlog_events_and_hotkeys() {
    let client = Record::new(1);
    let args = Args::Borrowed(&[b"GET", b"key"]);
    let stats = Stats::default();
    let record = |ns| {
        stats.record(
            &client,
            args,
            Duration::from_nanos(ns),
            b"$-1\r\n",
            0,
            true,
            None,
        )
    };
    for (slow_us, count) in [(-1, 0), (0, 4), (1, 3), (2, 1)] {
        stats.reset();
        let retained = stats.slow.lock().unwrap().len();
        stats.configure(Options {
            slow_us,
            latency_ms: 1,
            ..Options::default()
        });
        for ns in [999, 1_000, 1_999, 2_000] {
            record(ns);
        }
        assert_eq!(stats.slow.lock().unwrap().len(), retained + count);
        record(999_999);
        assert!(stats.events.lock().unwrap().is_empty());
        record(1_000_000);
        assert_eq!(stats.events.lock().unwrap()["command"].maximum, 1);
    }

    stats.configure(Options::default());
    let hot = |args: &[&[u8]]| {
        let mut out = Vec::new();
        stats.hot_command(
            Args::Borrowed(args),
            RespVersion::Resp2,
            #[cfg(feature = "cluster")]
            None,
            &mut out,
        );
        out
    };
    assert_eq!(
        hot(&[b"HOTKEYS", b"START", b"METRICS", b"1", b"NET"]),
        b"+OK\r\n"
    );
    record(999);
    let result = hot(&[b"HOTKEYS", b"GET"]);
    assert!(result.windows(9).any(|w| w == b"$3\r\nkey\r\n"));
}

#[test]
fn embedded_observer_lends_one_owner_and_restores_it_on_unwind() {
    use crate::session::Waiters;
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<crate::EmbeddedConnection>();
    let home = Waiters::default();
    let outer = Registry::default();
    let client = Record::new(1);
    let _slot = home.clients.register_embedded(&client);
    let mut owner = Binding::registered(&home, &client);
    let scope = enter(
        &outer,
        &client,
        #[cfg(feature = "cluster")]
        &None,
    );
    CPU.set(Some(cpu::Sample { micros: 123 }));
    let count = Arc::strong_count(&client);
    let inspect = |stats: &Arc<Stats>| {
        CONTEXT.with_borrow(|ctx| {
            let context = ctx.as_ref().unwrap();
            assert!(std::ptr::eq(context.stats(), stats.as_ref()));
            assert!(Arc::ptr_eq(&context.record, &client));
            assert_eq!(Arc::strong_count(&client), count);
        })
    };
    let args = Args::Borrowed(&[b"GET", b"k"]);
    let probe = Probe::start(args);
    let visited = Cell::new(false);
    let abandoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope = owner.enter();
        inspect(&home.clients.diagnostics);
        assert!(ACTIVE.get().is_none());
        assert!(CPU.get().is_none());
        CPU.set(Some(cpu::Sample { micros: 890 }));
        let _nested = Probe::start(args);
        visited.set(true);
        panic!("abandon inner command");
    }));
    assert!(abandoned.is_err() && visited.get());
    assert_eq!(CPU.get().unwrap().micros, 123);
    inspect(&outer.diagnostics);
    assert!(ACTIVE.get().is_some());
    std::thread::scope(|threads| {
        threads
            .spawn(|| {
                assert!(CONTEXT.with_borrow(Option::is_none));
                {
                    let _scope = owner.enter();
                    inspect(&home.clients.diagnostics);
                    assert!(ACTIVE.get().is_none());
                }
                assert!(CONTEXT.with_borrow(Option::is_none));
            })
            .join()
            .unwrap();
    });
    assert!(Arc::ptr_eq(&owner.0.as_ref().unwrap().record, &client));
    inspect(&outer.diagnostics);
    drop(probe);
    drop(scope);
    assert!(CPU.get().is_none());
    assert!(CONTEXT.with_borrow(Option::is_none));
}

#[test]
fn inline_timers_keep_fast_and_native_counters_separate_across_reset() {
    let stats = Arc::new(Stats::default());
    stats.configure(Options {
        tracking: true,
        slow_us: -1,
        ..Options::default()
    });
    let client = Record::new(1);
    let fast = Args::Borrowed(&[b"GET", b"k"]);
    let native = Args::Borrowed(&[b"HGET", b"k", b"f"]);
    let id = crate::commands::metadata::resolve(native).unwrap().0;
    let shard = stats.current_thread_shard();
    for _ in 0..2 {
        let get = crate::engine::FastCmd::Get;
        let flags = stats.obs_flags();
        let error = b"-ERR test\r\n";
        stats.record_fast_ticks(get, 1, flags, 2, fast, &[], 7, &client, None, shard);
        stats.record_extra_ticks(id, 1, flags, 2, native, &[], 7, &client, None, shard);
        stats.record_fast_nanos(get, 1_000, fast, error, 0, &client, None);
        stats.record_extra_nanos(id, 1_000, native, error, 0, &client, None);
        for command in ["get", "hget"] {
            let rows = stats.totals(true, |name| name == command);
            let count = &rows[0].1;
            assert_eq!(
                (count.summary.calls, count.summary.failures),
                (2, 1),
                "{command}"
            );
            assert_eq!(count.histogram[0], 2);
        }
        stats.reset();
        assert!(stats.totals(true, |_| true).is_empty());
    }
}

#[test]
fn slow_command_refreshes_turn_cpu_sample_for_subsequent_commands() {
    let stats = Arc::new(Stats::default());
    let client = Record::new(1);
    let args = Args::Borrowed(&[b"GET", b"k"]);
    let start = cpu::Sample { micros: 0 };
    // Simulate a >= 10ms slow command: record_fast_nanos must return the fresh
    // post-command CPU sample so a subsequent command in the same reactor turn
    // does not inherit the first command's CPU usage.
    let fresh = stats.record_fast_nanos(
        crate::engine::FastCmd::Get,
        15_000_000,
        args,
        b"$1\r\nv\r\n",
        0,
        &client,
        Some(start),
    );
    let fresh = fresh.expect("slow command should return refreshed CPU sample");
    assert_eq!(latest_cpu_sample(), Some(fresh));
    // A subsequent 15ms off-CPU command starting from `fresh` must record an
    // off_cpu_events increment because elapsed CPU since `fresh` is ~0.
    let before = stats.off_cpu_events.load(Relaxed);
    let _ = stats.record_fast_nanos(
        crate::engine::FastCmd::Get,
        15_000_000,
        args,
        b"$1\r\nv\r\n",
        0,
        &client,
        Some(fresh),
    );
    assert!(stats.off_cpu_events.load(Relaxed) > before);
}

#[test]
fn info_section_combinations_append_in_protocol_order() {
    let diagnostics = Stats::default();
    diagnostics.configure(Options {
        tracking: true,
        ..Options::default()
    });
    for mask in 0..8 {
        let stats = mask & 1 != 0;
        let commands = mask & 2 != 0;
        let latency = mask & 4 != 0;
        let mut text = String::from("prefix");
        diagnostics.write_info(
            &mut text,
            InfoSections {
                commands,
                latency,
                stats,
            },
        );
        assert!(text.starts_with("prefix"));
        let headers: Vec<_> = text[6..].lines().filter(|s| s.starts_with("# ")).collect();
        let expected: Vec<_> = [
            (stats, "# Stats"),
            (commands, "# Commandstats"),
            (latency, "# Latencystats"),
        ]
        .into_iter()
        .filter_map(|(show, name)| show.then_some(name))
        .collect();
        assert_eq!(headers, expected);
    }
}

#[test]
fn batch_fast_observations_update_histogram_slowlog_and_latency_events() {
    let stats = Arc::new(Stats::default());
    let client = Record::new(7);
    let pairs: [(&[u8], &[u8]); 4] = [
        (b"k1", b"v1"),
        (b"k2", b"v2"),
        (b"k3", b"v3"),
        (b"k4", b"v4"),
    ];

    stats.configure(Options {
        tracking: true,
        slow_us: 1_000,
        slow_len: 8,
        latency_ms: 1,
        ..Options::default()
    });
    assert!(stats.allows_fast_batch());

    // Fast batch: 4 ops in 4_000 ns (1 us/op) -> hist0 bucket [0].
    stats.record_fast_batch_nanos(
        crate::engine::FastCmd::Set,
        &pairs,
        4_000,
        &client,
        None,
        None,
    );
    // Medium batch: 4 ops in 32_000 ns (8 us/op) -> bucket ilog2(8) = 3, not hist0.
    stats.record_fast_batch_nanos(
        crate::engine::FastCmd::Set,
        &pairs,
        32_000,
        &client,
        None,
        None,
    );
    // Slow batch: 3 ops in 3_600_000 ns (1_200 us/op) -> bucket ilog2(1200) = 10,
    // triggers SLOWLOG for each committed command and LATENCY MONITOR event.
    stats.record_fast_batch_nanos(
        crate::engine::FastCmd::Set,
        &pairs[..3],
        3_600_000,
        &client,
        None,
        None,
    );

    let rows = stats.totals(true, |name| name == "set");
    let t = &rows[0].1;
    assert_eq!(t.summary.calls, 11);
    assert_eq!(t.summary.nanos, 3_636_000);
    assert_eq!(t.histogram[0], 4);
    assert_eq!(t.histogram[3], 4);
    assert_eq!(t.histogram[10], 3);
    assert_eq!(t.histogram.iter().sum::<u64>(), 11);
    assert_eq!(stats.slow.lock().unwrap().len(), 3);
    assert_eq!(stats.events.lock().unwrap()["command"].maximum, 1);

    // Tracking disabled still counts calls/nanos without inflating histogram.
    stats.configure(Options {
        tracking: false,
        slow_us: -1,
        ..Options::default()
    });
    stats.record_fast_batch_nanos(
        crate::engine::FastCmd::Set,
        &pairs[..2],
        2_000,
        &client,
        None,
        None,
    );
    let rows = stats.totals(true, |name| name == "set");
    let t = &rows[0].1;
    assert_eq!(t.summary.calls, 13);
    assert_eq!(t.histogram.iter().sum::<u64>(), 11);

    // Sub-2us SLOWLOG threshold disables fast batching so exact per-command SLOWLOG runs.
    stats.configure(Options {
        slow_us: 1,
        slow_len: 8,
        ..Options::default()
    });
    assert!(!stats.allows_fast_batch());
}

#[test]
fn short_counter_respects_the_time_boundary_and_observation_flags() {
    let counter = LocalCounter::default();
    assert!(counter.record_short(OBS_TRACKING, 1999, 2000, 1));
    assert!(counter.record_short(0, 5999, 6000, 3));
    assert!(!counter.record_short(OBS_TRACKING, 2000, 2000, 1));
    assert!(!counter.record_short(OBS_HOT_ACTIVE, 0, 6000, 3));
    assert!(!counter.record_short(OBS_SLOW_LT_2, 0, 2000, 1));
    assert_eq!(counter.hist0.load(Relaxed), 1);
    assert_eq!(counter.other_calls.load(Relaxed), 3);
}
