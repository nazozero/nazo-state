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

#[test]
fn persisted_protocol_milliseconds_survive_a_new_anchor() {
    let before = FixedClock::new();
    let after = FixedClock::new();
    for milliseconds in [4_102_444_800_000, 4_102_444_800_001, 4_102_444_800_999] {
        let wall = UNIX_EPOCH + Duration::from_millis(milliseconds);
        let written = before.to_wall(before.to_instant(wall).unwrap()).unwrap();
        let restored = after.to_instant(written).unwrap();
        assert_eq!(after.to_wall(restored), Some(wall));
    }
}
