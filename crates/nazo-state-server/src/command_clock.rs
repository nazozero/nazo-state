//! Sample time only when an admitted command actually asks for its clock.
use std::{cell::Cell, time::Instant};

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Inactive,
    Unsampled,
    Sampled(Instant),
}
thread_local! { static CLOCK: Cell<State> = const { Cell::new(State::Inactive) }; }

pub(crate) struct CommandClock(State);
impl CommandClock {
    pub(crate) fn enter() -> Self {
        Self(CLOCK.with(|clock| clock.replace(State::Unsampled)))
    }
}
impl Drop for CommandClock {
    fn drop(&mut self) {
        CLOCK.with(|clock| clock.set(self.0));
    }
}
pub(crate) fn now() -> Instant {
    CLOCK.with(|clock| match clock.get() {
        State::Inactive => Instant::now(),
        State::Sampled(at) => at,
        State::Unsampled => {
            let at = Instant::now();
            clock.set(State::Sampled(at));
            at
        }
    })
}

pub(crate) fn ensure() -> Option<CommandClock> {
    CLOCK.with(|clock| matches!(clock.get(), State::Inactive).then(CommandClock::enter))
}
