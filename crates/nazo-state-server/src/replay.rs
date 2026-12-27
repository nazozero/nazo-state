//! Exact replay context shared by snapshot loading and replica application.
thread_local! { static REPLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub(crate) fn replaying() -> bool {
    REPLAY.get()
}
#[cfg(feature = "replication")]
thread_local! { static UPSTREAM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(all(feature = "replication", feature = "lua"))]
pub(crate) fn upstream() -> bool {
    UPSTREAM.get()
}
pub(crate) struct Replay {
    previous: bool,
    #[cfg(feature = "replication")]
    upstream: Option<bool>,
}
impl Replay {
    pub(crate) fn enter() -> Self {
        Self {
            previous: REPLAY.replace(true),
            #[cfg(feature = "replication")]
            upstream: None,
        }
    }
    #[cfg(feature = "replication")]
    pub(crate) fn from_upstream() -> Self {
        Self {
            previous: REPLAY.replace(true),
            upstream: Some(UPSTREAM.replace(true)),
        }
    }
}
impl Drop for Replay {
    fn drop(&mut self) {
        REPLAY.set(self.previous);
        #[cfg(feature = "replication")]
        if let Some(previous) = self.upstream {
            UPSTREAM.set(previous);
        }
    }
}
