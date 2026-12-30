//! Time-series chunk geometry and Gorilla bit streams. Capacity is metadata;
//! native values store only initialized words, including for an empty chunk.
use super::{Sample, corrupt, read64};
use std::{borrow::Cow, io};

const HEADER_WORDS: usize = 10;

#[derive(Clone, Debug)]
pub struct Chunk<'a> {
    pub compressed: bool,
    /// Redis serialization order: capacity, count, bit cursor, base value,
    /// base timestamp, last timestamp, last delta, last value, leading, trailing.
    pub header: [u64; HEADER_WORDS],
    data: Cow<'a, [u8]>,
}

impl<'a> Chunk<'a> {
    pub fn new(size: u64, compressed: bool) -> Self {
        Self {
            compressed,
            header: [size, 0, 0, 0, 0, 0, 0, 0, 32, 32],
            data: Cow::Owned(Vec::new()),
        }
    }
    pub fn from_parts(
        compressed: bool,
        header: [u64; HEADER_WORDS],
        data: Cow<'a, [u8]>,
    ) -> io::Result<Self> {
        let [size, count, bits, ..] = header;
        if !size.is_multiple_of(8) || size == 0 || data.len() as u64 > size {
            return Err(corrupt());
        }
        if compressed {
            if bits > data.len() as u64 * 8
                || count > bits / 2 + 1
                || header[8] > 32
                || header[9] > 63
                || header[8] + header[9] > 64
            {
                return Err(corrupt());
            }
        } else if count > data.len() as u64 / 16 {
            return Err(corrupt());
        }
        let chunk = Self {
            compressed,
            header,
            data,
        };
        let mut previous = None;
        for row in chunk.samples() {
            let row = row?;
            if previous.is_some_and(|ts| ts >= row.0) {
                return Err(corrupt());
            }
            previous = Some(row.0);
        }
        Ok(chunk)
    }
    pub fn data(&self) -> &[u8] {
        &self.data
    }
    pub fn size(&self) -> u64 {
        self.header[0]
    }
    pub fn count(&self) -> u64 {
        self.header[1]
    }
    pub fn first(&self) -> u64 {
        if self.count() == 0 { 0 } else { self.header[4] }
    }
    pub fn last(&self) -> Option<Sample> {
        if self.count() == 0 {
            return None;
        }
        if self.compressed {
            Some((self.header[5], f64::from_bits(self.header[7])))
        } else {
            let at = (self.count() as usize - 1) * 16;
            Some((
                u64::from_le_bytes(self.data[at..at + 8].try_into().unwrap()),
                f64::from_le_bytes(self.data[at + 8..at + 16].try_into().unwrap()),
            ))
        }
    }
    pub fn samples(&self) -> Samples<'_> {
        Samples {
            data: &self.data,
            count: self.count(),
            compressed: self.compressed,
            at: 0,
            bit: 0,
            end: self.header[2],
            timestamp: self.header[4],
            delta: 0,
            value: self.header[3],
            trailing: 32,
            block: 0,
        }
    }
    // A decoded chunk borrows exactly its initialized bytes. Copy it once
    // with space for the incoming sample instead of growing the copy again.
    fn data_for_append(&mut self, len: usize) -> &mut Vec<u8> {
        if let Cow::Borrowed(data) = self.data
            && len > data.len()
        {
            let mut owned = Vec::with_capacity(len);
            owned.extend_from_slice(data);
            self.data = Cow::Owned(owned);
        }
        self.data.to_mut()
    }
    pub fn append(&mut self, (timestamp, value): Sample) -> io::Result<bool> {
        if !self.compressed {
            if self.count() >= self.size() / 16 {
                return Ok(false);
            }
            if self.count() == 0 {
                self.header[4] = timestamp;
            }
            let data = self.data_for_append(self.data.len() + 16);
            data.extend(timestamp.to_le_bytes());
            data.extend(value.to_bits().to_le_bytes());
            self.header[1] += 1;
            return Ok(true);
        }
        let value = if value.is_nan() {
            0x7ff8_0000_0000_0000
        } else {
            value.to_bits()
        };
        if self.count() == 0 {
            self.header[3] = value;
            self.header[4] = timestamp;
            self.header[5] = timestamp;
            self.header[6] = 0;
            self.header[7] = value;
            self.header[1] = 1;
            return Ok(true);
        }
        let delta = timestamp.wrapping_sub(self.header[5]);
        let change = delta.wrapping_sub(self.header[6]) as i64;
        let mut fields = [(0u64, 0usize); 7];
        let mut used = 0;
        let mut add = |value, width| {
            fields[used] = (value, width);
            used += 1;
        };
        if change == 0 {
            add(0, 1);
        } else {
            let (width, prefix) = [5usize, 8, 11, 15, 32]
                .into_iter()
                .enumerate()
                .find(|(_, n)| (-(1i64 << (n - 1))..(1i64 << (n - 1))).contains(&change))
                .map_or((64, 6), |(i, n)| (n, i + 2));
            add(
                if width == 64 {
                    63
                } else {
                    (1u64 << (prefix - 1)) - 1
                },
                prefix,
            );
            add(change as u64, width);
        }
        let xor = value ^ self.header[7];
        let mut next_window = None;
        if xor == 0 {
            add(0, 1);
        } else {
            let leading = u64::from(xor.leading_zeros().min(31));
            let trailing = u64::from(xor.trailing_zeros());
            let block = 64 - leading - trailing;
            let previous = 64 - self.header[8] - self.header[9];
            add(1, 1);
            if leading >= self.header[8] && trailing >= self.header[9] && 11 + block > previous {
                add(0, 1);
                add(xor >> self.header[9], previous as usize);
            } else {
                add(1, 1);
                add(leading, 5);
                add(block - 1, 6);
                add(xor >> trailing, block as usize);
                next_window = Some((leading, trailing));
            }
        }
        let added: usize = fields[..used].iter().map(|f| f.1).sum();
        let end = self.header[2]
            .checked_add(added as u64)
            .ok_or_else(corrupt)?;
        if end > self.size().checked_mul(8).ok_or_else(corrupt)? {
            return Ok(false);
        }
        let bytes = usize::try_from(end.div_ceil(64) * 8).map_err(|_| corrupt())?;
        let mut bit = self.header[2] as usize;
        let data = self.data_for_append(bytes);
        if bytes > data.len() {
            data.resize(bytes, 0);
        }
        for &(value, width) in &fields[..used] {
            write_bits(data, &mut bit, value, width);
        }
        self.header[2] = end;
        self.header[5] = timestamp;
        self.header[6] = delta;
        self.header[7] = value;
        self.header[1] += 1;
        if let Some((leading, trailing)) = next_window {
            self.header[8] = leading;
            self.header[9] = trailing;
        }
        Ok(true)
    }
    pub fn append_growing(&mut self, sample: Sample) -> io::Result<()> {
        if !self.append(sample)? {
            self.header[0] = self
                .size()
                .checked_add(if self.compressed { 32 } else { 16 })
                .ok_or_else(corrupt)?;
            if !self.append(sample)? {
                return Err(corrupt());
            }
        }
        Ok(())
    }
    pub fn rebuild(&mut self, rows: &[Sample]) -> io::Result<()> {
        let mut rebuilt = Self::new(self.size(), self.compressed);
        for &sample in rows {
            rebuilt.append_growing(sample)?;
        }
        *self = rebuilt;
        Ok(())
    }
    pub fn split(&mut self) -> io::Result<Self> {
        let rows = self.samples().collect::<io::Result<Vec<_>>>()?;
        let at = rows.len().div_ceil(2);
        let mut right = Self::new(self.size(), self.compressed);
        self.rebuild(&rows[..at])?;
        for &row in &rows[at..] {
            right.append_growing(row)?;
        }
        if self.compressed {
            self.trim_capacity();
            right.trim_capacity();
        } else {
            self.header[0] = at as u64 * 16;
            right.header[0] = (rows.len() - at) as u64 * 16;
        }
        Ok(right)
    }
    fn trim_capacity(&mut self) {
        let excess = (self.size() * 8 - self.header[2]) / 8;
        if excess > 1 {
            let mut size = self.size() - excess + 1;
            size += 8 - size % 8;
            self.header[0] = size;
        }
    }
    // Each chunk carries its own header and a length-prefixed byte string.
    pub(super) const fn framing_bytes(compressed: bool) -> usize {
        let words = if compressed { HEADER_WORDS } else { 3 };
        words * size_of::<u64>() + size_of::<u32>()
    }

    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        if self.compressed {
            for value in self.header {
                out.extend(value.to_le_bytes());
            }
        } else {
            for value in [self.size(), self.count(), self.first()] {
                out.extend(value.to_le_bytes());
            }
        }
        super::append(out, &self.data)
    }
    pub(super) fn decode(compressed: bool, input: &mut &'a [u8]) -> io::Result<Self> {
        let mut header = [0u64; HEADER_WORDS];
        if compressed {
            for value in &mut header {
                *value = read64(input)?;
            }
        } else {
            header[0] = read64(input)?;
            header[1] = read64(input)?;
            header[4] = read64(input)?;
        }
        let data = super::bytes(input)?;
        if header[0] == 0 || header[1] > usize::MAX as u64 || header[0] < data.len() as u64 {
            return Err(corrupt());
        }
        if compressed {
            if header[2] > data.len() as u64 * 8
                || header[1] > header[2] / 2 + 1
                || header[8] > 32
                || header[9] > 63
                || header[8] + header[9] > 64
            {
                return Err(corrupt());
            }
        } else if header[1] > data.len() as u64 / 16 {
            return Err(corrupt());
        }
        Ok(Self {
            compressed,
            header,
            data: Cow::Borrowed(data),
        })
    }
}

fn write_bits(data: &mut [u8], at: &mut usize, mut value: u64, mut width: usize) {
    while width != 0 {
        let offset = *at % 8;
        let n = width.min(8 - offset);
        let mask = ((1u16 << n) - 1) as u8;
        let byte = &mut data[*at / 8];
        *byte = (*byte & !(mask << offset)) | ((value as u8 & mask) << offset);
        value >>= n;
        width -= n;
        *at += n;
    }
}

pub struct Samples<'a> {
    data: &'a [u8],
    count: u64,
    compressed: bool,
    at: u64,
    bit: u64,
    end: u64,
    timestamp: u64,
    delta: u64,
    value: u64,
    trailing: usize,
    block: usize,
}
impl Samples<'_> {
    fn read(&mut self, mut width: usize) -> io::Result<u64> {
        if width > 64
            || self
                .bit
                .checked_add(width as u64)
                .is_none_or(|end| end > self.end)
        {
            return Err(corrupt());
        }
        let mut result = 0;
        let mut used = 0;
        while width != 0 {
            let offset = self.bit as usize % 8;
            let n = width.min(8 - offset);
            let mask = ((1u16 << n) - 1) as u8;
            result |= u64::from((self.data[self.bit as usize / 8] >> offset) & mask) << used;
            self.bit += n as u64;
            used += n;
            width -= n;
        }
        Ok(result)
    }
    fn row(&mut self) -> io::Result<Sample> {
        if !self.compressed {
            let at = (self.at as usize - 1) * 16;
            let raw = self.data.get(at..at + 16).ok_or_else(corrupt)?;
            return Ok((
                u64::from_le_bytes(raw[..8].try_into().unwrap()),
                f64::from_le_bytes(raw[8..].try_into().unwrap()),
            ));
        }
        if self.at > 1 {
            if self.read(1)? != 0 {
                let mut width = 64;
                for n in [5, 8, 11, 15, 32] {
                    if self.read(1)? == 0 {
                        width = n;
                        break;
                    }
                }
                let value = self.read(width)?;
                let signed = if width == 64 {
                    value
                } else {
                    ((value << (64 - width)) as i64 >> (64 - width)) as u64
                };
                self.delta = self.delta.wrapping_add(signed);
            }
            self.timestamp = self.timestamp.wrapping_add(self.delta);
            if self.read(1)? != 0 {
                if self.read(1)? != 0 {
                    let leading = self.read(5)? as usize;
                    self.block = self.read(6)? as usize + 1;
                    self.trailing = 64usize
                        .checked_sub(leading + self.block)
                        .ok_or_else(corrupt)?;
                }
                if self.block == 0 || self.trailing >= 64 {
                    return Err(corrupt());
                }
                self.value ^= self.read(self.block)? << self.trailing;
            }
        }
        Ok((self.timestamp, f64::from_bits(self.value)))
    }
}
impl Iterator for Samples<'_> {
    type Item = io::Result<Sample>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.at == self.count {
            return None;
        }
        self.at += 1;
        Some(self.row())
    }
}
