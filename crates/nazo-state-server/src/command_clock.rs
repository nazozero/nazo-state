//! Sample time only when an admitted command actually asks for its clock.
use std::{cell::Cell, time::Instant};

#[derive(Clone, Copy, Default)]
struct State {
    active: bool,
    sampled: Option<Instant>,
}
thread_local! { static CLOCK: Cell<State> = const { Cell::new(State { active: false, sampled: None }) }; }

// Only a nested command owns an enclosing clock that needs restoration.
// An inactive clock's cached sample is unobservable and is cleared on entry.
pub(crate) struct CommandClock(Saved);
enum Saved {
    Inactive,
    Active(Option<Instant>),
}
impl CommandClock {
    #[inline(always)]
    pub(crate) fn enter() -> Self {
        Self(CLOCK.with(|clock| {
            let previous = clock.get();
            let saved = if previous.active {
                Saved::Active(previous.sampled)
            } else {
                Saved::Inactive
            };
            clock.set(State {
                active: true,
                sampled: None,
            });
            saved
        }))
    }
}
impl Drop for CommandClock {
    #[inline(always)]
    fn drop(&mut self) {
        CLOCK.with(|clock| match self.0 {
            Saved::Active(sampled) => clock.set(State {
                active: true,
                sampled,
            }),
            Saved::Inactive => clock.update(|mut state| {
                state.active = false;
                state
            }),
        });
    }
}
pub(crate) fn now() -> Instant {
    CLOCK.with(|clock| {
        let state = clock.get();
        if !state.active {
            return Instant::now();
        }
        if let Some(at) = state.sampled {
            return at;
        }
        let at = Instant::now();
        clock.set(State {
            active: true,
            sampled: Some(at),
        });
        at
    })
}

pub(crate) fn ensure() -> Option<CommandClock> {
    CLOCK.with(|clock| (!clock.get().active).then(CommandClock::enter))
}

#[cfg(test)]
mod tests;
