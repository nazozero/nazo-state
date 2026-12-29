//! Single-key counts from the public HYLL representation.
//!
//! A cache miss needs a histogram and a canonical replacement, not a retained
//! array of registers. Mutation/merge decoding remains in the parent module.
use super::{
    Change, DENSE_BYTES, SPARSE_LIMIT, View, encode_owned_string, estimate_histogram, write_dense,
    write_run,
};
use std::io;

impl View<'_> {
    fn visit_canonical(&self, mut visit: impl FnMut(u8, usize)) -> io::Result<()> {
        let mut pending_value = 0;
        let mut pending_count = 0usize;
        self.visit_sparse(|_, value, count, _| {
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
            if size + 16 <= SPARSE_LIMIT {
                let mut output = Vec::with_capacity(size + 16);
                output.extend_from_slice(&self.0[..16]);
                self.visit_canonical(|value, count| {
                    write_run(&mut output, value, count);
                })?;
                output
            } else {
                let mut output = Vec::with_capacity(DENSE_BYTES);
                output.extend_from_slice(&self.0[..16]);
                output[4] = 0;
                output.resize(DENSE_BYTES, 0);
                self.visit_sparse(|start, value, count, _| {
                    if value == 0 {
                        return;
                    }
                    for index in start..start + count {
                        write_dense(&mut output, index, value);
                    }
                })?;
                output
            }
        };
        let count = estimate_histogram(&histogram);
        // An unusual accepted dense state can produce a count whose high bit
        // remains set. Preserve the parent's complete cache write and future
        // refresh decision; do not independently clear the invalid bit.
        output[8..16].copy_from_slice(&count.to_le_bytes());
        Ok((Change::set(encode_owned_string(output)), count))
    }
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
            view.visit_sparse(|_, _, _, _| {})?;
        }
        return Ok((
            Change::Keep,
            u64::from_le_bytes(view.0[8..16].try_into().unwrap()),
        ));
    }
    view.refresh()
}
