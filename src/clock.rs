use std::time::{Instant, SystemTime};

/// One explicit UTC/monotonic correspondence for a store's lifetime.
///
/// Conversions are exact inverses, without rounding or resampling either clock.
/// Wall-clock adjustments after construction do not change this correspondence;
/// a new mapping is sampled when the caller reopens the store. This is opt-in,
/// not a replacement for the default durable store's conversion policy.
#[derive(Clone, Copy, Debug)]
pub struct FixedClock {
    wall: SystemTime,
    monotonic: Instant,
}

impl Default for FixedClock {
    fn default() -> Self {
        Self::new()
    }
}

impl FixedClock {
    pub fn new() -> Self {
        Self {
            wall: SystemTime::now(),
            monotonic: Instant::now(),
        }
    }

    pub fn to_instant(self, wall: SystemTime) -> Option<Instant> {
        match wall.duration_since(self.wall) {
            Ok(delta) => self.monotonic.checked_add(delta),
            Err(error) => self.monotonic.checked_sub(error.duration()),
        }
    }

    pub fn to_wall(self, monotonic: Instant) -> Option<SystemTime> {
        if monotonic >= self.monotonic {
            self.wall.checked_add(monotonic - self.monotonic)
        } else {
            self.wall.checked_sub(self.monotonic - monotonic)
        }
    }

    pub(crate) fn sample(self) -> Option<(SystemTime, Instant)> {
        let now = Instant::now();
        Some((self.to_wall(now)?, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn exact_inverse_including_adjacent_protocol_milliseconds() {
        let clock = FixedClock::new();
        let base = clock.wall.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        for offset in [0, 1, 2, 999, 1000, 3_600_000] {
            let wall = UNIX_EPOCH + Duration::from_millis(base + offset);
            assert_eq!(clock.to_wall(clock.to_instant(wall).unwrap()), Some(wall));
        }
        let (wall, monotonic) = clock.sample().unwrap();
        assert_eq!(clock.to_instant(wall), Some(monotonic));
    }
}
