//! Connection-local WAIT and the explicit standalone WAITAOF boundary.
#[cfg(feature = "replication")]
use crate::replication::primary::Primary;
use crate::resp::{self, Args, error};
use nazo_state::{Codec, DecimalI64};
use std::time::{Duration, Instant};

pub(super) struct Wait {
    deadline: Option<Instant>,
    #[cfg(feature = "replication")]
    primary: std::sync::Arc<Primary>,
    #[cfg(feature = "replication")]
    target: i64,
    replicas: i64,
    #[cfg(feature = "replication")]
    poll_at: Option<Instant>,
}
impl Wait {
    pub(super) fn deadline(&self) -> Option<Instant> {
        #[cfg(feature = "replication")]
        {
            match (self.deadline, self.poll_at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        }
        #[cfg(not(feature = "replication"))]
        {
            self.deadline
        }
    }
    pub(super) fn poll(&mut self, out: &mut Vec<u8>) -> bool {
        let available = self.available() as i64;
        if available >= self.replicas || self.deadline.is_some_and(|d| Instant::now() >= d) {
            resp::int(out, available);
            return true;
        }
        #[cfg(feature = "replication")]
        {
            self.poll_at = Some(Instant::now() + Duration::from_millis(2));
        }
        false
    }
    fn available(&self) -> usize {
        #[cfg(feature = "replication")]
        {
            self.primary.acked(self.target)
        }
        #[cfg(not(feature = "replication"))]
        {
            0
        }
    }
    pub(super) fn reply(&self, out: &mut Vec<u8>) {
        resp::int(out, self.available() as i64);
    }
}
pub(super) fn is_wait(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"WAIT") || word.eq_ignore_ascii_case(b"WAITAOF")
}
pub(super) fn wait(
    a: Args<'_>,
    allow_block: bool,
    #[cfg(feature = "replication")] primary: std::sync::Arc<Primary>,
    #[cfg(feature = "replication")] target: i64,
    out: &mut Vec<u8>,
) -> Option<Wait> {
    let (replicas, deadline) = match parse(a) {
        Ok(parsed) => parsed,
        Err(reason) => {
            error(out, reason);
            return None;
        }
    };
    let mut wait = Wait {
        deadline,
        replicas,
        #[cfg(feature = "replication")]
        primary,
        #[cfg(feature = "replication")]
        target,
        #[cfg(feature = "replication")]
        poll_at: None,
    };
    if !allow_block {
        wait.reply(out);
        return None;
    }
    if wait.poll(out) {
        return None;
    }
    #[cfg(feature = "replication")]
    wait.primary.getack();
    Some(wait)
}
fn parse(a: Args<'_>) -> Result<(i64, Option<Instant>), &'static str> {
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
    Ok((replicas, deadline))
}
