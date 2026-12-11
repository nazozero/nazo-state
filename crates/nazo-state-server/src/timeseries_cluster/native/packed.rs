//! Lossless query-result blocks. This does not change the stored TS format.
//!
//! Timestamps use wrapping delta-of-delta; float values use their exact bits.
//! A token contains a timestamp-change flag and a byte-sized XOR window.
//! Repeated delta/value pairs use a run token. The encoder measures the exact
//! RESP size without allocating and emits this form only when it is smaller
//! than the unchanged raw bulk block.
use super::{QueryBudget, Sample, array, bytes, error, resp};
use crate::resp_codec::Frame;
use std::io;

const CODEC: &[u8] = b"dxr1";
const PREFIX: &[u8] = b"*2\r\n$4\r\ndxr1\r\n";
const HEADER_BYTES: usize = 24;

fn invalid() -> io::Error {
    error("ERR Invalid native shard sample block")
}
fn check_deadline() -> io::Result<()> {
    crate::timeseries_cluster::check_deadline()
}
fn zigzag(value: u64) -> u64 {
    (value << 1) ^ 0u64.wrapping_sub(value >> 63)
}
fn unzigzag(value: u64) -> u64 {
    (value >> 1) ^ 0u64.wrapping_sub(value & 1)
}
fn varint_size(value: u64) -> usize {
    (64 - value.leading_zeros()).max(1).div_ceil(7) as usize
}
fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}
fn window(xor: u64) -> (u8, usize, usize) {
    if xor == 0 {
        return (0, 0, 0);
    }
    let trailing = xor.trailing_zeros() as usize / 8;
    let width = 8 - xor.leading_zeros() as usize / 8 - trailing;
    (((trailing << 4) | width) as u8, trailing, width)
}
fn bulk_size(bytes: usize) -> usize {
    bytes + bytes.checked_ilog10().map_or(1, |n| n as usize + 1) + 5
}

enum Token {
    Repeat(u64),
    Change { timestamp: u64, xor: u64 },
}
impl Token {
    fn size(&self) -> usize {
        match *self {
            Self::Repeat(count) => 1 + varint_size(count),
            Self::Change { timestamp, xor } => {
                1 + if timestamp == 0 {
                    0
                } else {
                    varint_size(zigzag(timestamp))
                } + window(xor).2
            }
        }
    }
    fn write(&self, out: &mut Vec<u8>) {
        match *self {
            Self::Repeat(count) => {
                out.push(0);
                write_varint(out, count);
            }
            Self::Change { timestamp, xor } => {
                let (descriptor, trailing, width) = window(xor);
                out.push(descriptor | if timestamp == 0 { 0 } else { 128 });
                if timestamp != 0 {
                    write_varint(out, zigzag(timestamp));
                }
                out.extend_from_slice(&xor.to_le_bytes()[trailing..trailing + width]);
            }
        }
    }
}

struct Tokens<'a> {
    samples: &'a [Sample],
    at: usize,
    timestamp: u64,
    delta: u64,
    bits: u64,
}
impl<'a> Tokens<'a> {
    fn new(samples: &'a [Sample]) -> Self {
        Self {
            samples,
            at: 1,
            timestamp: samples[0].0,
            delta: 0,
            bits: samples[0].1.to_bits(),
        }
    }
    fn next(&mut self) -> io::Result<Option<Token>> {
        if self.at == self.samples.len() {
            return Ok(None);
        }
        if self.at.is_multiple_of(1024) {
            check_deadline()?;
        }
        let (timestamp, value) = self.samples[self.at];
        let delta = timestamp.wrapping_sub(self.timestamp);
        let change = delta.wrapping_sub(self.delta);
        let bits = value.to_bits();
        let xor = bits ^ self.bits;
        self.timestamp = timestamp;
        self.delta = delta;
        self.bits = bits;
        self.at += 1;
        if change != 0 || xor != 0 {
            return Ok(Some(Token::Change {
                timestamp: change,
                xor,
            }));
        }
        let mut count = 1u64;
        while self.at < self.samples.len() {
            if self.at.is_multiple_of(1024) {
                check_deadline()?;
            }
            let (timestamp, value) = self.samples[self.at];
            if timestamp != self.timestamp.wrapping_add(self.delta) || value.to_bits() != self.bits
            {
                break;
            }
            self.timestamp = timestamp;
            self.at += 1;
            count += 1;
        }
        Ok(Some(Token::Repeat(count)))
    }
}

fn measured_size(samples: &[Sample], raw_frame: usize) -> io::Result<Option<usize>> {
    if samples.is_empty() || PREFIX.len() + bulk_size(HEADER_BYTES) >= raw_frame {
        return Ok(None);
    }
    check_deadline()?;
    let mut size = HEADER_BYTES;
    let mut tokens = Tokens::new(samples);
    while let Some(token) = tokens.next()? {
        size = size.checked_add(token.size()).ok_or_else(invalid)?;
        // Subsequent tokens cannot reduce the size already observed.
        if PREFIX.len() + bulk_size(size) >= raw_frame {
            return Ok(None);
        }
    }
    check_deadline()?;
    Ok(Some(size))
}
fn write_payload(out: &mut Vec<u8>, samples: &[Sample]) -> io::Result<()> {
    check_deadline()?;
    out.extend_from_slice(&(samples.len() as u64).to_le_bytes());
    out.extend_from_slice(&samples[0].0.to_le_bytes());
    out.extend_from_slice(&samples[0].1.to_bits().to_le_bytes());
    let mut tokens = Tokens::new(samples);
    while let Some(token) = tokens.next()? {
        token.write(out);
    }
    check_deadline()
}

pub(super) fn emit_if_smaller(out: &mut Vec<u8>, samples: &[Sample]) -> io::Result<bool> {
    let raw_bytes = samples.len().checked_mul(16).ok_or_else(invalid)?;
    if raw_bytes > resp::MAX_BULK {
        return Err(error("ERR reply exceeds service limit"));
    }
    let Some(size) = measured_size(samples, bulk_size(raw_bytes))? else {
        return Ok(false);
    };
    super::room(out, PREFIX.len() + bulk_size(size))?;
    out.extend_from_slice(PREFIX);
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'$', size as i64));
    let start = out.len();
    write_payload(out, samples)?;
    debug_assert_eq!(out.len() - start, size);
    out.extend_from_slice(b"\r\n");
    Ok(true)
}

struct Input<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl<'a> Input<'a> {
    fn take(&mut self, length: usize) -> io::Result<&'a [u8]> {
        let end = self.at.checked_add(length).ok_or_else(invalid)?;
        let bytes = self.bytes.get(self.at..end).ok_or_else(invalid)?;
        self.at = end;
        Ok(bytes)
    }
    fn word(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn varint(&mut self) -> io::Result<u64> {
        let mut value = 0;
        for index in 0..10 {
            let byte = self.take(1)?[0];
            if index == 9 && byte > 1 {
                return Err(invalid());
            }
            value |= u64::from(byte & 127) << (index * 7);
            if byte & 128 == 0 {
                if index != 0 && byte == 0 {
                    return Err(invalid());
                }
                return Ok(value);
            }
        }
        Err(invalid())
    }
}

fn decode_payload(data: &[u8], budget: &mut QueryBudget) -> io::Result<Vec<Sample>> {
    check_deadline()?;
    let mut input = Input { bytes: data, at: 0 };
    let count = usize::try_from(input.word()?).map_err(|_| invalid())?;
    let retained = count.checked_mul(16).ok_or_else(invalid)?;
    if count == 0 || retained > resp::MAX_BULK {
        return Err(invalid());
    }
    let mut timestamp = input.word()?;
    let mut bits = input.word()?;
    // Runs can be much smaller than their decoded representation. Charge the
    // declared retained bytes before any Vec allocation or sample expansion.
    budget.charge(retained)?;
    let mut result = Vec::with_capacity(count);
    result.push((timestamp, f64::from_bits(bits)));
    let mut delta = 0u64;
    while result.len() < count {
        if result.len().is_multiple_of(1024) {
            check_deadline()?;
        }
        let control = input.take(1)?[0];
        if control == 0 {
            let length = usize::try_from(input.varint()?).map_err(|_| invalid())?;
            if length == 0 || length > count - result.len() {
                return Err(invalid());
            }
            for _ in 0..length {
                if result.len().is_multiple_of(1024) {
                    check_deadline()?;
                }
                timestamp = timestamp.wrapping_add(delta);
                result.push((timestamp, f64::from_bits(bits)));
            }
        } else {
            if control & 128 != 0 {
                let change = input.varint()?;
                if change == 0 {
                    return Err(invalid());
                }
                delta = delta.wrapping_add(unzigzag(change));
            }
            timestamp = timestamp.wrapping_add(delta);
            let descriptor = control & 127;
            if descriptor != 0 {
                let trailing = usize::from(descriptor >> 4);
                let width = usize::from(descriptor & 15);
                if width == 0 || width > 8 || trailing + width > 8 {
                    return Err(invalid());
                }
                let bytes = input.take(width)?;
                if bytes[0] == 0 || bytes[width - 1] == 0 {
                    return Err(invalid());
                }
                let mut xor = [0; 8];
                xor[trailing..trailing + width].copy_from_slice(bytes);
                bits ^= u64::from_le_bytes(xor);
            }
            result.push((timestamp, f64::from_bits(bits)));
        }
    }
    if input.at != data.len() {
        return Err(invalid());
    }
    check_deadline()?;
    Ok(result)
}

pub(super) fn parse(frame: Frame<'_>, budget: &mut QueryBudget) -> io::Result<Vec<Sample>> {
    let mut fields = array(frame)?.into_iter();
    if bytes(fields.next().ok_or_else(invalid)?)? != CODEC {
        return Err(invalid());
    }
    let payload = bytes(fields.next().ok_or_else(invalid)?)?;
    if fields.next().is_some() {
        return Err(invalid());
    }
    decode_payload(payload, budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resp_codec::{Decoder, Limits, RespVersion};
    use std::time::{Duration, Instant};

    fn bits(rows: &[Sample]) -> Vec<(u64, u64)> {
        rows.iter().map(|&(t, v)| (t, v.to_bits())).collect()
    }
    fn payload(rows: &[Sample]) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_payload(&mut bytes, rows).unwrap();
        bytes
    }
    fn roundtrip(rows: &[Sample]) {
        let data = payload(rows);
        let mut budget = QueryBudget::default();
        let decoded = decode_payload(&data, &mut budget).unwrap();
        assert_eq!(bits(&decoded), bits(rows));
        assert_eq!(budget.0, rows.len() * 16);
    }

    #[test]
    fn fixed_wire_vectors_define_delta_runs_and_exact_xor_windows() {
        let rows = [(10, 1.), (13, 1.), (16, 1.), (19, 1.)];
        let mut expected = Vec::new();
        expected.extend_from_slice(&4u64.to_le_bytes());
        expected.extend_from_slice(&10u64.to_le_bytes());
        expected.extend_from_slice(&1f64.to_bits().to_le_bytes());
        expected.extend_from_slice(&[128, 6, 0, 2]);
        assert_eq!(payload(&rows), expected);
        roundtrip(&rows);

        let rows = [
            (0, 0.),
            (0, f64::from_bits(1 << 24)),
            (0, f64::from_bits(1 << 24)),
        ];
        let data = payload(&rows);
        assert_eq!(&data[24..], &[0x31, 1, 0, 1]);
        roundtrip(&rows);
        assert_eq!(zigzag(1 << 63), u64::MAX);
        assert_eq!(unzigzag(u64::MAX), 1 << 63);
    }

    #[test]
    fn packed_samples_keep_all_float_bits_order_and_timestamp_wraps() {
        let values = [
            0,
            1,
            1 << 63,
            u64::MAX,
            0x7ff0_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0x7ff0_0000_0000_0001,
            0xfff8_1234_5678_9abc,
            1.2345678901234567f64.to_bits(),
        ];
        let timestamps = [
            0,
            1,
            (1 << 53) - 1,
            1 << 53,
            (1 << 53) + 1,
            i64::MAX as u64,
            1 << 63,
            u64::MAX,
        ];
        let mut rows: Vec<_> = timestamps
            .into_iter()
            .flat_map(|t| values.into_iter().map(move |v| (t, f64::from_bits(v))))
            .collect();
        roundtrip(&rows);
        rows.reverse();
        roundtrip(&rows);
        let rows: Vec<_> = (0..4097u64)
            .map(|i| {
                (
                    (u64::MAX - 1000).wrapping_add(i.wrapping_mul(7)),
                    f64::from_bits(0xfff0_0000_0000_0001),
                )
            })
            .collect();
        assert!(payload(&rows).len() < 40);
        roundtrip(&rows);
    }

    #[test]
    fn every_xor_byte_window_and_varint_boundary_roundtrips() {
        let changes = [
            0,
            1,
            63,
            64,
            127,
            128,
            8191,
            8192,
            1 << 31,
            1 << 62,
            1 << 63,
            u64::MAX - 1,
            u64::MAX,
        ];
        for trailing in 0..8 {
            for width in 1..=8 - trailing {
                let xor = (0x81u64 | (0x81u64 << ((width - 1) * 8))) << (trailing * 8);
                let (descriptor, actual_trailing, actual_width) = window(xor);
                assert_eq!((actual_trailing, actual_width), (trailing, width));
                assert_eq!(usize::from(descriptor), (trailing << 4) | width);
                for change in changes {
                    let rows = [
                        (u64::MAX, f64::from_bits(0x7ff0_0000_0000_0001)),
                        (
                            u64::MAX.wrapping_add(change),
                            f64::from_bits(0x7ff0_0000_0000_0001 ^ xor),
                        ),
                    ];
                    roundtrip(&rows);
                }
            }
        }
        let mut state = 0x39d1_0245_acef_7789u64;
        for length in [1, 2, 3, 17, 63, 129] {
            for _ in 0..32 {
                let rows: Vec<_> = (0..length)
                    .map(|_| {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        let timestamp = state;
                        state = state.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(1);
                        (timestamp, f64::from_bits(state))
                    })
                    .collect();
                roundtrip(&rows);
            }
        }
    }

    #[test]
    fn encoder_compares_complete_frames_and_leaves_raw_fallback_untouched() {
        for rows in [Vec::new(), vec![(1, 2.)], vec![(1, 2.), (2, 3.)]] {
            let mut out = b"prefix".to_vec();
            assert!(!emit_if_smaller(&mut out, &rows).unwrap());
            assert_eq!(out, b"prefix");
        }
        let rows: Vec<_> = (0..1024).map(|i| (i * 1000, 42.)).collect();
        let mut out = Vec::new();
        assert!(emit_if_smaller(&mut out, &rows).unwrap());
        assert!(out.len() < bulk_size(rows.len() * 16));
        let (frame, consumed) = Decoder::default()
            .decode(&out, RespVersion::Resp2, Limits::default())
            .unwrap()
            .unwrap();
        assert_eq!(consumed, out.len());
        assert_eq!(
            bits(&parse(frame, &mut QueryBudget::default()).unwrap()),
            bits(&rows)
        );

        let mut delta = 0u64;
        let mut timestamp = 0u64;
        let rows: Vec<_> = (0..64)
            .map(|i| {
                if i != 0 {
                    delta = delta.wrapping_add(1 << 63);
                    timestamp = timestamp.wrapping_add(delta);
                }
                (
                    timestamp,
                    f64::from_bits(if i & 1 == 0 { 0 } else { u64::MAX }),
                )
            })
            .collect();
        let mut out = b"prefix".to_vec();
        assert!(!emit_if_smaller(&mut out, &rows).unwrap());
        assert_eq!(out, b"prefix");
        roundtrip(&rows);
    }

    #[test]
    fn decoder_rejects_incomplete_noncanonical_and_extra_tokens() {
        let original = payload(&[(10, 1.), (13, 1.), (16, 1.), (19, 1.)]);
        for length in 0..original.len() {
            assert!(decode_payload(&original[..length], &mut QueryBudget::default()).is_err());
        }
        let header = payload(&[(0, 0.), (0, 0.)]);
        for token in [
            vec![0, 0],
            vec![0, 2],
            vec![0, 0x81, 0],
            vec![128, 0],
            vec![0x10],
            vec![9],
            vec![0x72, 1, 1],
            vec![1, 0],
            vec![2, 0, 1],
            vec![2, 1, 0],
            vec![128, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 2],
        ] {
            let mut data = header[..24].to_vec();
            data.extend(token);
            assert!(decode_payload(&data, &mut QueryBudget::default()).is_err());
        }
        let mut extra = original;
        extra.push(0);
        assert!(decode_payload(&extra, &mut QueryBudget::default()).is_err());
        for count in [0, u64::MAX, (resp::MAX_BULK / 16 + 1) as u64] {
            let mut data = header.clone();
            data[..8].copy_from_slice(&count.to_le_bytes());
            assert!(decode_payload(&data, &mut QueryBudget::default()).is_err());
        }
    }

    #[test]
    fn decoded_retained_bytes_and_absolute_deadline_bound_runs() {
        let rows: Vec<_> = (0..4097)
            .map(|i| (i, f64::from_bits(0xfff8_0000_0000_0001)))
            .collect();
        let data = payload(&rows);
        let mut budget = QueryBudget::default();
        budget
            .charge(crate::timeseries_cluster::MAX_QUERY_BYTES - rows.len() * 16)
            .unwrap();
        assert_eq!(
            bits(&decode_payload(&data, &mut budget).unwrap()),
            bits(&rows)
        );
        let mut budget = QueryBudget::default();
        budget
            .charge(crate::timeseries_cluster::MAX_QUERY_BYTES - rows.len() * 16 + 1)
            .unwrap();
        assert!(decode_payload(&data, &mut budget).is_err());
        let _deadline = super::super::Deadline::enter(Instant::now() - Duration::from_millis(1));
        assert!(decode_payload(&data, &mut QueryBudget::default()).is_err());
        assert!(emit_if_smaller(&mut Vec::new(), &rows).is_err());
    }
}
