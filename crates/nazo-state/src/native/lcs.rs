use super::{Native, NativeBackend, decode_string, invalid};
use std::io;

#[derive(Clone, Copy)]
pub struct LcsOptions {
    pub length_only: bool,
    pub indexes: bool,
    pub minimum_match_length: usize,
    pub max_temporary_bytes: usize,
}
impl Default for LcsOptions {
    fn default() -> Self {
        Self {
            length_only: false,
            indexes: false,
            minimum_match_length: 0,
            max_temporary_bytes: 512 * 1024 * 1024,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct LcsMatch {
    pub first: (usize, usize),
    pub second: (usize, usize),
}
#[derive(Debug, PartialEq, Eq)]
pub struct LcsResult {
    pub length: usize,
    pub sequence: Vec<u8>,
    pub matches: Vec<LcsMatch>,
}

impl<B: NativeBackend> Native<B> {
    /// Read both strings under one snapshot and compute their longest common subsequence.
    pub fn lcs(&self, first: &[u8], second: &[u8], options: LcsOptions) -> io::Result<LcsResult> {
        self.0.native_read_many(&[first, second], |entries| {
            let strings = lcs_strings(entries)?;
            longest_common_subsequence(strings[0], strings[1], options)
        })?
    }
}

pub fn lcs_strings<'a>(entries: &[Option<&'a [u8]>]) -> io::Result<[&'a [u8]; 2]> {
    let decode = |entry: Option<&'a [u8]>| {
        entry
            .map(decode_string)
            .transpose()
            .map(|value| value.unwrap_or_default())
            .map_err(|_| invalid("ERR The specified keys must contain string values"))
    };
    Ok([decode(entries[0])?, decode(entries[1])?])
}

pub fn longest_common_subsequence(
    first: &[u8],
    second: &[u8],
    options: LcsOptions,
) -> io::Result<LcsResult> {
    if options.length_only && options.indexes {
        return Err(invalid(
            "ERR If you want both the length and indexes, please just use IDX.",
        ));
    }
    if first.len() >= u32::MAX as usize - 1 || second.len() >= u32::MAX as usize - 1 {
        return Err(invalid("ERR String too long for LCS"));
    }
    let columns = second.len() + 1;
    let count = (first.len() + 1)
        .checked_mul(columns)
        .filter(|size| size.checked_mul(4).is_some())
        .ok_or_else(|| {
            invalid("ERR Insufficient memory, failed allocating transient memory for LCS")
        })?;
    if count * 4 > options.max_temporary_bytes {
        return Err(invalid(
            "ERR Insufficient memory, transient memory for LCS exceeds proto-max-bulk-len",
        ));
    }
    // Keep the same admission limit. LEN needs only the previous and current rows.
    let cells = if options.length_only {
        count.min(2 * columns)
    } else {
        count
    };
    let mut table = Vec::<u32>::new();
    table.try_reserve_exact(cells).map_err(|_| {
        invalid("ERR Insufficient memory, failed allocating transient memory for LCS")
    })?;
    table.resize(cells, 0);
    let mut prev = 0;
    for &left in first {
        let row = if options.length_only {
            columns - prev
        } else {
            prev + columns
        };
        // LEN swaps the two rows. Traceback advances through the table.
        // Split once per row so the inner loop only walks adjacent cells.
        let (before, after) = table.split_at_mut(row.max(prev));
        let (up, current) = if row == 0 {
            (&after[..columns], &mut before[..columns])
        } else {
            (&before[prev..row], &mut after[..columns])
        };
        let mut last = 0;
        for ((&right, &[diagonal, above]), cell) in
            second.iter().zip(up.array_windows()).zip(&mut current[1..])
        {
            last = last.max(if left == right { diagonal + 1 } else { above });
            *cell = last;
        }
        prev = row;
    }
    let length = table[prev + second.len()] as usize;
    let mut result = LcsResult {
        length,
        sequence: Vec::new(),
        matches: Vec::new(),
    };
    if options.length_only {
        return Ok(result);
    }
    result.sequence.reserve(length);
    let (mut i, mut j) = (first.len(), second.len());
    let mut current: Option<LcsMatch> = None;
    while i != 0 && j != 0 {
        if first[i - 1] == second[j - 1] {
            result.sequence.push(first[i - 1]);
            match &mut current {
                Some(range) => {
                    range.first.0 = i - 1;
                    range.second.0 = j - 1;
                }
                None => {
                    current = Some(LcsMatch {
                        first: (i - 1, i - 1),
                        second: (j - 1, j - 1),
                    })
                }
            }
            i -= 1;
            j -= 1;
        } else {
            append_match(&mut result, &mut current, options);
            if table[(i - 1) * columns + j] > table[i * columns + j - 1] {
                i -= 1;
            } else {
                j -= 1;
            }
        }
    }
    append_match(&mut result, &mut current, options);
    result.sequence.reverse();
    Ok(result)
}

fn append_match(result: &mut LcsResult, current: &mut Option<LcsMatch>, options: LcsOptions) {
    if let Some(range) = current.take()
        && options.indexes
        && range.first.1 - range.first.0 + 1 >= options.minimum_match_length
    {
        result.matches.push(range);
    }
}
