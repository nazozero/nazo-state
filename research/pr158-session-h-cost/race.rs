#[test]
fn h_concurrent_clear_and_publish() {
    use std::sync::Barrier;
    let stats = Stats::default();
    let gate = Barrier::new(41);
    let check = |n| {
        let (_, t) = stats
            .totals()
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("ping"))
            .unwrap();
        assert_eq!(t.calls, n);
        assert_eq!(t.nanos, n * 5_000);
        assert_eq!(t.histogram.iter().sum::<u64>(), n);
        assert_eq!(t.rejected, n);
        assert_eq!(t.failures, 0);
    };
    stats.tracking.store(true, Relaxed);
    for _wave in 0..2 {
        std::thread::scope(|scope| {
            for i in 0..40 {
                let gate = &gate;
                let stats = &stats;
                scope.spawn(move || {
                    let rec = Record::new(100 + i);
                    let spans = [(0, 4)];
                    let args = Args::from_spans(b"PING", &spans);
                    for n in [1024, 16384, 513] {
                        gate.wait();
                        for _ in 0..n {
                            stats.record(
                                &rec,
                                args,
                                Duration::from_micros(5),
                                b"+PONG\r\n",
                                0,
                                true,
                                None,
                                0,
                            );
                            stats.reject(args, b"");
                        }
                        gate.wait();
                    }
                });
            }
            stats.reset();
            gate.wait();
            gate.wait();
            check(40 * 1024);
            gate.wait();
            for _ in 0..40 {
                stats.reset();
            }
            gate.wait();
            for (_, t) in stats.totals() {
                assert!(t.calls <= 40 * 16384 && t.rejected <= 40 * 16384);
                assert!(t.histogram.iter().sum::<u64>() <= 40 * 16384);
            }
            stats.reset();
            assert!(stats.totals().is_empty());
            gate.wait();
            gate.wait();
        });
        check(40 * 513);
    }
}
