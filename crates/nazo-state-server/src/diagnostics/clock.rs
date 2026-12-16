//! Calibrated invariant-TSC timer on x86_64 Linux when the kernel clocksource
//! is already `tsc`. Falls back cleanly to `std::time::Instant` elsewhere or
//! before the zero-sleep 2 ms calibration window completes.
use std::time::{Duration, Instant};

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
mod inner {
    use super::*;
    use std::sync::{
        OnceLock,
        atomic::{AtomicU8, AtomicU64, Ordering},
    };

    const UNINIT: u8 = 0;
    const UNAVAILABLE: u8 = 1;
    const CALIBRATING: u8 = 2;
    const READY: u8 = 3;

    static STATE: AtomicU8 = AtomicU8::new(UNINIT);
    static ANCHOR: OnceLock<(u64, Instant)> = OnceLock::new();
    // Fixed-point conversion: nanos = (ticks * MULT) >> 32.
    static MULT: AtomicU64 = AtomicU64::new(0);
    static TICKS_2US: AtomicU64 = AtomicU64::new(0);
    static TICKS_8US: AtomicU64 = AtomicU64::new(0);
    static TICKS_250US: AtomicU64 = AtomicU64::new(0);
    static TICKS_1MS: AtomicU64 = AtomicU64::new(0);

    #[inline(always)]
    pub(super) fn read_tsc() -> u64 {
        // SAFETY: x86_64 always supports RDTSC; we only interpret deltas after
        // verifying CPUID invariant_tsc and kernel `tsc` clocksource.
        unsafe { core::arch::x86_64::_rdtsc() }
    }

    fn hardware_supported() -> bool {
        let max_ext = core::arch::x86_64::__cpuid(0x8000_0000).eax;
        if max_ext < 0x8000_0007 {
            return false;
        }
        let edx = core::arch::x86_64::__cpuid(0x8000_0007).edx;
        if (edx & (1 << 8)) == 0 {
            return false;
        }
        std::fs::read_to_string("/sys/devices/system/clocksource/clocksource0/current_clocksource")
            .is_ok_and(|s| s.trim() == "tsc")
    }

    #[cold]
    fn poll_calibration(state: u8) -> bool {
        if state == UNAVAILABLE {
            return false;
        }
        if state == UNINIT {
            if !hardware_supported() {
                STATE.store(UNAVAILABLE, Ordering::Release);
                return false;
            }
            let _ = ANCHOR.get_or_init(|| (read_tsc(), Instant::now()));
            let _ =
                STATE.compare_exchange(UNINIT, CALIBRATING, Ordering::AcqRel, Ordering::Acquire);
            return false;
        }
        if let Some(&(tsc0, inst0)) = ANCHOR.get() {
            let inst1 = Instant::now();
            let elapsed = inst1.saturating_duration_since(inst0);
            if elapsed >= Duration::from_millis(2) {
                let tsc1 = read_tsc();
                let dt_ns = elapsed.as_nanos();
                let dt_tsc = u128::from(tsc1.wrapping_sub(tsc0));
                if dt_tsc > 0 && dt_ns > 0 {
                    let mult = (dt_ns << 32) / dt_tsc;
                    // Sanity bound: 0.04 GHz ..= 40 GHz.
                    if (100_000_000..=100_000_000_000).contains(&mult) {
                        let mult = mult as u64;
                        let ticks_for_ns = |ns: u64| -> u64 {
                            ((u128::from(ns) << 32) / u128::from(mult)).max(1) as u64
                        };
                        MULT.store(mult, Ordering::Relaxed);
                        TICKS_2US.store(ticks_for_ns(2_000), Ordering::Relaxed);
                        TICKS_8US.store(ticks_for_ns(8_000), Ordering::Relaxed);
                        TICKS_250US.store(ticks_for_ns(250_000), Ordering::Relaxed);
                        TICKS_1MS.store(ticks_for_ns(1_000_000), Ordering::Relaxed);
                        STATE.store(READY, Ordering::Release);
                        return true;
                    }
                }
                STATE.store(UNAVAILABLE, Ordering::Release);
            }
        }
        false
    }

    #[inline(always)]
    pub(super) fn ready() -> bool {
        let state = STATE.load(Ordering::Relaxed);
        if state == READY {
            return true;
        }
        poll_calibration(state)
    }

    #[inline(always)]
    pub(super) fn ticks_2us() -> u64 {
        TICKS_2US.load(Ordering::Relaxed)
    }

    #[inline(always)]
    pub(super) fn ticks_8us() -> u64 {
        TICKS_8US.load(Ordering::Relaxed)
    }

    #[inline(always)]
    pub(super) fn ticks_250us() -> u64 {
        TICKS_250US.load(Ordering::Relaxed)
    }

    #[inline(always)]
    pub(super) fn ticks_1ms() -> u64 {
        TICKS_1MS.load(Ordering::Relaxed)
    }

    #[inline(always)]
    pub(super) fn ticks_to_nanos(ticks: u64) -> u64 {
        if ticks == 0 {
            return 0;
        }
        let mult = MULT.load(Ordering::Relaxed);
        if mult == 0 {
            return 0;
        }
        ((u128::from(ticks) * u128::from(mult)) >> 32).min(u128::from(u64::MAX)) as u64
    }
}

#[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
mod inner {
    #[inline(always)]
    pub(super) fn ready() -> bool {
        false
    }
    #[inline(always)]
    pub(super) fn read_tsc() -> u64 {
        0
    }
    #[inline(always)]
    pub(super) fn ticks_2us() -> u64 {
        0
    }
    #[inline(always)]
    pub(super) fn ticks_8us() -> u64 {
        0
    }
    #[inline(always)]
    pub(super) fn ticks_250us() -> u64 {
        0
    }
    #[inline(always)]
    pub(super) fn ticks_1ms() -> u64 {
        0
    }
    #[inline(always)]
    pub(super) fn ticks_to_nanos(_ticks: u64) -> u64 {
        0
    }
}

#[inline(always)]
pub(crate) fn ready() -> bool {
    inner::ready()
}

#[inline(always)]
pub(crate) fn read_tsc() -> u64 {
    inner::read_tsc()
}

#[inline(always)]
pub(crate) fn ticks_2us() -> u64 {
    inner::ticks_2us()
}

#[inline(always)]
pub(crate) fn ticks_8us() -> u64 {
    inner::ticks_8us()
}

#[inline(always)]
pub(crate) fn ticks_250us() -> u64 {
    inner::ticks_250us()
}

#[inline(always)]
pub(crate) fn ticks_1ms() -> u64 {
    inner::ticks_1ms()
}

#[inline(always)]
pub(crate) fn ticks_to_nanos(ticks: u64) -> u64 {
    inner::ticks_to_nanos(ticks)
}

#[inline(always)]
pub(crate) fn duration_nanos(duration: Duration) -> u64 {
    if duration.as_secs() == 0 {
        u64::from(duration.subsec_nanos())
    } else {
        duration.as_nanos().min(u128::from(u64::MAX)) as u64
    }
}

#[inline(always)]
pub(crate) fn elapsed_ticks(start: u64, end: u64) -> u64 {
    let delta = end.wrapping_sub(start);
    // Guard against any impossible backwards jump on misbehaving hypervisors.
    if delta < (1_u64 << 62) { delta } else { 0 }
}

#[cfg(test)]
mod tests {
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
}
