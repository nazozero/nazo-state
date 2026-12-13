/// Monotonic ticks for whole-second access ages, never command deadlines.
#[inline]
pub fn monotonic_tick() -> std::time::Duration {
    use std::sync::atomic::{AtomicI32, Ordering};

    // Both clocks use the same origin. After a fallback, switching back
    // to a lagging tick could appear to wrap the 24-bit access second.
    static CLOCK: AtomicI32 = AtomicI32::new(libc::CLOCK_MONOTONIC_COARSE);
    let clock = CLOCK.load(Ordering::Acquire);
    let mut t = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: both calls use the ABI's timespec. Only read a successful output.
    let t = unsafe {
        if libc::clock_gettime(clock, t.as_mut_ptr()) != 0 {
            CLOCK.store(libc::CLOCK_MONOTONIC, Ordering::Release);
            assert_eq!(libc::clock_gettime(libc::CLOCK_MONOTONIC, t.as_mut_ptr()), 0);
        }
        t.assume_init()
    };
    std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
