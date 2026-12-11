mod parent {
pub(super) fn header(buf: &[u8], cursor: usize, marker: u8) -> Result<Option<(usize, usize)>, &'static str> {
    let Some(prefix) = buf.get(cursor) else {
        return Ok(None);
    };
    if *prefix != marker {
        return Err("expected multibulk command");
    }
    let after = &buf[cursor + 1..];
    // With a 64-bit usize, all accepted headers (at most 17 digits)
    // fit without overflowing. Defer malformed-digit diagnostics until CRLF.
    let mut n: usize = 0;
    let mut valid = true;
    for (i, &b) in after.iter().take(18).enumerate() {
        if b == b'\r' {
            return match after.get(i + 1) {
                None => Ok(None),
                Some(b'\n') if i > 0 && valid => Ok(Some((n, cursor + i + 3))),
                Some(b'\n') => Err("invalid frame length"),
                _ => Err("bad header terminator"),
            };
        }
        let digit = b.wrapping_sub(b'0');
        valid &= digit < 10;
        match n
            .checked_mul(10)
            .and_then(|n| n.checked_add(usize::from(digit.min(9))))
        {
            Some(next) => n = next,
            None => valid = false,
        }
    }
    if after.len() >= 18 {
        Err("invalid frame length")
    } else {
        Ok(None)
    }
}
    #[test]
    fn bounded_headers_keep_all_prefixes_and_stop_before_the_next_frame() {
        for (digits, value) in [
            (b"0".as_slice(), 0_u64),
            (b"4294967295", u64::from(u32::MAX)),
            (b"4294967296", u64::from(u32::MAX) + 1),
            (b"00000000000000042", 42),
            (b"99999999999999999", 99_999_999_999_999_999),
        ] {
            for marker in [b'*', b'$'] {
                let mut wire = b"already consumed\r\n".to_vec();
                let cursor = wire.len();
                wire.push(marker);
                wire.extend_from_slice(digits);
                wire.extend_from_slice(b"\r\n");
                let end = wire.len();
                wire.extend_from_slice(b"$4\r\nNEXT\r\n");
                for split in 0..end {
                    assert_eq!(
                        header(&wire[..split], cursor, marker),
                        Ok(None),
                        "{digits:?}, marker {marker}, split {split}"
                    );
                }
                assert_eq!(
                    header(&wire, cursor, marker),
                    usize::try_from(value)
                        .map(|value| Some((value, end)))
                        .map_err(|_| "invalid frame length")
                );
            }
        }
    }
    #[test]
    fn bounded_headers_preserve_late_digit_errors_and_the_scan_limit() {
        for index in [0, 8, 16] {
            for invalid in [b'/', b':', b'\n', 0, 0xff] {
                let mut wire = b"used$99999999999999999".to_vec();
                let cursor = 4;
                wire[cursor + 1 + index] = invalid;
                for split in cursor..=wire.len() {
                    assert_eq!(header(&wire[..split], cursor, b'$'), Ok(None));
                }
                wire.push(b'\r');
                assert_eq!(header(&wire, cursor, b'$'), Ok(None));
                wire.push(b'X');
                assert_eq!(header(&wire, cursor, b'$'), Err("bad header terminator"));
                *wire.last_mut().unwrap() = b'\n';
                assert_eq!(header(&wire, cursor, b'$'), Err("invalid frame length"));
            }
        }
        // Even eighteen zeroes exceed the syntax limit. A later bad terminator
        // must not replace that error or be interpreted as the next header.
        for digits in [b"000000000000000000", b"999999999999999999"] {
            let mut wire = b"used$".to_vec();
            wire.extend_from_slice(digits);
            for suffix in [b"".as_slice(), b"\r", b"\r\n", b"\rX"] {
                let mut input = wire.clone();
                input.extend_from_slice(suffix);
                assert_eq!(header(&input, 4, b'$'), Err("invalid frame length"));
            }
        }
    }
}
mod candidate {
pub(super) fn header(buf: &[u8], cursor: usize, marker: u8) -> Result<Option<(usize, usize)>, &'static str> {
    let Some(prefix) = buf.get(cursor) else {
        return Ok(None);
    };
    if *prefix != marker {
        return Err("expected multibulk command");
    }
    let after = &buf[cursor + 1..];
    // Eighteen scanned digits, each capped at nine, accumulate at most 10^18 - 1
    // in u64. Accepted headers contain at most seventeen digits. The service's
    // persistence dependency requires 64-bit targets; convert once at CRLF so
    // this decoder would also reject out-of-range lengths on a narrower target.
    // Defer malformed-digit diagnostics until CRLF.
    let mut n = 0_u64;
    let mut valid = true;
    for (i, &b) in after[..after.len().min(18)].iter().enumerate() {
        if b == b'\r' {
            return match after.get(i + 1) {
                None => Ok(None),
                Some(b'\n') if i > 0 && valid => usize::try_from(n)
                    .map(|n| Some((n, cursor + i + 3)))
                    .map_err(|_| "invalid frame length"),
                Some(b'\n') => Err("invalid frame length"),
                _ => Err("bad header terminator"),
            };
        }
        let digit = b.wrapping_sub(b'0');
        valid &= digit < 10;
        n = n * 10 + u64::from(digit.min(9));
    }
    if after.len() >= 18 {
        Err("invalid frame length")
    } else {
        Ok(None)
    }
}
    #[test]
    fn bounded_headers_keep_all_prefixes_and_stop_before_the_next_frame() {
        for (digits, value) in [
            (b"0".as_slice(), 0_u64),
            (b"4294967295", u64::from(u32::MAX)),
            (b"4294967296", u64::from(u32::MAX) + 1),
            (b"00000000000000042", 42),
            (b"99999999999999999", 99_999_999_999_999_999),
        ] {
            for marker in [b'*', b'$'] {
                let mut wire = b"already consumed\r\n".to_vec();
                let cursor = wire.len();
                wire.push(marker);
                wire.extend_from_slice(digits);
                wire.extend_from_slice(b"\r\n");
                let end = wire.len();
                wire.extend_from_slice(b"$4\r\nNEXT\r\n");
                for split in 0..end {
                    assert_eq!(
                        header(&wire[..split], cursor, marker),
                        Ok(None),
                        "{digits:?}, marker {marker}, split {split}"
                    );
                }
                assert_eq!(
                    header(&wire, cursor, marker),
                    usize::try_from(value)
                        .map(|value| Some((value, end)))
                        .map_err(|_| "invalid frame length")
                );
            }
        }
    }
    #[test]
    fn bounded_headers_preserve_late_digit_errors_and_the_scan_limit() {
        for index in [0, 8, 16] {
            for invalid in [b'/', b':', b'\n', 0, 0xff] {
                let mut wire = b"used$99999999999999999".to_vec();
                let cursor = 4;
                wire[cursor + 1 + index] = invalid;
                for split in cursor..=wire.len() {
                    assert_eq!(header(&wire[..split], cursor, b'$'), Ok(None));
                }
                wire.push(b'\r');
                assert_eq!(header(&wire, cursor, b'$'), Ok(None));
                wire.push(b'X');
                assert_eq!(header(&wire, cursor, b'$'), Err("bad header terminator"));
                *wire.last_mut().unwrap() = b'\n';
                assert_eq!(header(&wire, cursor, b'$'), Err("invalid frame length"));
            }
        }
        // Even eighteen zeroes exceed the syntax limit. A later bad terminator
        // must not replace that error or be interpreted as the next header.
        for digits in [b"000000000000000000", b"999999999999999999"] {
            let mut wire = b"used$".to_vec();
            wire.extend_from_slice(digits);
            for suffix in [b"".as_slice(), b"\r", b"\r\n", b"\rX"] {
                let mut input = wire.clone();
                input.extend_from_slice(suffix);
                assert_eq!(header(&input, 4, b'$'), Err("invalid frame length"));
            }
        }
    }
}
#[test]
fn byte_edits_and_fragmented_headers_match_the_parent() {
    let mut observations = 0_u64;
    for marker in [b'*', b'$'] {
        for width in 0..=19 {
            for offset in [0, 7] {
                let mut wire = vec![b'X'; offset];
                wire.push(marker);
                wire.extend(std::iter::repeat_n(b'9', width));
                wire.extend_from_slice(b"\r\n$4\r\nnext\r\n");
                for edit in offset..wire.len() {
                    let saved = wire[edit];
                    for byte in 0..=255_u8 {
                        wire[edit] = byte;
                        for end in 0..=wire.len() {
                            assert_eq!(parent::header(&wire[..end], offset, marker),
                                       candidate::header(&wire[..end], offset, marker),
                                       "width={width}, offset={offset}, edit={edit}, byte={byte}, end={end}");
                            observations += 1;
                        }
                    }
                    wire[edit] = saved;
                }
            }
        }
    }
    eprintln!("differential_observations={observations}");
}
#[test]
fn mixed_numeric_and_binary_headers_match_the_parent() {
    let mut state = 0x51c0_0015_8000_2026_u64;
    let mut byte = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as u8
    };
    for case in 0..100_000 {
        let offset = usize::from(byte() % 9);
        let width = usize::from(byte() % 28);
        let marker = if byte() & 1 == 0 {b'*'} else {b'$'};
        let mut wire = vec![b'X'; offset];
        wire.push(marker);
        for _ in 0..width {
            let b = byte();
            wire.push(if b & 3 != 0 {b'0' + b % 10} else {b});
        }
        wire.extend_from_slice(b"\r\n");
        for end in offset..=wire.len() {
            assert_eq!(parent::header(&wire[..end], offset, marker),
                       candidate::header(&wire[..end], offset, marker),
                       "case={case}, offset={offset}, end={end}, wire={wire:?}");
        }
    }
}
