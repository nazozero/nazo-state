//! Exact signed differences between native monotonic instants. The byte engine
//! packs common nanosecond offsets into a word, while the native table stores
//! the entire duration inline so changing a deadline never allocates.
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) struct Difference {
    pub(crate) duration: Duration,
    pub(crate) before: bool,
}

impl Difference {
    #[inline]
    pub(crate) fn between(origin: Instant, target: Instant) -> Self {
        if let Some(duration) = target.checked_duration_since(origin) {
            Self {
                duration,
                before: false,
            }
        } else {
            Self {
                duration: origin.duration_since(target),
                before: true,
            }
        }
    }

    #[inline]
    pub(crate) fn resolve(self, origin: Instant) -> Instant {
        if self.before {
            origin - self.duration
        } else {
            origin + self.duration
        }
    }
}

// A Duration has u64 seconds and fewer than 2^30 fractional nanoseconds.
// Two distinct top bits suffice for the sign and the permanent sentinel.
#[derive(Clone, Copy)]
pub(crate) struct NativeDeadline {
    seconds: [u32; 2],
    fraction: u32,
}

impl NativeDeadline {
    pub(crate) const PERMANENT: Self = Self {
        seconds: [0; 2],
        fraction: u32::MAX,
    };
    const BEFORE: u32 = 1 << 31;
    #[inline]
    pub(crate) fn new(origin: Instant, at: Option<Instant>) -> Self {
        let Some(at) = at else { return Self::PERMANENT };
        let delta = Difference::between(origin, at);
        let seconds = delta.duration.as_secs();
        Self {
            seconds: [seconds as u32, (seconds >> 32) as u32],
            fraction: delta.duration.subsec_nanos() | if delta.before { Self::BEFORE } else { 0 },
        }
    }

    #[inline]
    pub(crate) fn get(self, origin: Instant) -> Option<Instant> {
        if self.fraction == u32::MAX {
            return None;
        }
        let seconds = u64::from(self.seconds[0]) | (u64::from(self.seconds[1]) << 32);
        let delta = Difference {
            duration: Duration::new(seconds, self.fraction & !Self::BEFORE),
            before: self.fraction & Self::BEFORE != 0,
        };
        Some(delta.resolve(origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_representable_differences_remain_exact_without_external_storage() {
        assert_eq!(size_of::<NativeDeadline>(), 12);
        let now = Instant::now();
        let mut origins = vec![now];
        for distance in [1u64 << 32, 1 << 52, (1 << 63) - 1] {
            let d = Duration::from_secs(distance);
            origins.extend(now.checked_add(d));
            origins.extend(now.checked_sub(d));
        }
        for &origin in &origins {
            assert_eq!(NativeDeadline::PERMANENT.get(origin), None);
            for &target in &origins {
                assert_eq!(
                    NativeDeadline::new(origin, Some(target)).get(origin),
                    Some(target)
                );
            }
            for seconds in [
                0,
                1,
                (1u64 << 32) - 1,
                1 << 32,
                1 << 53,
                (1 << 63) - 1,
                1 << 63,
                u64::MAX - 1,
            ] {
                for nanos in [0, 1, 123_456_789, 999_999_999] {
                    let interval = Duration::new(seconds, nanos);
                    for target in [origin.checked_add(interval), origin.checked_sub(interval)]
                        .into_iter()
                        .flatten()
                    {
                        assert_eq!(
                            NativeDeadline::new(origin, Some(target)).get(origin),
                            Some(target)
                        );
                    }
                }
            }
        }
    }
}
