//! Replica synchronization and client acknowledgement waits.
pub(crate) mod effects;
pub(crate) mod failover;
pub(crate) mod follower;
pub(crate) mod primary;
pub(crate) mod rdb;
use crate::resp::{self, Args, error};
use nazo_state::{Codec, DecimalI64};
use std::time::{Duration, Instant};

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

pub(super) struct Wait {
    deadline: Option<Instant>,
    primary: Option<std::sync::Arc<primary::Primary>>,
    target: i64,
    replicas: i64,
    poll_at: Option<Instant>,
}
impl Wait {
    pub(super) fn deadline(&self) -> Option<Instant> {
        match (self.deadline, self.poll_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    pub(super) fn poll(&mut self, out: &mut Vec<u8>) -> bool {
        if self.satisfied() || self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.reply(out);
            return true;
        }
        if self.primary.is_some() {
            self.poll_at = Some(Instant::now() + Duration::from_millis(2));
        }
        false
    }
    fn available(&self) -> usize {
        self.primary.as_ref().map_or(0, |p| p.acked(self.target))
    }
    fn satisfied(&self) -> bool {
        self.available() as i64 >= self.replicas
    }
    pub(super) fn reply(&self, out: &mut Vec<u8>) {
        resp::int(out, self.available() as i64);
    }
}
pub(super) fn is_wait(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"WAIT") || word.eq_ignore_ascii_case(b"WAITAOF")
}
pub(super) fn changes_role(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"REPLICAOF") || word.eq_ignore_ascii_case(b"SLAVEOF")
}
pub(super) fn wait(
    a: Args<'_>,
    allow_block: bool,
    primary: Option<std::sync::Arc<primary::Primary>>,
    target: i64,
    out: &mut Vec<u8>,
) -> Option<Wait> {
    let parsed = parse(a).map(|mut wait| {
        wait.poll_at = primary
            .as_ref()
            .map(|_| Instant::now() + Duration::from_millis(2));
        wait.primary = primary;
        wait.target = target;
        wait
    });
    match parsed {
        Err(reason) => {
            error(out, reason);
            None
        }
        Ok(wait) if !allow_block || wait.satisfied() => {
            wait.reply(out);
            None
        }
        Ok(wait) => {
            if let Some(p) = wait.primary.as_ref() {
                p.getack();
            }
            Some(wait)
        }
    }
}
fn parse(a: Args<'_>) -> Result<Wait, &'static str> {
    if a.at(0).eq_ignore_ascii_case(b"WAITAOF") {
        return Err(if a.len() == 4 {
            crate::persistence::AOF_UNSUPPORTED
        } else {
            "-ERR wrong number of arguments for 'waitaof' command"
        });
    }
    if a.len() != 3 {
        return Err("-ERR wrong number of arguments for 'wait' command");
    }
    let n =
        |i| DecimalI64::decode(a.at(i)).map_err(|_| "-ERR value is not an integer or out of range");
    let replicas = n(1)?;
    let ms = n(2).map_err(|_| "-ERR timeout is not an integer or out of range")?;
    if ms < 0 {
        return Err("-ERR timeout is negative");
    }
    let deadline = if ms == 0 {
        None
    } else {
        Some(
            Instant::now()
                .checked_add(Duration::from_millis(ms as u64))
                .ok_or("-ERR timeout is out of range")?,
        )
    };
    Ok(Wait {
        deadline,
        primary: None,
        target: 0,
        replicas,
        poll_at: None,
    })
}
