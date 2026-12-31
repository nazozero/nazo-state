//! Connection-local WAIT and the explicit standalone WAITAOF boundary.
use crate::resp::{self, Args, error};
use nazo_state::{Codec, DecimalI64};
use std::time::{Duration, Instant};

pub(super) struct Wait {
    deadline: Option<Instant>,
    #[cfg(feature = "replication")]
    primary: Option<std::sync::Arc<crate::replication::primary::Primary>>,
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
        if self.primary.is_some() {
            self.poll_at = Some(Instant::now() + Duration::from_millis(2));
        }
        false
    }
    fn available(&self) -> usize {
        #[cfg(feature = "replication")]
        {
            self.primary.as_ref().map_or(0, |p| p.acked(self.target))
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
    #[cfg(feature = "replication")] primary: Option<
        std::sync::Arc<crate::replication::primary::Primary>,
    >,
    #[cfg(feature = "replication")] target: i64,
    out: &mut Vec<u8>,
) -> Option<Wait> {
    let parsed = parse(a);
    #[cfg(feature = "replication")]
    let parsed = parsed.map(|mut wait| {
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
        Ok(wait) => {
            let available = wait.available() as i64;
            if !allow_block || available >= wait.replicas {
                resp::int(out, available);
                return None;
            }
            #[cfg(feature = "replication")]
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
        #[cfg(feature = "replication")]
        primary: None,
        #[cfg(feature = "replication")]
        target: 0,
        replicas,
        #[cfg(feature = "replication")]
        poll_at: None,
    })
}
