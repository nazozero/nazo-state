//! Sample time only when an admitted command actually asks for its clock.
use std::{cell::Cell, time::Instant};

#[derive(Clone, Copy, Default)]
struct State {
    active: bool,
    sampled: Option<Instant>,
}
thread_local! { static CLOCK: Cell<State> = const { Cell::new(State { active: false, sampled: None }) }; }

pub(crate) struct CommandClock(State);
impl CommandClock {
    pub(crate) fn enter() -> Self {
        Self(CLOCK.with(|clock| {
            clock.replace(State {
                active: true,
                sampled: None,
            })
        }))
    }
}
impl Drop for CommandClock {
    fn drop(&mut self) {
        CLOCK.with(|clock| clock.set(self.0));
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
#[path = "../tests/unit/command_clock.rs"]
mod tests;
