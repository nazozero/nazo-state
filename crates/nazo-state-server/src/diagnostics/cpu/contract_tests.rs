//! Same oracle on the legacy and proposed checkpoint backends. These tests
//! inspect real per-thread CPU counters, not elapsed wall time substitutes.
use super::sample;
use std::{
    hint::black_box,
    sync::mpsc,
    time::{Duration, Instant},
};

fn legacy_micros() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: the platform rusage object is initialized by a successful call.
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_THREAD, usage.as_mut_ptr()) },
        0
    );
    let usage = unsafe { usage.assume_init() };
    let micros = |value: libc::timeval| {
        (value.tv_sec.max(0) as u64)
            .saturating_mul(1_000_000)
            .saturating_add(value.tv_usec.max(0) as u64)
    };
    micros(usage.ru_utime).saturating_add(micros(usage.ru_stime))
}

fn cpu_work() -> u64 {
    let start = legacy_micros();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut state = 1_u64;
    while legacy_micros().saturating_sub(start) < 25_000 {
        for index in 1..1024 {
            state = black_box(state.wrapping_mul(6364136223846793005).wrapping_add(index));
        }
        assert!(
            Instant::now() < deadline,
            "thread CPU counter did not advance"
        );
    }
    black_box(state);
    legacy_micros().saturating_sub(start)
}

#[test]
fn samples_remain_in_legacy_thread_cpu_brackets() {
    let mut largest_lower_gap = 0;
    let mut largest_upper_gap = 0;
    for _ in 0..1024 {
        let before = legacy_micros();
        let observed = sample().expect("CPU sample available").micros;
        let after = legacy_micros();
        largest_lower_gap = largest_lower_gap.max(before.saturating_sub(observed));
        largest_upper_gap = largest_upper_gap.max(observed.saturating_sub(after));
        // A declared two-microsecond rounding envelope on this kernel. This
        // is tested evidence, not a universal equivalence claim for kernels.
        assert!(
            observed.saturating_add(2) >= before,
            "{before} {observed} {after}"
        );
        assert!(
            observed <= after.saturating_add(2),
            "{before} {observed} {after}"
        );
    }
    eprintln!("cpu_bracket lower_gap_us={largest_lower_gap} upper_gap_us={largest_upper_gap}");
}

#[test]
fn samples_measure_this_threads_cpu_work() {
    let before = sample().unwrap().micros;
    let reference = cpu_work();
    let used = sample().unwrap().micros.saturating_sub(before);
    assert!(used >= 24_000, "measured={used} reference={reference}");
    assert!(
        used.abs_diff(reference) <= 2_000,
        "measured={used} reference={reference}"
    );
    eprintln!("cpu_work measured_us={used} legacy_delta_us={reference}");
}

#[test]
fn samples_exclude_another_threads_cpu_work() {
    let (begin_tx, begin_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        begin_rx.recv().unwrap();
        done_tx.send(cpu_work()).unwrap();
    });
    let before = sample().unwrap().micros;
    begin_tx.send(()).unwrap();
    let other = done_rx.recv_timeout(Duration::from_secs(6)).unwrap();
    worker.join().unwrap();
    let used = sample().unwrap().micros.saturating_sub(before);
    assert!(used < other / 2, "caller={used} other={other}");
    eprintln!("cpu_isolation caller_us={used} other_us={other}");
}
