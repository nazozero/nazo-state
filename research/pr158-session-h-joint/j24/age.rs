//! Only for eviction recency and frequency hints, never expiry or command latency.
#[inline]
pub fn coarse_monotonic() -> Option<std::time::Duration> {
    let mut t = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime initializes the correctly aligned timespec on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_COARSE, t.as_mut_ptr()) } != 0 {
        return None;
    }
    let t = unsafe { t.assume_init() };
    Some(std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
}
