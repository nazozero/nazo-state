//! Redis-compatible HyperLogLog registers, sparse encoding and Ertl estimator.
//! The dense and sparse binary layouts are the public HYLL string format.
use super::{Change, Native, NativeBackend, decode_string, encode_owned_string, invalid};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
const REGISTERS: usize = 16384;
const WRONG: &str = "WRONGTYPE Key is not a valid HyperLogLog string value.";
const CORRUPT: &str = "INVALIDOBJ Corrupted HLL object detected";
static LANES: AtomicBool = AtomicBool::new(true);

mod count;

fn lane_mode() -> bool {
    if !LANES.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(target_arch = "aarch64")]
    {
        std::arch::is_aarch64_feature_detected!("neon")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

pub struct HyperLogLog {
    registers: Vec<u8>,
    dense: bool,
    header: [u8; 16],
}
impl HyperLogLog {
    /// Exercise the public packed/sparse layouts and the cardinality estimator.
    /// A deterministic generator makes a reported failure reproducible without
    /// depending on process-global randomness or modifying stored keys.
    pub fn self_test() -> io::Result<()> {
        let mut random = 0x8f64_83d5_b217_09eau64;
        let mut dense = Self::decode(None)?;
        dense.make_dense();
        for _ in 0..1000 {
            for register in &mut dense.registers {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                *register = (random & 63) as u8;
            }
            let encoded = encode_owned_string(dense.encoded());
            let restored = Self::decode(Some(&encoded))?;
            if restored.registers != dense.registers {
                return Err(invalid("TESTFAILED Register read/write test failed"));
            }
        }
        let mut dense = Self::decode(None)?;
        dense.make_dense();
        let mut sparse = Self::decode(None)?;
        let mut checkpoint = 1u64;
        for count in 1u64..=10_000_000 {
            let element = random.wrapping_add(count).to_le_bytes();
            dense.add(&element);
            sparse.add(&element);
            if count != checkpoint {
                continue;
            }
            let encoded = encode_owned_string(sparse.encoded());
            sparse = Self::decode(Some(&encoded))?;
            if sparse.registers != dense.registers || sparse.estimate() != dense.estimate() {
                return Err(invalid("TESTFAILED Dense/sparse estimation mismatch"));
            }
            if count < 1500 && sparse.dense {
                return Err(invalid(
                    "TESTFAILED Sparse representation converted too early",
                ));
            }
            let error = dense.estimate().abs_diff(count);
            let limit = (6.0 * 1.04 / (REGISTERS as f64).sqrt() * count as f64).ceil() as u64;
            if error > limit.max(1) {
                return Err(invalid(
                    "TESTFAILED Cardinality estimation error exceeds limit",
                ));
            }
            checkpoint *= 10;
        }
        Ok(())
    }
    pub fn configure_simd(enabled: bool) -> bool {
        LANES.store(enabled, Ordering::Relaxed);
        lane_mode()
    }
    pub fn simd_enabled() -> bool {
        lane_mode()
    }
    pub fn registers(&self) -> &[u8] {
        &self.registers
    }
    pub fn make_dense(&mut self) -> bool {
        !std::mem::replace(&mut self.dense, true)
    }
    pub fn dense(raw: &[u8]) -> io::Result<bool> {
        let raw = decode_string(raw).map_err(|_| invalid(WRONG))?;
        if raw.len() < 16 || &raw[..4] != b"HYLL" || raw[4] > 1 || raw[4] == 0 && raw.len() != 12304
        {
            return Err(invalid(WRONG));
        }
        Ok(raw[4] == 0)
    }
    pub fn sparse_description(raw: &[u8]) -> io::Result<String> {
        if Self::dense(raw)? {
            return Err(invalid("ERR HLL encoding is not sparse"));
        }
        Self::decode(Some(raw))?;
        let raw = decode_string(raw)?;
        let mut at = 16;
        let mut words = Vec::new();
        while at < raw.len() {
            let byte = raw[at];
            at += 1;
            words.push(if byte & 128 != 0 {
                format!("v:{},{}", ((byte >> 2) & 31) + 1, (byte & 3) + 1)
            } else if byte & 64 != 0 {
                let next = raw[at];
                at += 1;
                format!(
                    "Z:{}",
                    ((usize::from(byte & 63) << 8) | usize::from(next)) + 1
                )
            } else {
                format!("z:{}", (byte & 63) + 1)
            });
        }
        Ok(words.join(" "))
    }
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
    pub fn add(&mut self, value: &[u8]) -> bool {
        let hash = murmur(value);
        let index = (hash & 16383) as usize;
        let count = ((hash >> 14) | (1 << 50)).trailing_zeros() as u8 + 1;
        if count <= self.registers[index] {
            return false;
        }
        self.registers[index] = count;
        self.header[15] |= 128;
        self.dense |= count > 32;
        true
    }
    pub fn merge(&mut self, other: &Self) {
        merge_registers(&mut self.registers, &other.registers);
        self.dense |= other.dense;
        self.header[15] |= 128;
    }
    pub fn estimate(&self) -> u64 {
        let mut histogram = [0usize; 64];
        for &value in &self.registers {
            histogram[usize::from(value)] += 1
        }
        estimate_histogram(&histogram)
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

fn murmur(value: &[u8]) -> u64 {
    const M: u64 = 0xc6a4a7935bd1e995;
    let mut h = 0xadc83b19 ^ ((value.len() as u64).wrapping_mul(M));
    let (chunks, tail) = value.as_chunks::<8>();
    for chunk in chunks {
        let mut k = u64::from_le_bytes(*chunk).wrapping_mul(M);
        k ^= k >> 47;
        k = k.wrapping_mul(M);
        h ^= k;
        h = h.wrapping_mul(M);
    }
    let bits = tail
        .iter()
        .enumerate()
        .fold(0u64, |n, (i, &b)| n | (u64::from(b) << (8 * i)));
    if !tail.is_empty() {
        h ^= bits;
        h = h.wrapping_mul(M)
    }
    h ^= h >> 47;
    h = h.wrapping_mul(M);
    h ^ (h >> 47)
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
impl<B: NativeBackend> Native<B> {
    pub fn pfadd(&self, key: &[u8], elements: &[&[u8]]) -> io::Result<bool> {
        self.edit(key, |raw| {
            let mut sketch = HyperLogLog::decode(raw)?;
            let mut changed = raw.is_none();
            for element in elements {
                changed |= sketch.add(element);
            }
            Ok((
                if changed {
                    Change::set(encode_owned_string(sketch.encoded()))
                } else {
                    Change::Keep
                },
                changed,
            ))
        })
    }
    pub fn pfcount(&self, key: &[u8]) -> io::Result<u64> {
        self.edit(key, count::read)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/native/hyperloglog/tests.rs"]
mod tests;

// Keep the floating-point order identical for counted and merged registers.
fn estimate_histogram(histogram: &[usize; 64]) -> u64 {
    let m = REGISTERS as f64;
    let mut z = m * tau((m - histogram[51] as f64) / m);
    for count in histogram[1..=50].iter().rev() {
        z = (z + *count as f64) * 0.5;
    }
    z += m * sigma(histogram[0] as f64 / m);
    (std::f64::consts::LOG2_E * 0.5 * m * m / z).round() as u64
}

// Both layouts have a multiple of 32 registers. Only the union operation
// is shared: PF and Search use different hash widths, encodings and estimators.
#[inline]
fn merge_registers(dst: &mut [u8], src: &[u8]) {
    debug_assert_eq!(dst.len(), src.len());
    debug_assert_eq!(dst.len() % 32, 0);
    if dst.len() == REGISTERS && lane_mode() {
        for (a, b) in dst
            .as_chunks_mut::<32>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<32>().0)
        {
            for lane in 0..32 {
                a[lane] = a[lane].max(b[lane]);
            }
        }
    } else {
        for (a, b) in dst.iter_mut().zip(src) {
            *a = (*a).max(*b);
        }
    }
}

#[cfg(feature = "search")]
pub struct AggregateHll([u8; 256]);

#[cfg(feature = "search")]
impl Default for AggregateHll {
    fn default() -> Self {
        Self([0; 256])
    }
}

#[cfg(feature = "search")]
impl AggregateHll {
    #[inline]
    pub fn add_hash(&mut self, hash: u64) {
        let hash = hash as u32 ^ (hash >> 32) as u32;
        let register = &mut self.0[(hash >> 24) as usize];
        *register = (*register).max(hash.trailing_zeros().min(24) as u8 + 1);
    }

    #[inline]
    pub fn merge_encoded(&mut self, raw: &[u8]) {
        if let [_, _, _, _, 8, registers @ ..] = raw
            && registers.len() == self.0.len()
            && registers.iter().all(|v| *v <= 25)
        {
            merge_registers(&mut self.0, registers);
        }
    }

    #[inline]
    pub fn encode(&self) -> Vec<u8> {
        let mut encoded = Vec::with_capacity(5 + self.0.len());
        encoded.extend([0, 0, 0, 0, 8]);
        encoded.extend_from_slice(&self.0);
        encoded
    }

    pub fn estimate(&self) -> f64 {
        let sum: f64 = self.0.iter().map(|n| 1.0 / (1u32 << n) as f64).sum();
        let mut estimate = (0.7213 / (1.0 + 1.079 / 256.0)) * 256.0 * 256.0 / sum;
        if estimate <= 640. {
            let zeros = self.0.iter().filter(|n| **n == 0).count();
            if zeros != 0 {
                estimate = 256. * (256. / zeros as f64).ln();
            }
        } else if estimate > 4_294_967_296. / 30. {
            estimate = -4_294_967_296. * (1. - estimate / 4_294_967_296.).ln();
        }
        estimate as usize as f64
    }
}
