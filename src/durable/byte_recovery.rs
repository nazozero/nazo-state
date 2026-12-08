//! Postcard represents a byte sequence and a byte slice with the same length
//! prefix and payload. Borrow complete frames that fit the input window. For
//! larger frames, replay complete operations into the opener's private table.
use super::*;
use std::io::Read;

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

/// Check the entire frame and its exact ending before handing out operations.
pub(super) fn read_buffered<'a>(
    reader: &mut dyn Read,
    length: usize,
    checksum: u32,
    window: &'a mut Vec<u8>,
) -> io::Result<impl Iterator<Item = BorrowedOperation<'a>>> {
    window.resize(length, 0);
    reader.read_exact(window)?;
    if crc32fast::hash(window) != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    let (count, mut suffix) = postcard::take_from_bytes::<usize>(window).map_err(codec_error)?;
    let first = if count == 0 {
        None
    } else {
        let (op, rest) =
            postcard::take_from_bytes::<BorrowedOperation>(suffix).map_err(codec_error)?;
        suffix = rest;
        Some(op)
    };
    let mut check = suffix;
    for _ in 1..count {
        let (_, rest) =
            postcard::take_from_bytes::<BorrowedOperation>(check).map_err(codec_error)?;
        check = rest;
    }
    if !check.is_empty() {
        return Err(invalid("incomplete journal transaction"));
    }
    // The immutable suffix was checked above. Revisit its fields in order
    // without allocating or retaining a descriptor per operation.
    Ok(first.into_iter().chain((1..count).map(move |_| {
        let (op, rest) = postcard::take_from_bytes(suffix).expect("validated immutable frame");
        suffix = rest;
        op
    })))
}

pub(super) fn visit(
    reader: &mut dyn Read,
    mut remaining: usize,
    checksum: u32,
    window: &mut Vec<u8>,
    mut apply: impl FnMut(BorrowedOperation<'_>) -> io::Result<()>,
) -> io::Result<()> {
    if remaining <= WINDOW {
        for op in read_buffered(reader, remaining, checksum, window)? {
            apply(op)?;
        }
        return Ok(());
    }
    window.clear();
    let mut crc = crc32fast::Hasher::new();
    let mut left = None;
    let mut decode_error = None;
    let mut replay_error = None;
    while remaining > 0 {
        let old = window.len();
        let n = remaining.min(WINDOW);
        window.resize(old + n, 0);
        let next = &mut window[old..];
        reader.read_exact(next)?;
        crc.update(next);
        remaining -= n;
        if decode_error.is_none() {
            // No caller can observe this table until open succeeds. A rejected
            // frame discards the whole table. Keep the original error priority
            // (I/O, checksum, syntax, then deadline conversion).
            let decoded = decode_available(window, &mut left, &mut |op| {
                if replay_error.is_none() {
                    replay_error = apply(op).err();
                }
            });
            match decoded {
                Ok(used) => {
                    window.drain(..used);
                }
                Err(error) => {
                    decode_error = Some(error);
                }
            }
        }
        if decode_error.is_some() {
            window.clear();
        }
    }
    if crc.finalize() != checksum {
        return Err(invalid("journal frame checksum mismatch"));
    }
    if let Some(error) = decode_error {
        return Err(codec_error(error));
    }
    if left != Some(0) || !window.is_empty() {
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
