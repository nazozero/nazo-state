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
