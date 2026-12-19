//! Single-key counts from the public HYLL representation.
//!
//! A cache miss needs a histogram and a canonical replacement, not a retained
//! array of registers. Mutation/merge decoding remains in the parent module.
use super::{
    CORRUPT, Change, REGISTERS, WRONG, decode_string, encode_owned_string, invalid, sigma, tau,
};
use std::io;

struct View<'a>(&'a [u8]);

impl<'a> View<'a> {
    fn open(raw: &'a [u8]) -> io::Result<Self> {
        let raw = decode_string(raw).map_err(|_| invalid(WRONG))?;
        if raw.len() < 16 || &raw[..4] != b"HYLL" || raw[4] > 1 || raw[4] == 0 && raw.len() != 12304
        {
            return Err(invalid(WRONG));
        }
        Ok(Self(raw))
    }

    fn visit_sparse(&self, mut visit: impl FnMut(usize, u8, usize)) -> io::Result<()> {
        let mut at = 16;
        let mut index = 0usize;
        while at < self.0.len() {
            let byte = self.0[at];
            at += 1;
            let (value, count) = if byte & 128 != 0 {
                (((byte >> 2) & 31) + 1, usize::from(byte & 3) + 1)
            } else if byte & 64 != 0 {
                let next = *self.0.get(at).ok_or_else(|| invalid(CORRUPT))?;
                at += 1;
                (0, ((usize::from(byte & 63) << 8) | usize::from(next)) + 1)
            } else {
                (0, usize::from(byte & 63) + 1)
            };
            let end = index
                .checked_add(count)
                .filter(|&end| end <= REGISTERS)
                .ok_or_else(|| invalid(CORRUPT))?;
            visit(index, value, count);
            index = end;
        }
        if index != REGISTERS {
            return Err(invalid(CORRUPT));
        }
        Ok(())
    }

    fn visit_canonical(&self, mut visit: impl FnMut(u8, usize)) -> io::Result<()> {
        let mut pending_value = 0;
        let mut pending_count = 0usize;
        self.visit_sparse(|_, value, count| {
            if pending_count != 0 && value != pending_value {
                visit(pending_value, pending_count);
                pending_count = 0;
            }
            pending_value = value;
            pending_count += count;
        })?;
        if pending_count != 0 {
            visit(pending_value, pending_count);
        }
        Ok(())
    }

    fn refresh(&self) -> io::Result<(Change<Vec<u8>>, u64)> {
        let mut histogram = [0usize; 64];
        let mut output = if self.0[4] == 0 {
            // Three bytes contain exactly four six-bit registers. Every bit
            // belongs to one register; copying the dense body is identical to
            // the parent's decode-and-repack, including ranks 52 through 63.
            for &[a, b, c] in self.0[16..].as_chunks::<3>().0 {
                histogram[usize::from(a & 63)] += 1;
                histogram[usize::from((a >> 6) | ((b & 15) << 2))] += 1;
                histogram[usize::from((b >> 4) | ((c & 3) << 4))] += 1;
                histogram[usize::from(c >> 2)] += 1;
            }
            self.0.to_vec()
        } else {
            let mut size = 0usize;
            self.visit_canonical(|value, count| {
                histogram[usize::from(value)] += count;
                size += if value == 0 {
                    if count <= 64 { 1 } else { 2 }
                } else {
                    count.div_ceil(4)
                };
            })?;
            // The first pass has validated the complete immutable input. The
            // threshold uses canonical bytes, never the source opcode count.
            // No register array or discarded sparse output is allocated.
            if size + 16 <= 3000 {
                let mut output = Vec::with_capacity(size + 16);
                output.extend_from_slice(&self.0[..16]);
                self.visit_canonical(|value, count| {
                    if value == 0 {
                        if count <= 64 {
                            output.push((count - 1) as u8);
                        } else {
                            output.extend([0x40 | ((count - 1) >> 8) as u8, (count - 1) as u8]);
                        }
                    } else {
                        let mut remaining = count;
                        while remaining != 0 {
                            let group = remaining.min(4);
                            output.push(0x80 | ((value - 1) << 2) | (group - 1) as u8);
                            remaining -= group;
                        }
                    }
                })?;
                output
            } else {
                let mut output = Vec::with_capacity(12304);
                output.extend_from_slice(&self.0[..16]);
                output[4] = 0;
                output.resize(12304, 0);
                self.visit_sparse(|start, value, count| {
                    if value == 0 {
                        return;
                    }
                    for index in start..start + count {
                        let bit = index * 6;
                        let byte = 16 + bit / 8;
                        let packed = u16::from(value) << (bit % 8);
                        output[byte] |= packed as u8;
                        if byte + 1 < output.len() {
                            output[byte + 1] |= (packed >> 8) as u8;
                        }
                    }
                })?;
                output
            }
        };
        let count = estimate(&histogram);
        // An unusual accepted dense state can produce a count whose high bit
        // remains set. Preserve the parent's complete cache write and future
        // refresh decision; do not independently clear the invalid bit.
        output[8..16].copy_from_slice(&count.to_le_bytes());
        Ok((Change::set(encode_owned_string(output)), count))
    }
}

fn estimate(histogram: &[usize; 64]) -> u64 {
    // Keep the public HyperLogLog::estimate body unchanged for mutation/merge
    // callers. This is its exact arithmetic tail, with the same sigma/tau and
    // floating-point operation order, checked against the frozen parent oracle.
    let m = REGISTERS as f64;
    let mut z = m * tau((m - histogram[51] as f64) / m);
    for count in histogram[1..=50].iter().rev() {
        z = (z + *count as f64) * 0.5
    }
    z += m * sigma(histogram[0] as f64 / m);
    (std::f64::consts::LOG2_E * 0.5 * m * m / z).round() as u64
}

pub(super) fn read(raw: Option<&[u8]>) -> io::Result<(Change<Vec<u8>>, u64)> {
    let Some(raw) = raw else {
        return Ok((Change::Keep, 0));
    };
    let view = View::open(raw)?;
    if view.0[15] & 128 == 0 {
        // Cached sparse objects still need complete validation, but remain
        // byte-for-byte unchanged even if their representation is nonminimal.
        if view.0[4] == 1 {
            view.visit_sparse(|_, _, _| {})?;
        }
        return Ok((
            Change::Keep,
            u64::from_le_bytes(view.0[8..16].try_into().unwrap()),
        ));
    }
    view.refresh()
}
