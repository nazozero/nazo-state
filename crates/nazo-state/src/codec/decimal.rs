use super::{Codec, OwnedBytes, private};
use std::io;

/// A signed integer stored as canonical ASCII decimal bytes, compatible with RESP
/// counters. The built-in `i64` codec continues to use eight little-endian bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecimalI64(pub i64);

// Two ASCII digits for each possible remainder modulo 100.
const DECIMAL_PAIRS: [[u8; 2]; 100] = {
    let mut pairs = [[0; 2]; 100];
    let mut i = 0;
    while i < pairs.len() {
        pairs[i] = [b'0' + i as u8 / 10, b'0' + i as u8 % 10];
        i += 1;
    }
    pairs
};

impl DecimalI64 {
    /// Write the canonical digits and optional sign at the end of a caller's buffer.
    #[inline]
    pub fn write_suffix(self, buf: &mut [u8; 20]) -> &[u8] {
        let mut pos = buf.len();
        let mut n = self.0.unsigned_abs();
        while n >= 100 {
            pos -= 2;
            buf[pos..pos + 2].copy_from_slice(&DECIMAL_PAIRS[(n % 100) as usize]);
            n /= 100;
        }
        if n >= 10 {
            pos -= 2;
            buf[pos..pos + 2].copy_from_slice(&DECIMAL_PAIRS[n as usize]);
        } else {
            pos -= 1;
            buf[pos] = b'0' + n as u8;
        }
        if self.0 < 0 {
            pos -= 1;
            buf[pos] = b'-';
        }
        &buf[pos..]
    }
}

/// Stack storage for the variable-width decimal encoding.
pub struct DecimalBytes {
    bytes: [u8; 20],
    start: u8,
}
impl AsRef<[u8]> for DecimalBytes {
    fn as_ref(&self) -> &[u8] {
        &self.bytes[usize::from(self.start)..]
    }
}
impl From<DecimalBytes> for Vec<u8> {
    fn from(value: DecimalBytes) -> Self {
        value.as_ref().to_vec()
    }
}
impl private::Sealed for DecimalBytes {
    const OWNS_BUFFER: bool = false;
}
impl OwnedBytes for DecimalBytes {}

impl Codec for DecimalI64 {
    type Encoded<'a> = DecimalBytes;
    type View<'a> = i64;

    #[inline]
    fn encode(&self) -> io::Result<DecimalBytes> {
        let mut bytes = [0; 20];
        let len = self.write_suffix(&mut bytes).len();
        Ok(DecimalBytes {
            bytes,
            start: (20 - len) as u8,
        })
    }

    #[inline]
    fn into_encoded(self) -> io::Result<impl OwnedBytes> {
        self.encode()
    }

    #[inline]
    fn decode(bytes: &[u8]) -> io::Result<i64> {
        if bytes == b"0" {
            return Ok(0);
        }
        let (negative, digits) = match bytes {
            [b'1'..=b'9', ..] => (false, bytes),
            [b'-', b'1'..=b'9', ..] => (true, &bytes[1..]),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        if digits.len() > 19 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut magnitude = 0_u64;
        for &byte in digits {
            let digit = byte.wrapping_sub(b'0');
            if digit > 9 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            // Even nineteen decimal digits fit u64.
            magnitude = magnitude * 10 + u64::from(digit);
        }
        if negative && magnitude == i64::MIN.unsigned_abs() {
            return Ok(i64::MIN);
        }
        let value = i64::try_from(magnitude).map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(if negative { -value } else { value })
    }
}
