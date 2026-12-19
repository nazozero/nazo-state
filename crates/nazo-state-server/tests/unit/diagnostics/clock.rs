use super::*;

#[test]
fn tsc_clock_calibrates_or_falls_back_cleanly() {
    let _ = ready();
    let before = Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    let is_ready = ready();
    if is_ready {
        let t0 = read_tsc();
        std::thread::sleep(Duration::from_millis(5));
        let t1 = read_tsc();
        let ns = ticks_to_nanos(elapsed_ticks(t0, t1));
        assert!(
            (2_000_000..=100_000_000).contains(&ns),
            "unexpected calibrated duration: {ns} ns (wall {:?})",
            before.elapsed()
        );
        assert!(ticks_2us() > 0);
        assert!(ticks_8us() >= ticks_2us());
        assert!(ticks_250us() > ticks_8us());
        assert!(ticks_1ms() > ticks_250us());
    }
}
