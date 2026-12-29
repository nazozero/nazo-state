//! One shard exchange with a shared whole-operation deadline. Neither
//! remote response length nor a declared RESP size can grow without a bound.
use crate::Transport as TcpStream;
use crate::resp_codec::RespVersion;
use crate::{
    resp,
    resp_codec::{self, Frame},
};
use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

pub(crate) fn limits() -> resp_codec::Limits {
    resp_codec::Limits {
        max_frame: resp::MAX_FRAME,
        max_bulk: resp::MAX_BULK,
        max_items: resp::MAX_FRAME / std::mem::size_of::<Frame<'_>>(),
    }
}
pub(crate) fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(left)
    }
}
pub(crate) fn exchange<T>(
    socket: &mut TcpStream,
    commands: &[&[&[u8]]],
    deadline: Instant,
    request_limit: Option<&'static str>,
    reply_limit: impl FnOnce() -> io::Error,
    preceding: impl Fn(Frame<'_>) -> io::Result<()>,
    finish: impl FnOnce(Frame<'_>, &[u8]) -> io::Result<T>,
) -> io::Result<T> {
    let mut wire = Vec::new();
    for command in commands {
        resp::command(&mut wire, command);
    }
    if wire.len() > resp::MAX_FRAME
        && let Some(message) = request_limit
    {
        return Err(io::Error::other(message));
    }
    let mut pending = wire.as_slice();
    while !pending.is_empty() {
        socket.set_write_timeout(Some(remaining(deadline)?))?;
        match socket.write(pending) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => pending = &pending[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    drop(wire);
    let mut input = Vec::new();
    let mut decoder = resp_codec::Decoder::default();
    let mut replies = commands.len();
    loop {
        if let Some((frame, length)) = decoder
            .decode(&input, RespVersion::Resp2, limits())
            .map_err(io::Error::other)?
        {
            replies -= 1;
            if replies == 0 {
                return finish(frame, &input[..length]);
            }
            preceding(frame)?;
            input.drain(..length);
            continue;
        }
        socket.set_read_timeout(Some(remaining(deadline)?))?;
        let mut bytes = [0; 16 * 1024];
        let count = socket.read(&mut bytes)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if count > resp::MAX_FRAME.saturating_sub(input.len()) {
            return Err(reply_limit());
        }
        input.extend_from_slice(&bytes[..count]);
    }
}
