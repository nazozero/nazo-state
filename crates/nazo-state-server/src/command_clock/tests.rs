//! Scope ownership must preserve one sample per command and nested callers.
use super::*;

fn install(sampled: Instant) {
    CLOCK.with(|clock| {
        let mut state = clock.get();
        assert!(state.active);
        state.sampled = Some(sampled);
        clock.set(state);
    });
}

#[test]
fn command_entries_discard_old_samples_and_ensure_reuses_the_owner() {
    CLOCK.with(|clock| clock.set(State::default()));
    for _ in 0..3 {
        let scope = ensure().expect("a top-level call owns its clock");
        assert!(CLOCK.with(|clock| clock.get().sampled.is_none()));
        assert!(ensure().is_none());
        let sampled = now();
        assert_eq!(now(), sampled);
        // An inherited sample must not be reused by the next command.
        install(sampled + std::time::Duration::from_secs(3600));
        drop(scope);
        assert!(!CLOCK.with(|clock| clock.get().active));
        assert!(now() < sampled + std::time::Duration::from_secs(3600));
    }
}

#[test]
fn nested_commands_restore_sampled_and_unsampled_parents_on_every_exit() {
    for parent_sampled in [false, true] {
        for unwind in [false, true] {
            CLOCK.with(|clock| clock.set(State::default()));
            let outer = CommandClock::enter();
            let parent = Instant::now();
            if parent_sampled {
                install(parent);
            }
            let result = std::panic::catch_unwind(|| {
                let _inner = CommandClock::enter();
                assert!(CLOCK.with(|clock| clock.get().sampled.is_none()));
                install(parent + std::time::Duration::from_secs(1));
                assert!(ensure().is_none());
                assert_eq!(now(), parent + std::time::Duration::from_secs(1));
                if unwind {
                    panic!("nested command exit");
                }
            });
            assert_eq!(result.is_err(), unwind);
            CLOCK.with(|clock| {
                let restored = clock.get();
                assert!(restored.active);
                assert_eq!(restored.sampled, parent_sampled.then_some(parent));
            });
            drop(outer);
            assert!(!CLOCK.with(|clock| clock.get().active));
        }
    }
}

#[test]
fn top_level_unwind_releases_the_clock_for_the_next_command() {
    CLOCK.with(|clock| clock.set(State::default()));
    let result = std::panic::catch_unwind(|| {
        let _scope = CommandClock::enter();
        install(Instant::now() + std::time::Duration::from_secs(3600));
        panic!("top-level command exit");
    });
    assert!(result.is_err());
    assert!(!CLOCK.with(|clock| clock.get().active));
    let next = ensure().expect("the unwound owner is gone");
    assert!(CLOCK.with(|clock| clock.get().sampled.is_none()));
    let sampled = now();
    assert_eq!(now(), sampled);
    drop(next);
    assert!(!CLOCK.with(|clock| clock.get().active));
}
