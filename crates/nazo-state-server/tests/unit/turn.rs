#[cfg(all(target_os = "linux", target_arch = "x86_64", feature = "search"))]
#[test]
fn turn_layout() {
    assert_eq!(
        (
            size_of::<super::SlowOutcome>(),
            std::mem::align_of::<super::SlowOutcome>()
        ),
        (24, 8)
    );
}
