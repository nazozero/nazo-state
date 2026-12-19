use std::{
    sync::OnceLock,
    time::{Instant, SystemTime},
};

/// One fixed UTC/monotonic correspondence.
///
/// Successful conversions are exact inverses. An instant between representable
/// Windows wall-clock ticks has no exact wall time and returns `None`.
/// Wall-clock adjustments after construction preserve this correspondence.
/// Default durable stores and command runtimes share the process-wide mapping
/// returned by [`Self::shared`]. Callers can provide an explicit mapping when
/// opening a store with `open_with_shards_and_clock`.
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
    /// Return the process-wide mapping used by default durable stores.
    pub fn shared() -> Self {
        static CLOCK: OnceLock<FixedClock> = OnceLock::new();
        *CLOCK.get_or_init(Self::new)
    }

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
#[path = "../tests/unit/clock.rs"]
mod tests;
