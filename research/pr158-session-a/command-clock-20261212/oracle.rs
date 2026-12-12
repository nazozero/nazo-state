//! Shared behavior controls for the unchanged parent and the representation leaf.
//! The module is the actual product file; no clock hook or private state is used.
#[allow(dead_code)]
#[path = "../../../crates/nazo-state-server/src/command_clock.rs"]
mod command_clock;

#[cfg(not(test))]
fn main() {
    use std::mem::{align_of, size_of};
    println!(
        "{{\"command_clock_size\":{},\"command_clock_align\":{},\"option_size\":{},\"option_align\":{}}}",
        size_of::<command_clock::CommandClock>(),
        align_of::<command_clock::CommandClock>(),
        size_of::<Option<command_clock::CommandClock>>(),
        align_of::<Option<command_clock::CommandClock>>(),
    );
}

#[cfg(test)]
mod tests {
    use super::command_clock::{CommandClock, ensure, now};
    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
        time::{Duration, Instant},
    };

    // Observe a real monotonic advance with both a time and an iteration bound.
    // No duration is used as a performance measurement or product clock hook.
    fn later_than(previous: Instant) -> Instant {
        let deadline = Instant::now() + Duration::from_millis(250);
        for _ in 0..100_000 {
            let at = Instant::now();
            if at > previous {
                return at;
            }
            if at >= deadline {
                break;
            }
            std::thread::yield_now();
        }
        panic!("real monotonic clock did not advance within the observation bound");
    }

    fn sample_and_return() -> Instant {
        let _clock = CommandClock::enter();
        now()
    }

    fn sample_during_unwind<G>(enter: impl FnOnce() -> G) -> Instant {
        let sampled = Cell::new(None);
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _clock = enter();
            sampled.set(Some(now()));
            panic!("controlled command-scope unwind");
        }));
        assert!(result.is_err());
        sampled.get().expect("scope sampled before unwinding")
    }

    #[test]
    fn first_sample_is_lazy_and_then_cached() {
        let _clock = CommandClock::enter();
        let before_first_use = later_than(Instant::now());
        let first = now();
        assert!(first >= before_first_use, "enter must not sample time");
        let _later = later_than(first);
        assert_eq!(now(), first, "one command keeps its first sample");
    }

    #[test]
    fn nested_sampled_scope_restores_the_outer_sample() {
        let _outer = CommandClock::enter();
        let outer = now();
        let _later = later_than(outer);
        {
            let _inner = CommandClock::enter();
            let inner = now();
            assert!(inner > outer, "an explicit nested command has a new clock");
            let _later = later_than(inner);
            assert_eq!(now(), inner);
        }
        assert_eq!(now(), outer);
    }

    #[test]
    fn nested_scope_restores_an_unsampled_outer_command() {
        let _outer = CommandClock::enter();
        let inner = {
            let _inner = CommandClock::enter();
            now()
        };
        let after_inner = later_than(inner);
        let outer = now();
        assert!(
            outer >= after_inner,
            "the inner sample must not fill the outer clock"
        );
        assert_eq!(now(), outer);
    }

    #[test]
    fn ensure_preserves_unsampled_and_sampled_active_scopes() {
        let _outer = CommandClock::enter();
        let ensured = ensure();
        let before_first_use = later_than(Instant::now());
        let first = now();
        assert!(first >= before_first_use);
        drop(ensured);
        let _later = later_than(first);
        assert_eq!(now(), first, "ensure must not own an already active scope");
        let ensured = ensure();
        assert_eq!(now(), first, "ensure must not reset a sampled scope");
        drop(ensured);
        assert_eq!(now(), first);
    }

    #[test]
    fn ensure_creates_a_lazy_scope_and_restores_inactive_reads() {
        let ensured = ensure();
        let before_first_use = later_than(Instant::now());
        let first = now();
        assert!(first >= before_first_use);
        let after_first = later_than(first);
        assert_eq!(now(), first);
        drop(ensured);
        let outside = now();
        assert!(
            outside >= after_first,
            "outside a scope reads must not stay cached"
        );
        let after_outside = later_than(outside);
        assert!(now() >= after_outside);
    }

    #[test]
    fn early_return_restores_inactive_unsampled_and_sampled_scopes() {
        let returned = sample_and_return();
        let after_return = later_than(returned);
        assert!(now() >= after_return);
        {
            let _outer = CommandClock::enter();
            let returned = sample_and_return();
            let after_return = later_than(returned);
            assert!(now() >= after_return);
        }
        {
            let _outer = CommandClock::enter();
            let outer = now();
            let _later = later_than(outer);
            assert!(sample_and_return() > outer);
            assert_eq!(now(), outer);
        }
    }

    #[test]
    fn unwind_restores_inactive_unsampled_and_sampled_scopes() {
        let inner = sample_during_unwind(CommandClock::enter);
        let after_unwind = later_than(inner);
        assert!(now() >= after_unwind);
        {
            let _outer = CommandClock::enter();
            let inner = sample_during_unwind(CommandClock::enter);
            let after_unwind = later_than(inner);
            assert!(now() >= after_unwind);
        }
        {
            let _outer = CommandClock::enter();
            let outer = now();
            let _later = later_than(outer);
            assert!(sample_during_unwind(CommandClock::enter) > outer);
            assert_eq!(now(), outer);
        }
    }

    #[test]
    fn ensure_unwind_restores_missing_scope_and_preserves_existing_scope() {
        let inner = sample_during_unwind(ensure);
        let after_unwind = later_than(inner);
        assert!(now() >= after_unwind);
        let _outer = CommandClock::enter();
        let first = sample_during_unwind(ensure);
        let _later = later_than(first);
        assert_eq!(
            now(),
            first,
            "ensure must not restore over an existing scope"
        );
        assert_eq!(sample_during_unwind(ensure), first);
        assert_eq!(now(), first);
    }
}
