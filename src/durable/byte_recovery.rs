//! Postcard represents a byte sequence and a byte slice with the same length
//! prefix and payload. Borrow complete frames that fit the input window. For
//! larger frames, replay complete operations into the opener's private table.
use super::*;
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
    mut payload: &[u8],
    checksum: u32,
    mut apply: impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,
) -> io::Result<()> {
    if crc32fast::hash(payload) != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    let (count, rest) = postcard::take_from_bytes::<usize>(payload).map_err(codec_error)?;
    payload = rest;
    let mut result = Ok(());
    for _ in 0..count {
        let (op, rest) =
            postcard::take_from_bytes::<BorrowedOperation>(payload).map_err(codec_error)?;
        if result.is_ok() {
            result = apply(op);
        }
        payload = rest;
    }
    if !payload.is_empty() {
        return Err(invalid("incomplete journal transaction"));
    }
    result
}

pub(super) fn visit_input(
    reader: &mut BufReader<&mut std::fs::File>,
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

#[cfg(all(test, target_os = "linux"))]
#[test]
fn frame_errors_take_precedence_over_deadline_conversion() {
    let wall = SystemTime::UNIX_EPOCH;
    let now = Instant::now();
    let value = vec![0; WINDOW + 1];
    let ops = [Operation::Put {
        no_evict: false,
        key: Bytes(b"key"),
        value: Bytes(&value),
        expires_at: Some(wall + Duration::from_secs(i64::MAX as u64)),
    }];
    let mut bytes = postcard::to_stdvec(&ops[..]).unwrap();
    let check = |mut data: &[u8], crc, length| {
        let mut table = ByteStore::new(1);
        visit(&mut data, length, crc, &mut Vec::new(), |op| {
            op.replay(&mut table, wall, now)
        })
        .unwrap_err()
    };
    let crc = crc32fast::hash(&bytes);
    assert!(
        check(&bytes, crc, bytes.len())
            .to_string()
            .contains("monotonic clock range")
    );
    bytes.push(0);
    let n = bytes.len();
    let crc = crc32fast::hash(&bytes);
    assert_eq!(
        check(&bytes, crc, n).to_string(),
        codec_error(postcard::Error::DeserializeBadEncoding).to_string()
    );
    assert!(check(&bytes, !crc, n).to_string().contains("checksum"));
    assert_eq!(
        check(&bytes, !crc, n + 1).kind(),
        io::ErrorKind::UnexpectedEof
    );
}

#[cfg(test)]
#[test]
fn buffered_syntax_errors_take_precedence_over_replay_errors() {
    let mut payload = postcard::to_stdvec(&[
        Operation::Delete {
            key: Bytes(b"first"),
        },
        Operation::Delete {
            key: Bytes(b"second"),
        },
    ] as &[WalOp<'_>])
    .unwrap();
    let run = |bytes: &[u8]| {
        let mut calls = 0;
        let error = visit_buffered(bytes, crc32fast::hash(bytes), |_| {
            calls += 1;
            Err(io::Error::other("cannot apply"))
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        error
    };
    assert_eq!(run(&payload).kind(), io::ErrorKind::Other);
    payload.pop();
    assert_eq!(run(&payload).kind(), io::ErrorKind::InvalidData);
}

#[cfg(test)]
#[test]
fn reused_window_only_decodes_bytes_from_the_current_frame() {
    let value = vec![31; 9 * WINDOW + 3];
    let operations: &[WalOp<'_>] = &[
        Operation::Put {
            no_evict: false,
            key: Bytes(b"k"),
            value: Bytes(&value),
            expires_at: None,
        },
        Operation::Delete { key: Bytes(b"end") },
    ];
    let large = postcard::to_stdvec(operations).unwrap();
    let deletes: &[WalOp<'_>] = &[Operation::Delete { key: Bytes(b"end") }];
    let short = postcard::to_stdvec(deletes).unwrap();
    let mut window = Vec::new();
    let mut decode = |bytes: &[u8]| -> io::Result<usize> {
        let mut reader = bytes;
        let mut count = 0;
        visit(
            &mut reader,
            bytes.len(),
            crc32fast::hash(bytes),
            &mut window,
            |_| {
                count += 1;
                Ok(())
            },
        )?;
        Ok(count)
    };
    assert_eq!(decode(&large).unwrap(), 2);
    for payload in [&short[..], &large[..]] {
        let truncated = &payload[..payload.len() - 1];
        assert_eq!(
            decode(truncated).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
    assert_eq!(decode(&short).unwrap(), 1);
    assert_eq!(decode(&large).unwrap(), 2);
}
