//! Shared semantic controls for Stats; no Counter layout or stripe access.
//! Include as a child of diagnostics on both the unchanged parent and candidate.
use super::{Options, Stats, Totals};
use crate::{client::Record, resp::Args};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

fn get() -> Args<'static> {
    Args::from_spans(b"GETk", &[(0, 3), (3, 4)])
}

fn quiet_stats() -> Stats {
    let stats = Stats::default();
    stats.configure(options(true));
    stats
}

fn options(tracking: bool) -> Options {
    Options {
        slow_us: -1,
        slow_len: 0,
        latency_ms: 0,
        tracking,
        off_cpu: false,
        ..Options::default()
    }
}

fn total(stats: &Stats, command: &str) -> Totals {
    stats
        .totals()
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(command))
        .unwrap_or_else(|| panic!("missing observed command {command}"))
        .1
}

fn record_get(stats: &Stats, client: &Record, duration: Duration, reply: &[u8]) {
    stats.record(client, get(), duration, reply, 0, false, None, 0);
}

fn one_sample(stats: &Stats, client: &Record, duration: Duration, bucket: usize, nanos: u64) {
    stats.reset();
    assert!(stats.totals().is_empty(), "reset must hide zero-only rows");
    record_get(stats, client, duration, b"$1\r\nv\r\n");
    assert_eq!(stats.totals().len(), 1);
    let observed = total(stats, "get");
    assert_eq!(observed.calls, 1);
    assert_eq!(observed.nanos, nanos);
    assert_eq!((observed.failures, observed.rejected), (0, 0));
    let mut expected = [0; 32];
    expected[bucket] = 1;
    assert_eq!(observed.histogram, expected, "duration {duration:?}");
}

#[test]
fn stats_histogram_covers_all_boundaries_and_clamped_durations() {
    let stats = quiet_stats();
    let client = Record::new(1);
    one_sample(&stats, &client, Duration::ZERO, 0, 0);
    one_sample(&stats, &client, Duration::from_nanos(999), 0, 999);

    // Each interval includes its exact lower microsecond and the final
    // nanosecond before the next interval. This includes 4095.999/4096 us.
    // Expected buckets express the histogram contract, not its storage banks.
    for bucket in 0..32 {
        let lower_nanos = (1_u64 << bucket) * 1000;
        let upper_nanos = (1_u64 << (bucket + 1)) * 1000 - 1;
        for nanos in [lower_nanos, upper_nanos] {
            one_sample(&stats, &client, Duration::from_nanos(nanos), bucket, nanos);
        }
    }
    one_sample(
        &stats,
        &client,
        Duration::from_micros(1_u64 << 32),
        31,
        4_294_967_296_000,
    );
    // Saturating an individual duration does not alter the terminal bucket.
    one_sample(&stats, &client, Duration::MAX, 31, u64::MAX);
}

#[test]
fn stats_tracking_rejections_failures_and_reset_keep_distinct_contracts() {
    let stats = quiet_stats();
    let client = Record::new(2);
    record_get(&stats, &client, Duration::from_micros(4095), b"$1\r\nv\r\n");
    record_get(
        &stats,
        &client,
        Duration::from_micros(4096),
        b"-WRONGTYPE wrong value type\r\n",
    );
    stats.reject(get(), b"-NOPERM command denied\r\n");
    stats.record(
        &client,
        Args::from_spans(b"GET", &[(0, 3)]),
        Duration::from_micros(100),
        b"-ERR wrong number of arguments\r\n",
        0,
        false,
        None,
        0,
    );

    stats.configure(options(false));
    record_get(&stats, &client, Duration::from_micros(8192), b"$1\r\nv\r\n");
    record_get(
        &stats,
        &client,
        Duration::from_micros(2),
        b"-ERR command failed\r\n",
    );
    let disabled = total(&stats, "get");
    let mut expected = [0; 32];
    expected[11] = 1;
    expected[12] = 1;
    assert_eq!(disabled.histogram, expected);
    assert_eq!((disabled.calls, disabled.nanos), (4, 16_385_000));
    assert_eq!((disabled.failures, disabled.rejected), (2, 2));

    stats.configure(options(true));
    record_get(&stats, &client, Duration::from_micros(8192), b"$1\r\nv\r\n");
    let enabled = total(&stats, "get");
    expected[13] = 1;
    assert_eq!(enabled.histogram, expected);
    assert_eq!((enabled.calls, enabled.nanos), (5, 24_577_000));
    assert_eq!((enabled.failures, enabled.rejected), (2, 2));

    // A completed EXEC can carry several already-counted reply errors.
    // Failures count those replies; calls and histogram count this one command.
    stats.record(
        &client,
        Args::from_spans(b"EXEC", &[(0, 4)]),
        Duration::from_micros(5),
        b"*2\r\n-ERR first\r\n-ERR second\r\n",
        0,
        false,
        None,
        2,
    );
    let executed = total(&stats, "exec");
    let mut exec_histogram = [0; 32];
    exec_histogram[2] = 1;
    assert_eq!((executed.calls, executed.nanos), (1, 5000));
    assert_eq!((executed.failures, executed.rejected), (2, 0));
    assert_eq!(executed.histogram, exec_histogram);
    assert_eq!(stats.totals().len(), 2);

    // Reset is quiescent here. Existing storage is reused through Stats only.
    one_sample(&stats, &client, Duration::from_micros(1), 0, 1000);
}

struct StartOnDrop(Arc<AtomicBool>);
impl Drop for StartOnDrop {
    fn drop(&mut self) {
        // If spawning or joining a worker panics, release all started workers
        // before thread::scope performs its mandatory joins.
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn stats_many_real_threads_sum_exactly_after_join_and_reset() {
    const WORKERS: usize = 33;
    const CALLS: usize = 64;
    let stats = quiet_stats();
    thread::scope(|scope| {
        let start = StartOnDrop(Arc::new(AtomicBool::new(false)));
        let mut workers = Vec::with_capacity(WORKERS);
        for worker in 0..WORKERS {
            let stats = &stats;
            let ready = start.0.clone();
            workers.push(scope.spawn(move || {
                let client = Record::new(worker as i64 + 100);
                while !ready.load(Ordering::Acquire) {
                    thread::yield_now();
                }
                for call in 0..CALLS {
                    let reply: &[u8] = if call % 8 == 0 {
                        b"-ERR command failed\r\n"
                    } else {
                        b"$1\r\nv\r\n"
                    };
                    record_get(
                        stats,
                        &client,
                        Duration::from_micros(1_u64 << (call % 32)),
                        reply,
                    );
                    if call % 16 == 0 {
                        stats.reject(get(), b"-NOPERM command denied\r\n");
                    }
                }
            }));
        }
        start.0.store(true, Ordering::Release);
        for worker in workers {
            worker.join().unwrap();
        }
    });

    assert_eq!(stats.totals().len(), 1);
    let observed = total(&stats, "get");
    assert_eq!(observed.calls, (WORKERS * CALLS) as u64);
    assert_eq!(observed.failures, (WORKERS * (CALLS / 8)) as u64);
    assert_eq!(observed.rejected, (WORKERS * (CALLS / 16)) as u64);
    assert_eq!(observed.histogram, [2 * WORKERS as u64; 32]);
    // Each worker recorded the powers 1..2^31 microseconds twice.
    assert_eq!(
        observed.nanos,
        u64::from(u32::MAX) * 2 * 1000 * WORKERS as u64
    );
    one_sample(
        &stats,
        &Record::new(3),
        Duration::from_micros(4096),
        12,
        4_096_000,
    );
}
