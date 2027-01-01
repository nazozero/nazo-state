//! Postcard represents a byte sequence and a byte slice with the same length
//! prefix and payload. Borrow complete frames that fit the input window. For
//! larger frames, replay complete operations into the opener's private table.
use super::{Operation, codec_error, invalid, io};
use std::io::{BufRead, BufReader, Read};

pub(super) const WINDOW: usize = 64 * 1024;
type BorrowedOperation<'a> = Operation<&'a [u8], &'a [u8]>;

fn decode_available(
    mut input: &[u8],
    left: &mut Option<usize>,
    apply: &mut impl FnMut(BorrowedOperation<'_>),
) -> Result<usize, postcard::Error> {
    let initial = input.len();
    if left.is_none() {
        match postcard::take_from_bytes::<usize>(input) {
            Ok((count, rest)) => {
                *left = Some(count);
                input = rest;
            }
            Err(postcard::Error::DeserializeUnexpectedEnd) => return Ok(0),
            Err(error) => return Err(error),
        }
    }
    let count = left.as_mut().unwrap();
    while *count > 0 && !input.is_empty() {
        let (op, rest) = match postcard::take_from_bytes::<Operation<&[u8], &[u8]>>(input) {
            Ok(decoded) => decoded,
            Err(postcard::Error::DeserializeUnexpectedEnd) => break,
            Err(error) => return Err(error),
        };
        apply(op);
        *count -= 1;
        input = rest;
    }
    if *count == 0 && !input.is_empty() {
        return Err(postcard::Error::DeserializeBadEncoding);
    }
    Ok(initial - input.len())
}

// The opener's table is private until every frame succeeds. Verify the CRC
// before replay, then decode each operation once. If applying an operation
// fails, still validate the remaining syntax before reporting its error.
fn visit_buffered(
    payload: &[u8],
    checksum: u32,
    mut apply: impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,
) -> io::Result<()> {
    visit_encoded(payload, checksum, |op, _| apply(op))
}

pub(super) fn visit_encoded<'a>(
    payload: &'a [u8],
    checksum: u32,
    apply: impl FnMut(BorrowedOperation<'a>, &'a [u8]) -> io::Result<()>,
) -> io::Result<()> {
    verify_checksum(payload, checksum)?;
    visit_payload(payload, apply)
}

pub(super) fn verify_checksum(payload: &[u8], checksum: u32) -> io::Result<()> {
    if crc32fast::hash(payload) != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    Ok(())
}

/// Decode a freshly sealed payload or one whose checksum was verified on read.
pub(super) fn visit_payload<'a>(
    mut payload: &'a [u8],
    mut apply: impl FnMut(BorrowedOperation<'a>, &'a [u8]) -> io::Result<()>,
) -> io::Result<()> {
    let (count, rest) = postcard::take_from_bytes::<usize>(payload).map_err(codec_error)?;
    payload = rest;
    let mut result = Ok(());
    for _ in 0..count {
        let (op, rest) =
            postcard::take_from_bytes::<BorrowedOperation>(payload).map_err(codec_error)?;
        if result.is_ok() {
            result = apply(op, &payload[..payload.len() - rest.len()]);
        }
        payload = rest;
    }
    if !payload.is_empty() {
        return Err(invalid("incomplete journal transaction"));
    }
    result
}

pub(super) fn visit_input(
    reader: &mut BufReader<&mut impl Read>,
    n: usize,
    checksum: u32,
    window: &mut Vec<u8>,
    apply: impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,
) -> io::Result<()> {
    if n <= reader.buffer().len() {
        visit_buffered(&reader.buffer()[..n], checksum, apply)?;
        reader.consume(n);
        Ok(())
    } else {
        visit(reader, n, checksum, window, apply)
    }
}

pub(super) fn visit(
    reader: &mut dyn Read,
    mut remaining: usize,
    checksum: u32,
    window: &mut Vec<u8>,
    mut apply: impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,
) -> io::Result<()> {
    if remaining <= WINDOW {
        if window.len() < remaining {
            window.resize(remaining, 0);
        }
        let payload = &mut window[..remaining];
        reader.read_exact(payload)?;
        return visit_buffered(payload, checksum, apply);
    }
    // Only this prefix belongs to an incomplete operation. Bytes beyond it
    // stay initialized for later frames and are overwritten before decoding.
    let mut buffered = 0;
    let mut retry_at = 0;
    let mut crc = crc32fast::Hasher::new();
    let mut left = None;
    let mut decode_error = None;
    let mut replay_error = None;
    while remaining > 0 {
        let n = remaining.min(WINDOW);
        let available = buffered + n;
        if window.len() < available {
            #[cfg(target_pointer_width = "32")]
            window
                .try_reserve(available - window.len())
                .map_err(io::Error::other)?;
            window.resize(available, 0);
        }
        let next = &mut window[buffered..available];
        reader.read_exact(next)?;
        crc.update(next);
        remaining -= n;
        if decode_error.is_none() {
            // Postcard restarts an incomplete operation from its first byte.
            // Retrying after every window makes a large nested delta quadratic.
            // Double the prefix between attempts, but always decode the final
            // bytes and try before growing the allocation for another window.
            if remaining != 0
                && available < retry_at
                && window.capacity() - available >= remaining.min(WINDOW)
            {
                buffered = available;
                continue;
            }
            // No caller can observe this table until open succeeds. A rejected
            // frame discards the whole table. Keep the original error priority
            // (I/O, checksum, syntax, then deadline conversion).
            let decoded = decode_available(&window[..available], &mut left, &mut |op| {
                if replay_error.is_none() {
                    replay_error = apply(op).err();
                }
            });
            match decoded {
                Ok(used) => {
                    buffered = available - used;
                    retry_at = buffered.saturating_mul(2);
                    if used != 0 && buffered != 0 {
                        window.copy_within(used..available, 0);
                    }
                }
                Err(error) => {
                    decode_error = Some(error);
                    buffered = 0;
                }
            }
        }
    }
    if crc.finalize() != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    if let Some(error) = decode_error {
        return Err(codec_error(error));
    }
    if left != Some(0) || buffered != 0 {
        return Err(invalid("incomplete journal transaction"));
    }
    replay_error.map_or(Ok(()), Err)
}

#[cfg(test)]
#[path = "../../tests/unit/durable/byte_recovery.rs"]
mod tests;
