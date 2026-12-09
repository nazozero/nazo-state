use std::time::{Instant, SystemTime};

/// One explicit UTC/monotonic correspondence for a store's lifetime.
///
/// Successful conversions are exact inverses. An instant between representable
/// Windows wall-clock ticks has no exact wall time and returns `None`.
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
        let wall = self.project_wall(monotonic)?;
        #[cfg(windows)]
        if self.to_instant(wall)? != monotonic {
            return None;
        }
        Some(wall)
    }

    fn project_wall(self, monotonic: Instant) -> Option<SystemTime> {
        if monotonic >= self.monotonic {
            self.wall.checked_add(monotonic - self.monotonic)
        } else {
            self.wall.checked_sub(self.monotonic - monotonic)
        }
    }

    /// Sample once and return a wall time and its exact monotonic representative.
    /// On Windows the pair lies on the wall clock's 100 ns grid.
    pub fn sample(self) -> Option<(SystemTime, Instant)> {
        self.sample_at(Instant::now())
    }

    /// Sample the fixed mapping at a transaction's fixed observation time.
    pub fn sample_at(self, now: Instant) -> Option<(SystemTime, Instant)> {
        let wall = self.project_wall(now)?;
        // FILETIME has 100 ns ticks. Pair this wall time with its exact
        // monotonic representative, including on machines with a finer QPC.
        #[cfg(windows)]
        let now = self.to_instant(wall)?;
        Some((wall, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn wall_tick_boundaries_are_exact_on_both_sides_of_the_anchor() {
        let clock = FixedClock::new();
        let ns = Duration::from_nanos(1);
        let tick = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
        for (wall, mono) in [
            (clock.wall - tick, clock.monotonic - tick),
            (clock.wall, clock.monotonic),
            (clock.wall + tick, clock.monotonic + tick),
        ] {
            assert_eq!(clock.to_wall(mono), Some(wall));
            assert_eq!(clock.to_instant(wall), Some(mono));
            assert_eq!(clock.sample_at(mono), Some((wall, mono)));
        }
        for mono in [clock.monotonic - ns, clock.monotonic + ns] {
            let (wall, sampled) = clock.sample_at(mono).unwrap();
            assert_eq!(clock.to_instant(wall), Some(sampled));
            #[cfg(windows)]
            {
                assert_eq!(clock.to_wall(mono), None);
                assert_eq!((wall, sampled), (clock.wall, clock.monotonic));
            }
            #[cfg(not(windows))]
            assert_eq!(clock.to_wall(mono), Some(wall));
        }
    }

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
