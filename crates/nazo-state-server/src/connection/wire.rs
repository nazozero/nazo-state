//! Borrowed replies, vectored output and ownership of partial writes.
use super::{RETAIN_BUFFER, TcpStream, Write, engine, error, io, resp, resp_codec, session};
use engine::ReadReply;
use session::dispatch::Reply;

pub(super) const DIRECT_BULK: usize = 32 * 1024;

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn emit_wire_reply(
    socket: impl Write,
    release_tx: &mut bool,
    direct_allowed: bool,
    direct: &mut Option<io::Result<()>>,
    borrowed_reply: &mut bool,
    out: &mut Vec<u8>,
    reply: ReadReply<'_>,
    version: resp_codec::RespVersion,
) -> usize {
    let mut direct_reply_bytes = 0;
    match reply {
        ReadReply::Array(values) => match resp::array_size_version(values, version) {
            Ok(size) if direct_allowed && out.is_empty() && size >= DIRECT_BULK => {
                direct_reply_bytes = size;
                *direct = Some(send_large_array(socket, out, values, size, version));
                // A short write must not turn an oversized array into an idle buffer.
                *release_tx = size > RETAIN_BUFFER && !out.is_empty();
            }
            Ok(size) => resp::append_array(out, values, size, version),
            Err(msg) => error(out, msg),
        },
        ReadReply::Value {
            bytes: value,
            detached,
        } => {
            *borrowed_reply = !detached;
            if direct_allowed
                && let Some(bytes) = value
                && bytes.len() <= resp::MAX_BULK
                && (bytes.len() >= DIRECT_BULK
                    || (detached && out.len() + bytes.len() >= DIRECT_BULK))
            {
                direct_reply_bytes = bytes.len()
                    + 2
                    + resp::numeric_line(&mut [0; 24], b'$', bytes.len() as i64).len();
                *direct = Some(send_large_bulk(socket, out, bytes));
            } else {
                resp::bulk(out, value);
            }
        }
        #[cfg(feature = "lua")]
        scalar => scalar.append(out, version),
    }
    direct_reply_bytes
}

/// Borrow transport state for this turn only. Buffered in-process sessions
/// need neither a socket nor an inbound pipeline.
pub(super) struct WireReply<'a, S = TcpStream> {
    pub(super) socket: &'a S,
    pub(super) release_tx: &'a mut bool,
    pub(super) direct_allowed: bool,
    pub(super) enabled: bool,
    pub(super) direct: Option<io::Result<()>>,
    pub(super) borrowed_reply: bool,
}

impl<S> Reply for WireReply<'_, S>
where
    for<'a> &'a S: Write,
{
    fn emit(
        &mut self,
        out: &mut Vec<u8>,
        reply: ReadReply<'_>,
        version: resp_codec::RespVersion,
    ) -> usize {
        if !self.enabled {
            return 0;
        }
        emit_wire_reply(
            self.socket,
            self.release_tx,
            self.direct_allowed,
            &mut self.direct,
            &mut self.borrowed_reply,
            out,
            reply,
            version,
        )
    }
    fn failed(&mut self, out: &mut Vec<u8>, start: usize, error: io::Error) -> io::Result<bool> {
        out.truncate(start);
        resp::error(out, "-MISCONF storage operation failed");
        eprintln!("storage: {error}");
        Ok(true)
    }
}

/// Try one nonblocking scatter/gather send while the read guard pins the value.
/// Pending bytes become connection-owned before the guard is released.
#[cold]
#[inline(never)]
fn send_large_bulk(mut socket: impl Write, pending: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    let mut header = [0; 24];
    let header = resp::numeric_line(&mut header, b'$', value.len() as i64);
    let prefix = pending.len();
    let chunks = [
        io::IoSlice::new(pending),
        io::IoSlice::new(header),
        io::IoSlice::new(value),
        io::IoSlice::new(b"\r\n"),
    ];
    let mut sent = match socket.write_vectored(&chunks) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(sent) => sent,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    let consumed = sent.min(prefix);
    if consumed == prefix {
        pending.clear();
    } else if consumed != 0 {
        pending.drain(..consumed);
    }
    sent -= consumed;
    let remaining = header.len() + value.len() + 2 - sent;
    if remaining == 0 {
        return Ok(());
    }
    let final_len = pending.len() + remaining;
    // Keep the existing release decision when geometric growth can cross the
    // retention bound. Else both growth policies keep or discard this buffer.
    if final_len <= RETAIN_BUFFER / 2 || final_len > RETAIN_BUFFER {
        pending.reserve(remaining);
    }
    for chunk in [header, value, b"\r\n"] {
        let skip = sent.min(chunk.len());
        pending.extend_from_slice(&chunk[skip..]);
        sent -= skip;
    }
    Ok(())
}

// The caller has checked every size limit before emitting the array prefix.
#[cold]
#[inline(never)]
fn send_large_array<V: AsRef<[u8]> + ?Sized>(
    mut socket: impl Write,
    pending: &mut Vec<u8>,
    values: &[Option<&V>],
    size: usize,
    version: resp_codec::RespVersion,
) -> io::Result<()> {
    use std::io::IoSlice;

    debug_assert!(pending.is_empty());
    let mut headers = vec![[0; 24]; values.len()];
    let mut prefix = [0; 24];
    let mut parts = Vec::with_capacity(1 + 3 * values.len());
    parts.push(IoSlice::new(resp::numeric_line(
        &mut prefix,
        b'*',
        values.len() as i64,
    )));
    for (value, header) in values.iter().zip(&mut headers) {
        if let Some(value) = value {
            let bytes = value.as_ref();
            parts.push(IoSlice::new(resp::numeric_line(
                header,
                b'$',
                bytes.len() as i64,
            )));
            parts.push(IoSlice::new(bytes));
            parts.push(IoSlice::new(b"\r\n"));
        } else {
            parts.push(IoSlice::new(resp::nil(version)));
        }
    }
    let sent = match socket.write_vectored(&parts) {
        Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
        Ok(n) => n,
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            0
        }
        Err(e) => return Err(e),
    };
    if sent < size {
        pending.reserve(size - sent);
        let mut rest = parts.as_mut_slice();
        IoSlice::advance_slices(&mut rest, sent);
        for part in rest {
            pending.extend_from_slice(part);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/wire.rs"]
mod tests;
