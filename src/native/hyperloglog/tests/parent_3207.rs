//! Frozen single-key PFCOUNT oracle from PR #158 head
//! 3207c15d75d926846fde6d3e368d4de81a4dca3d.
//! Source hyperloglog.rs SHA256:
//! 2116393c4d98a532afe081fade9fc3f59f5179b92fac5a01f04aae41f672c8ee.
//! Decode, estimate, encoded, sigma, tau and the count decision are copied
//! without algorithm changes; visibility and the count wrapper are test-only.
use super::super::{Change, decode_string, encode_owned_string, invalid};
use std::io;
const REGISTERS: usize = 16384;
const WRONG: &str = "WRONGTYPE Key is not a valid HyperLogLog string value.";
const CORRUPT: &str = "INVALIDOBJ Corrupted HLL object detected";

pub(super) struct HyperLogLog {
    pub(super) registers: Vec<u8>,
    pub(super) dense: bool,
    pub(super) header: [u8; 16],
}
impl HyperLogLog {
    pub fn decode(raw: Option<&[u8]>) -> io::Result<Self> {
        let mut header = [0; 16];
        header[..4].copy_from_slice(b"HYLL");
        header[4] = 1;
        header[15] = 128;
        let mut result = Self {
            registers: vec![0; REGISTERS],
            dense: false,
            header,
        };
        let Some(raw) = raw else { return Ok(result) };
        let raw = decode_string(raw).map_err(|_| invalid(WRONG))?;
        if raw.len() < 16 || &raw[..4] != b"HYLL" || raw[4] > 1 || raw[4] == 0 && raw.len() != 12304
        {
            return Err(invalid(WRONG));
        }
        result.header.copy_from_slice(&raw[..16]);
        result.dense = raw[4] == 0;
        if result.dense {
            let raw = &raw[16..];
            for (i, value) in result.registers.iter_mut().enumerate() {
                let bit = i * 6;
                let byte = bit / 8;
                let shift = bit % 8;
                let bits = u16::from(raw[byte])
                    | (u16::from(raw.get(byte + 1).copied().unwrap_or(0)) << 8);
                *value = ((bits >> shift) & 63) as u8;
            }
        } else {
            let mut at = 16;
            let mut index = 0usize;
            while at < raw.len() {
                let byte = raw[at];
                at += 1;
                let (value, count) = if byte & 128 != 0 {
                    (((byte >> 2) & 31) + 1, usize::from(byte & 3) + 1)
                } else if byte & 64 != 0 {
                    let next = *raw.get(at).ok_or_else(|| invalid(CORRUPT))?;
                    at += 1;
                    (0, ((usize::from(byte & 63) << 8) | usize::from(next)) + 1)
                } else {
                    (0, usize::from(byte & 63) + 1)
                };
                let end = index
                    .checked_add(count)
                    .filter(|&end| end <= REGISTERS)
                    .ok_or_else(|| invalid(CORRUPT))?;
                result.registers[index..end].fill(value);
                index = end;
            }
            if index != REGISTERS {
                return Err(invalid(CORRUPT));
            }
        }
        Ok(result)
    }
    pub fn estimate(&self) -> u64 {
        let mut histogram = [0usize; 64];
        for &value in &self.registers {
            histogram[usize::from(value)] += 1
        }
        let m = REGISTERS as f64;
        let mut z = m * tau((m - histogram[51] as f64) / m);
        for count in histogram[1..=50].iter().rev() {
            z = (z + *count as f64) * 0.5
        }
        z += m * sigma(histogram[0] as f64 / m);
        (std::f64::consts::LOG2_E * 0.5 * m * m / z).round() as u64
    }
    pub fn encoded(&self) -> Vec<u8> {
        let mut sparse = Vec::new();
        if !self.dense {
            let mut i = 0;
            while i < REGISTERS {
                let value = self.registers[i];
                let length = self.registers[i..]
                    .iter()
                    .take_while(|&&b| b == value)
                    .count();
                if value == 0 {
                    if length <= 64 {
                        sparse.push((length - 1) as u8)
                    } else {
                        sparse.extend([0x40 | ((length - 1) >> 8) as u8, (length - 1) as u8]);
                    }
                } else {
                    let mut n = length;
                    while n > 0 {
                        let group = n.min(4);
                        sparse.push(0x80 | ((value - 1) << 2) | (group - 1) as u8);
                        n -= group
                    }
                }
                i += length;
            }
        }
        let mut out = self.header.to_vec();
        if !self.dense && sparse.len() + 16 <= 3000 {
            out[4] = 1;
            out.extend(sparse)
        } else {
            out[4] = 0;
            out.resize(12304, 0);
            for (i, &value) in self.registers.iter().enumerate() {
                let bit = i * 6;
                let byte = 16 + bit / 8;
                let shift = bit % 8;
                let packed = u16::from(value) << shift;
                out[byte] |= packed as u8;
                if byte + 1 < out.len() {
                    out[byte + 1] |= (packed >> 8) as u8
                }
            }
        }
        out
    }
}

fn sigma(mut x: f64) -> f64 {
    if x == 1. {
        return f64::INFINITY;
    }
    let mut z = x;
    let mut multiplier = 1.;
    loop {
        x *= x;
        let old = z;
        z += x * multiplier;
        multiplier *= 2.;
        if z == old {
            return z;
        }
    }
}
fn tau(mut x: f64) -> f64 {
    if x == 0. || x == 1. {
        return 0.;
    }
    let mut z = 1. - x;
    let mut multiplier = 1.;
    loop {
        x = x.sqrt();
        let old = z;
        multiplier *= 0.5;
        z -= (1. - x).powi(2) * multiplier;
        if z == old {
            return z / 3.;
        }
    }
}

pub(super) fn count(raw: Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, u64)> {
    let mut sketch = HyperLogLog::decode(raw)?;
    if raw.is_none() {
        return Ok((Change::Keep, 0));
    }
    if sketch.header[15] & 128 == 0 {
        return Ok((
            Change::Keep,
            u64::from_le_bytes(sketch.header[8..16].try_into().unwrap()),
        ));
    }
    let count = sketch.estimate();
    sketch.header[8..16].copy_from_slice(&count.to_le_bytes());
    Ok((Change::set(encode_owned_string(sketch.encoded())), count))
}
