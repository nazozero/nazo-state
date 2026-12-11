#![crate_type="lib"]
#[unsafe(no_mangle)]
pub fn header(buf: &[u8], cursor: usize, marker: u8) -> Result<Option<(usize, usize)>, &'static str> {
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
