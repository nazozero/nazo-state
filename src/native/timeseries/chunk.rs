//! Time-series chunk geometry and Gorilla bit streams. Capacity is metadata;
//! native values store only initialized words, including for an empty chunk.
use super::{Sample, corrupt, read64};
use std::{borrow::Cow, io};

#[derive(Clone, Debug)]
pub struct Chunk<'a> {
    pub compressed: bool,
    /// Redis serialization order: capacity, count, bit cursor, base value,
    /// base timestamp, last timestamp, last delta, last value, leading, trailing.
    pub header: [u64; 10],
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
        header: [u64; 10],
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
    pub fn append(&mut self, (timestamp, value): Sample) -> io::Result<bool> {
        if !self.compressed {
            if self.count() >= self.size() / 16 {
                return Ok(false);
            }
            if self.count() == 0 {
                self.header[4] = timestamp;
            }
            let data = self.data.to_mut();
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
        let data = self.data.to_mut();
        if bytes > data.len() {
            data.resize(bytes, 0);
        }
        let mut bit = self.header[2] as usize;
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
        let mut header = [0u64; 10];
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

// Native chunks normally end on a word boundary, but imported chunks may have
// a shorter final word. Keep those bytes valid without reading or writing past
// the initialized payload, and preserve bits outside the field being changed.
#[inline]
fn word(data: &[u8], at: usize) -> u64 {
    let tail = &data[at..];
    if let Some(bytes) = tail.get(..8) {
        u64::from_le_bytes(bytes.try_into().unwrap())
    } else {
        let mut bytes = [0; 8];
        bytes[..tail.len()].copy_from_slice(tail);
        u64::from_le_bytes(bytes)
    }
}

#[inline]
fn store_word(data: &mut [u8], at: usize, value: u64) {
    let n = (data.len() - at).min(8);
    data[at..at + n].copy_from_slice(&value.to_le_bytes()[..n]);
}

fn write_bits(data: &mut [u8], at: &mut usize, value: u64, width: usize) {
    if width == 0 {
        return;
    }
    let byte_offset = *at % 8;
    if width <= 8 - byte_offset {
        let mask = ((1u16 << width) - 1) as u8;
        let byte = &mut data[*at / 8];
        *byte = (*byte & !(mask << byte_offset)) | ((value as u8 & mask) << byte_offset);
    } else {
        let index = *at / 64 * 8;
        let offset = *at % 64;
        let first = width.min(64 - offset);
        let mask = u64::MAX >> (64 - first);
        let updated = (word(data, index) & !(mask << offset)) | ((value & mask) << offset);
        store_word(data, index, updated);
        if first < width {
            let mask = u64::MAX >> (64 - (width - first));
            let updated = (word(data, index + 8) & !mask) | ((value >> first) & mask);
            store_word(data, index + 8, updated);
        }
    }
    *at += width;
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
    fn read(&mut self, width: usize) -> io::Result<u64> {
        if width > 64
            || self
                .bit
                .checked_add(width as u64)
                .is_none_or(|end| end > self.end)
        {
            return Err(corrupt());
        }
        if width == 0 {
            return Ok(0);
        }
        let byte_offset = self.bit as usize % 8;
        let result = if width <= 8 - byte_offset {
            let mask = ((1u16 << width) - 1) as u8;
            u64::from((self.data[self.bit as usize / 8] >> byte_offset) & mask)
        } else {
            let index = self.bit as usize / 64 * 8;
            let offset = self.bit as usize % 64;
            let first = width.min(64 - offset);
            let low = word(self.data, index) >> offset;
            let value = if first < width {
                low | (word(self.data, index + 8) << first)
            } else {
                low
            };
            value & (u64::MAX >> (64 - width))
        };
        self.bit += width as u64;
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

#[cfg(test)]
mod tests {
    use super::*;

    // The previous byte-at-a-time implementation is an independent oracle for
    // the persisted bit order and for untouched bits surrounding each field.
    fn reference_write(data: &mut [u8], at: &mut usize, mut value: u64, mut width: usize) {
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

    fn reference_read(data: &[u8], mut at: usize, mut width: usize) -> u64 {
        let mut result = 0;
        let mut used = 0;
        while width != 0 {
            let offset = at % 8;
            let n = width.min(8 - offset);
            let mask = ((1u16 << n) - 1) as u8;
            result |= u64::from((data[at / 8] >> offset) & mask) << used;
            at += n;
            used += n;
            width -= n;
        }
        result
    }

    fn reader(data: &[u8], bit: u64, end: u64) -> Samples<'_> {
        Samples {
            data,
            count: 0,
            compressed: true,
            at: 0,
            bit,
            end,
            timestamp: 0,
            delta: 0,
            value: 0,
            trailing: 32,
            block: 0,
        }
    }

    #[test]
    fn word_fields_match_byte_oracle_with_short_tails_and_padding() -> io::Result<()> {
        for start in 0..=128usize {
            for width in 0..=64 {
                for padding in [0, 1, 7] {
                    let bytes = (start + width).div_ceil(8) + padding;
                    let initial: Vec<_> = (0..bytes)
                        .map(|i| (i as u8).wrapping_mul(73).wrapping_add(0xa5))
                        .collect();
                    let mut input = reader(&initial, start as u64, (start + width) as u64);
                    assert_eq!(input.read(width)?, reference_read(&initial, start, width));
                    assert_eq!(input.bit, (start + width) as u64);
                    for value in [0, u64::MAX, 0x8765_4321_fedc_ba09, 0x0123_4567_89ab_cdef] {
                        let mut actual = initial.clone();
                        let mut expected = initial.clone();
                        let mut actual_at = start;
                        let mut expected_at = start;
                        write_bits(&mut actual, &mut actual_at, value, width);
                        reference_write(&mut expected, &mut expected_at, value, width);
                        assert_eq!(actual_at, expected_at);
                        assert_eq!(actual, expected, "start={start}, width={width}");
                        let mut input = reader(&actual, start as u64, actual_at as u64);
                        assert_eq!(input.read(width)?, reference_read(&expected, start, width));
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn rejected_fields_preserve_cursor_and_zero_width_is_empty() -> io::Result<()> {
        let data = [0xa5; 16];
        for (bit, end, width) in [
            (0, 0, 1),
            (8, 8, 1),
            (3, 7, 5),
            (u64::MAX, u64::MAX, 1),
            (0, 128, 65),
        ] {
            let mut input = reader(&data, bit, end);
            assert!(input.read(width).is_err());
            assert_eq!(input.bit, bit);
        }
        let mut input = reader(&[], u64::MAX, u64::MAX);
        assert_eq!(input.read(0)?, 0);
        assert_eq!(input.bit, u64::MAX);
        Ok(())
    }

    #[test]
    fn compressed_fields_keep_extreme_timestamp_and_float_bits() -> io::Result<()> {
        let times = [
            0,
            1,
            2,
            20,
            260,
            65_536,
            1 << 32,
            (1 << 63) + 7,
            u64::MAX - 1,
            u64::MAX,
        ];
        let values = [
            0,
            0x8000_0000_0000_0000,
            1,
            0x0010_0000_0000_0000,
            0x3ff0_0000_0000_0000,
            0x7fef_ffff_ffff_ffff,
            0x7ff0_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0x7ff8_0000_0000_0000,
            0xbff0_0000_0000_0000,
        ];
        let rows: Vec<_> = times
            .into_iter()
            .zip(values)
            .map(|(timestamp, bits)| (timestamp, f64::from_bits(bits)))
            .collect();
        let mut chunk = Chunk::new(48, true);
        for &row in &rows {
            chunk.append_growing(row)?;
        }
        let decoded = chunk
            .samples()
            .map(|row| row.map(|(t, v)| (t, v.to_bits())))
            .collect::<io::Result<Vec<_>>>()?;
        assert_eq!(decoded, times.into_iter().zip(values).collect::<Vec<_>>());
        let imported = Chunk::from_parts(true, chunk.header, Cow::Borrowed(chunk.data()))?;
        assert_eq!(imported.header, chunk.header);
        assert_eq!(imported.data(), chunk.data());
        Ok(())
    }

    #[test]
    fn reordered_upserts_keep_native_sample_bits() -> io::Result<()> {
        use crate::{
            ByteStore,
            native::{
                Native,
                timeseries::{Duplicate, SeriesOptions, SeriesWrite, TimeSeries},
            },
        };
        use std::collections::BTreeMap;

        let store = ByteStore::new(2);
        let db = Native::new(&store);
        let options = SeriesOptions {
            chunk_size: Some(48),
            duplicate: Some(Duplicate::Last),
            ..Default::default()
        };
        db.ts_configure(b"bit-fields", &options, true)?;
        let mut expected = BTreeMap::new();
        for t in (0..80).step_by(4).chain((0..80).rev()) {
            let value = if t % 7 == 0 {
                -0.
            } else {
                f64::from_bits(t * 73 + 1)
            };
            db.ts_add(b"bit-fields", (t, value), &options, None, SeriesWrite::Add)?;
            expected.insert(t, value.to_bits());
        }
        db.ts_read_samples(b"bit-fields", |series| {
            let actual = series
                .samples()
                .map(|row| row.map(|(t, v)| (t, v.to_bits())))
                .collect::<io::Result<BTreeMap<_, _>>>()?;
            assert_eq!(actual, expected);
            Ok(())
        })?;
        let encoded = store.get_owned(b"bit-fields").unwrap();
        assert_eq!(TimeSeries::open(&encoded)?.encode()?, encoded);
        Ok(())
    }
}
