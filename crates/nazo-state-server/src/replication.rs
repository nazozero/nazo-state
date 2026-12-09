//! Client waits in the standalone topology. No upstream or downstream session
//! can currently register, so the observed remote acknowledgement count is zero.
pub(crate) mod follower;
pub(crate) mod rdb;
use crate::resp::{self, Args, error};
use nazo_state::{Codec, DecimalI64};
use std::time::{Duration, Instant};

pub(super) struct Wait {
    deadline: Option<Instant>,
    aof: bool,
}
impl Wait {
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
    pub(super) fn poll(&self, out: &mut Vec<u8>) -> bool {
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            self.reply(out);
            return true;
        }
        false
    }
    fn reply(&self, out: &mut Vec<u8>) {
        if self.aof {
            out.extend_from_slice(b"*2\r\n:0\r\n:0\r\n");
        } else {
            resp::int(out, 0);
        }
    }
}
pub(super) fn is_wait(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"WAIT") || word.eq_ignore_ascii_case(b"WAITAOF")
}
pub(super) fn wait(a: Args<'_>, allow_block: bool, out: &mut Vec<u8>) -> Option<Wait> {
    match parse(a) {
        Err(reason) => {
            error(out, reason);
            None
        }
        Ok((wait, replicas)) if !allow_block || replicas <= 0 => {
            wait.reply(out);
            None
        }
        Ok((wait, _)) => Some(wait),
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
    if local > 0 {
        return Err("-ERR WAITAOF cannot be used when numlocal is set but appendonly is disabled.");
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
    Ok((Wait { aof, deadline }, replicas))
}
