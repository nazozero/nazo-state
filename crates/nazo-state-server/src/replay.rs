//! Exact replay context shared by snapshot loading and replica application.
thread_local! { static REPLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub(crate) fn replaying() -> bool {
    REPLAY.get()
}
pub(crate) struct Replay(bool);
impl Replay {
    pub(crate) fn enter() -> Self {
        Self(REPLAY.replace(true))
    }
}
impl Drop for Replay {
    fn drop(&mut self) {
        REPLAY.set(self.0);
    }
}
