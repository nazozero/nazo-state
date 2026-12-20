//! One authenticated request with a shared whole-operation deadline. Neither
//! remote response length nor a declared RESP size can grow without a bound.
#[cfg(feature = "cluster")]
use crate::Transport as TcpStream;
#[cfg(feature = "cluster")]
use crate::resp_codec::RespVersion;
#[cfg(feature = "cluster")]
use crate::{
    resp,
    resp_codec::{self, Frame},
};
#[cfg(feature = "cluster")]
use std::{
    io::{self, Read, Write},
    net::SocketAddr,
    time::{Duration, Instant},
};

#[cfg(feature = "cluster")]
pub(crate) fn limits() -> resp_codec::Limits {
    resp_codec::Limits {
        max_frame: resp::MAX_FRAME,
        max_bulk: resp::MAX_BULK,
        max_items: resp::MAX_FRAME / std::mem::size_of::<Frame<'_>>(),
    }
}
#[cfg(feature = "cluster")]
fn remaining(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(left)
    }
}
#[cfg(feature = "cluster")]
pub(super) fn request(
    address: SocketAddr,
    secret: &[u8],
    command: &[&[u8]],
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut socket = TcpStream::connect_timeout(&address, remaining(deadline)?)?;
    let mut wire = Vec::new();
    crate::resp::command(&mut wire, &[b"AUTH", b"internal connection", secret]);
    crate::resp::command(&mut wire, command);
    if wire.len() > resp::MAX_FRAME {
        return Err(io::Error::other(
            "Search shard request exceeds service limit",
        ));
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
    let mut input = Vec::new();
    let mut decoder = resp_codec::Decoder::default();
    let mut authenticated = false;
    loop {
        if let Some((frame, length)) = decoder
            .decode(&input, RespVersion::Resp2, limits())
            .map_err(io::Error::other)?
        {
            if authenticated {
                input.truncate(length);
                return Ok(input);
            }
            if !matches!(frame, Frame::Simple(b"OK")) {
                // Credentials and their wire encoding never enter diagnostics.
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Search shard authentication failed",
                ));
            }
            authenticated = true;
            input.drain(..length);
            decoder = resp_codec::Decoder::default();
            continue;
        }
        socket.set_read_timeout(Some(remaining(deadline)?))?;
        let mut bytes = [0; 16 * 1024];
        let count = socket.read(&mut bytes)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if count > resp::MAX_FRAME.saturating_sub(input.len()) {
            return Err(io::Error::other("Search shard reply exceeds service limit"));
        }
        input.extend_from_slice(&bytes[..count]);
    }
}
