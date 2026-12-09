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
    aof: bool,
    primary: Option<std::sync::Arc<primary::Primary>>,
    target: i64,
    replicas: i64,
    local: i64,
    local_target: u64,
    persistence: Option<std::sync::Arc<crate::persistence::Persistence>>,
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
        if self.aof && self.local > 0 && !self.persistence.as_ref().is_some_and(|p| p.enabled()) {
            error(
                out,
                "-ERR WAITAOF cannot be used when numlocal is set but appendonly is disabled.",
            );
            return true;
        }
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
        if self.aof {
            self.primary.as_ref().map_or(0, |p| p.fsynced(self.target))
        } else {
            self.primary.as_ref().map_or(0, |p| p.acked(self.target))
        }
    }
    fn local_available(&self) -> i64 {
        i64::from(
            self.persistence
                .as_ref()
                .is_some_and(|p| p.acknowledged(self.local_target)),
        )
    }
    fn satisfied(&self) -> bool {
        self.available() as i64 >= self.replicas
            && (!self.aof || self.local_available() >= self.local)
    }
    pub(super) fn reply(&self, out: &mut Vec<u8>) {
        if self.aof {
            out.extend_from_slice(b"*2\r\n");
            resp::int(out, self.local_available());
            resp::int(out, self.available() as i64);
        } else {
            resp::int(out, self.available() as i64);
        }
    }
}
pub(super) fn is_wait(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"WAIT") || word.eq_ignore_ascii_case(b"WAITAOF")
}
#[allow(clippy::too_many_arguments)]
pub(super) fn wait(
    a: Args<'_>,
    allow_block: bool,
    primary: Option<std::sync::Arc<primary::Primary>>,
    target: i64,
    persistence: Option<std::sync::Arc<crate::persistence::Persistence>>,
    local_target: u64,
    replica: bool,
    out: &mut Vec<u8>,
) -> Option<Wait> {
    let parsed = parse(a).and_then(|(mut wait, n)| {
        if wait.aof && replica { return Err("-ERR WAITAOF cannot be used with replica instances. Please also note that writes to replicas are just local and are not propagated."); }
        if wait.aof && wait.local > 0 && !persistence.as_ref().is_some_and(|p| p.enabled()) { return Err("-ERR WAITAOF cannot be used when numlocal is set but appendonly is disabled."); }
        wait.poll_at = primary
            .as_ref()
            .map(|_| Instant::now() + Duration::from_millis(2));
        wait.primary = primary;
        wait.target = target;
        wait.replicas = n;
        wait.persistence = persistence;
        wait.local_target = local_target;
        Ok((wait, n))
    });
    match parsed {
        Err(reason) => {
            error(out, reason);
            None
        }
        Ok((wait, _)) if !allow_block || wait.satisfied() => {
            wait.reply(out);
            None
        }
        Ok((wait, _)) => {
            if let Some(p) = wait.primary.as_ref() {
                p.getack();
            }
            Some(wait)
        }
    }
}
fn parse(a: Args<'_>) -> Result<(Wait, i64), &'static str> {
    let aof = a.at(0).eq_ignore_ascii_case(b"WAITAOF");
    if a.len() != if aof { 4 } else { 3 } {
        return Err(if aof {
            "-ERR wrong number of arguments for 'waitaof' command"
        } else {
            "-ERR wrong number of arguments for 'wait' command"
        });
    }
    let n =
        |i| DecimalI64::decode(a.at(i)).map_err(|_| "-ERR value is not an integer or out of range");
    let local = if aof { n(1)? } else { 0 };
    if !(0..=1).contains(&local) {
        return Err("-ERR value is out of range, value must between 0 and 1");
    }
    let replicas = n(if aof { 2 } else { 1 })?;
    if aof && replicas < 0 {
        return Err("-ERR value is out of range, must be positive");
    }
    let ms = n(a.len() - 1).map_err(|_| "-ERR timeout is not an integer or out of range")?;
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
    Ok((
        Wait {
            aof,
            deadline,
            primary: None,
            target: 0,
            replicas,
            local,
            local_target: 0,
            persistence: None,
            poll_at: None,
        },
        replicas,
    ))
}
