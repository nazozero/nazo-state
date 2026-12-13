#[test]
fn calls_follow_histogram_boundaries_and_disabled_intervals() {
    let stats = Stats::default();
    let client = Record::new(1);
    let args = Args::from_spans(b"GETk", &[(0, 3), (3, 4)]);
    let times = [0, 999, 1000, 1999, 2000, 3000, 4000, 7999, 8000, 1_u64 << 47];
    for _ in 0..2 {
        let mut calls = 0;
        let mut nanos = 0;
        let mut samples = [0; BUCKETS];
        for tracking in [true, false, true] {
            stats.configure(Options {
                tracking,
                slow_us: -1,
                ..Options::default()
            });
            for n in times {
                stats.record(&client,args,Duration::from_nanos(n),b"+OK\r\n",0,true,None,0);
                calls += 1;
                nanos += n;
                if tracking {
                    let bucket = (0..BUCKETS).find(|i| upper(*i) >= n/1000).unwrap();
                    samples[bucket] += 1;
                }
                for with_histogram in [true, false] {
                    let rows = stats.totals(with_histogram, |_| true);
                    assert_eq!(rows.len(),1);
                    let row=&rows[0].1;
                    assert_eq!((row.calls,row.nanos),(calls,nanos));
                    if with_histogram { assert_eq!(row.histogram,samples); }
                }
                assert!(stats.info(false,false,true).lines().any(|s| s == format!("total_commands_processed:{calls}")));
            }
        }
        stats.reset();
        assert!(stats.totals(true, |_|true).is_empty());
    }
}
