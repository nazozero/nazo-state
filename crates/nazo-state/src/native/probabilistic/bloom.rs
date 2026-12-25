use super::{Cow, Reader, append, corrupt, hash32, hash64, invalid, io, take_array, zeros};
pub struct Bloom<'a> {
    pub expansion: u32,
    pub scalable: bool,
    options: u32,
    filters: Vec<BloomFilter<'a>>,
}
/// A serialized filter layer. Imported bits retain their original hash domain.
pub struct BloomFilter<'a> {
    pub capacity: u64,
    pub error: f64,
    pub items: u64,
    pub hashes: u32,
    pub bits_per_element: f64,
    pub power: u8,
    pub data: Cow<'a, [u8]>,
}
pub struct BloomInfo {
    pub capacity: u64,
    pub bytes: usize,
    pub items: u64,
    pub filters: usize,
    pub expansion: Option<u32>,
}
fn bits_per_element(error: f64) -> f64 {
    -error.ln() / 0.480453013918201
}
// RedisBloom's persisted hash count uses this deliberately rounded constant.
#[allow(clippy::approx_constant)]
fn hashes(bpe: f64) -> f64 {
    (0.693147180559945 * bpe).ceil()
}
fn ratio(value: f64) -> String {
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("scientific number");
    let exponent: i32 = exponent.parse().expect("decimal exponent");
    if !(-4..6).contains(&exponent) {
        format!(
            "{}e{}{abs:02}",
            mantissa.trim_end_matches('0').trim_end_matches('.'),
            if exponent < 0 { '-' } else { '+' },
            abs = exponent.unsigned_abs()
        )
    } else {
        let digits = (5 - exponent) as usize;
        let fixed = format!("{value:.digits$}");
        if fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            fixed
        }
    }
}
impl<'a> BloomFilter<'a> {
    fn layout(mut capacity: u64, error: f64, options: u32) -> io::Result<(u64, f64, u8, usize)> {
        if capacity == 0 {
            return Err(invalid("ERR capacity must be greater than 0"));
        }
        if error <= 0. || error >= 1. || !error.is_finite() {
            return Err(invalid(
                "ERR error rate must be in the range (0.000000, 1.000000)",
            ));
        }
        let per = bits_per_element(error);
        let target = capacity as f64 * per;
        if !target.is_finite() || target >= usize::MAX as f64 - 64. {
            return Err(invalid("ERR allocation failed"));
        }
        let (bits, power) = if options & 2 != 0 {
            let power = u8::try_from(capacity)
                .ok()
                .filter(|p| *p < 64)
                .ok_or_else(|| invalid("ERR allocation failed"))?;
            let bits = 1u64 << power;
            capacity = (bits as f64 / per) as u64;
            (bits, power)
        } else if options & 1 != 0 {
            (target.floor().max(1.) as u64, 0)
        } else {
            // logb extracts the exponent, without rounding a value immediately
            // below a power of two up to that next power as log2 can do.
            let exponent = ((target.to_bits() >> 52) & 0x7ff) as i32 - 1023;
            let power = u8::try_from(exponent + 1)
                .ok()
                .filter(|p| *p < 64)
                .ok_or_else(|| invalid("ERR allocation failed"))?;
            let bits = 1u64 << power;
            let spare = (bits as f64 - target) as u64;
            capacity = capacity
                .checked_add((spare as f64 / per) as u64)
                .ok_or_else(|| invalid("ERR allocation failed"))?;
            (bits, power)
        };
        let bytes = usize::try_from(bits)
            .ok()
            .and_then(|bits| bits.checked_add(63))
            .and_then(|bits| (bits / 64).checked_mul(8))
            .ok_or_else(|| invalid("ERR allocation failed"))?;
        Ok((capacity, per, power, bytes))
    }

    fn new<const BOUNDED: bool>(
        capacity: u64,
        error: f64,
        options: u32,
        byte_limit: usize,
    ) -> io::Result<Self> {
        let (capacity, per, power, bytes) = Self::layout(capacity, error, options)?;
        if BOUNDED && bytes > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        Ok(Self {
            capacity,
            error,
            items: 0,
            hashes: hashes(per) as u32,
            bits_per_element: per,
            power,
            data: Cow::Owned(zeros(bytes)?),
        })
    }
    fn validate(&self) -> io::Result<()> {
        self.validate_size(self.data.len())
    }
    fn validate_size(&self, bytes: usize) -> io::Result<()> {
        let expected = hashes(self.bits_per_element);
        if bytes == 0
            || bytes as u64 > u64::MAX / 8
            || !self.error.is_finite()
            || self.error <= 0.
            || self.error >= 1.
            || !self.bits_per_element.is_finite()
            || self.bits_per_element <= 0.
            || !(1.0..=1075.0).contains(&expected)
            || self.hashes != expected as u32
            || self.power > 63
            || (self.power != 0 && bytes as u64 * 8 < 1u64 << self.power)
            || self.items > self.capacity
        {
            return Err(corrupt());
        }
        Ok(())
    }
    fn positions(&self, (a, b): (u64, u64)) -> impl Iterator<Item = usize> + use<> {
        let size = if self.power == 0 {
            self.data.len() as u64 * 8
        } else {
            1u64 << self.power
        };
        let n = self.hashes;
        (0..n).map(move |i| {
            a.wrapping_add(u64::from(i).wrapping_mul(b))
                .wrapping_rem(size) as usize
        })
    }
    fn contains(&self, hash: (u64, u64)) -> bool {
        self.positions(hash)
            .all(|i| self.data[i / 8] & (1 << (i % 8)) != 0)
    }
    fn add(&mut self, hash: (u64, u64)) {
        for i in self.positions(hash) {
            self.data.to_mut()[i / 8] |= 1 << (i % 8);
        }
        self.items += 1;
    }
}
impl<'a> Bloom<'a> {
    fn initial_scalable(capacity: u64, expansion: u32, scalable: bool) -> io::Result<bool> {
        if capacity == 0 || capacity > 1_073_741_824 {
            return Err(invalid("ERR capacity must be in the range [1, 1073741824]"));
        }
        if expansion > 32768 {
            return Err(invalid("ERR expansion must be in the range [0, 32768]"));
        }
        Ok(scalable && expansion != 0)
    }

    /// Initial filter footprint in the same accounting units as info().
    pub fn initial_memory_usage(
        capacity: u64,
        error: f64,
        expansion: u32,
        scalable: bool,
    ) -> io::Result<usize> {
        let scalable = Self::initial_scalable(capacity, expansion, scalable)?;
        let (_, _, _, bytes) =
            BloomFilter::layout(capacity, error * if scalable { 0.5 } else { 1. }, 5)?;
        Ok(bytes.saturating_add(96))
    }

    pub fn new(capacity: u64, error: f64, expansion: u32, scalable: bool) -> io::Result<Self> {
        let scalable = Self::initial_scalable(capacity, expansion, scalable)?;
        Ok(Self {
            expansion,
            scalable,
            options: 5,
            filters: vec![BloomFilter::new::<false>(
                capacity,
                error * if scalable { 0.5 } else { 1. },
                5,
                0,
            )?],
        })
    }
    /// Import filter layers without rehashing, reinserting or rounding their parameters.
    pub fn from_parts(
        expansion: u32,
        options: u32,
        filters: Vec<BloomFilter<'a>>,
    ) -> io::Result<Self> {
        let scalable = options & 8 == 0;
        if filters.is_empty()
            || filters.len() > u32::MAX as usize
            || options & !15 != 0
            || (scalable && expansion == 0)
            || filters
                .iter()
                .try_fold(0u64, |n, f| n.checked_add(f.items))
                .is_none()
            || filters
                .iter()
                .try_fold(0u64, |n, f| n.checked_add(f.capacity))
                .is_none()
            || (scalable
                && filters
                    .last()
                    .is_some_and(|f| f.capacity.checked_mul(u64::from(expansion)).is_none()))
        {
            return Err(corrupt());
        }
        for filter in &filters {
            filter.validate()?;
        }
        Ok(Self {
            expansion,
            scalable,
            options: options & 7,
            filters,
        })
    }
    pub fn options(&self) -> u32 {
        self.options | if self.scalable { 0 } else { 8 }
    }
    pub fn filters(&self) -> &[BloomFilter<'a>] {
        &self.filters
    }
    fn hash(&self, item: &[u8]) -> (u64, u64) {
        if self.options & 4 != 0 {
            let a = hash64(item, 0xc6a4a7935bd1e995);
            (a, hash64(item, a))
        } else {
            let a = hash32(item, 0x9747b28c);
            (u64::from(a), u64::from(hash32(item, a)))
        }
    }
    pub fn contains(&self, item: &[u8]) -> bool {
        let hash = self.hash(item);
        self.filters.iter().rev().any(|f| f.contains(hash))
    }
    pub fn add(&mut self, item: &[u8]) -> io::Result<bool> {
        self.add_impl::<false>(item, 0)
    }
    pub fn add_bounded(&mut self, item: &[u8], byte_limit: usize) -> io::Result<bool> {
        self.add_impl::<true>(item, byte_limit)
    }
    fn add_impl<const BOUNDED: bool>(
        &mut self,
        item: &[u8],
        byte_limit: usize,
    ) -> io::Result<bool> {
        let hash = self.hash(item);
        if self.filters.iter().rev().any(|f| f.contains(hash)) {
            return Ok(false);
        }
        let last = self.filters.last().expect("first filter");
        if last.items >= last.capacity {
            if !self.scalable {
                return Err(invalid("ERR non scaling filter is full"));
            }
            let capacity = last
                .capacity
                .checked_mul(u64::from(self.expansion))
                .ok_or_else(|| invalid("ERR allocation failed"))?;
            let remaining = if BOUNDED {
                byte_limit
                    .checked_sub(self.info().bytes.saturating_add(64))
                    .ok_or_else(|| crate::resource_limit("sketch exceeds value budget"))?
            } else {
                0
            };
            self.filters.push(BloomFilter::new::<BOUNDED>(
                capacity,
                last.error * 0.5,
                self.options,
                remaining,
            )?);
        }
        self.filters.last_mut().expect("first filter").add(hash);
        Ok(true)
    }
    pub fn info(&self) -> BloomInfo {
        BloomInfo {
            capacity: self.filters.iter().map(|f| f.capacity).sum(),
            bytes: 32
                + self
                    .filters
                    .iter()
                    .map(|f| 64 + f.data.len())
                    .sum::<usize>(),
            items: self.filters.iter().map(|f| f.items).sum(),
            filters: self.filters.len(),
            expansion: self.scalable.then_some(self.expansion),
        }
    }
    pub fn debug(&self) -> Vec<String> {
        let mut out = vec![format!("size:{}", self.info().items)];
        out.extend(self.filters.iter().map(|f| {
            format!(
                "bytes:{} bits:{} hashes:{} hashwidth:{} capacity:{} size:{} ratio:{}",
                f.data.len(),
                f.data.len() * 8,
                f.hashes,
                if self.options & 4 != 0 { 64 } else { 32 },
                f.capacity,
                f.items,
                ratio(f.error)
            )
        }));
        out
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        let extended = self.options != 5
            || self.filters.iter().any(|f| {
                f.power != 0 || f.bits_per_element.to_bits() != bits_per_element(f.error).to_bits()
            });
        out.extend(self.expansion.to_le_bytes());
        out.push(u8::from(self.scalable) | if extended { 128 } else { 0 });
        out.extend((self.filters.len() as u32).to_le_bytes());
        if extended {
            out.extend(self.options.to_le_bytes());
        }
        for f in &self.filters {
            out.extend(f.capacity.to_le_bytes());
            out.extend(f.error.to_bits().to_le_bytes());
            out.extend(f.items.to_le_bytes());
            out.extend(f.hashes.to_le_bytes());
            if extended {
                out.extend(f.bits_per_element.to_le_bytes());
                out.push(f.power);
            }
            append(out, &f.data)?;
        }
        Ok(())
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let expansion = rd.u32()?;
        let [flags] = take_array(&mut rd.0)?;
        let scalable = flags & 1 != 0;
        let extended = flags & 128 != 0;
        let n = rd.u32()?;
        if n == 0 || n as usize > rd.0.len() / 32 || flags & !129 != 0 {
            return Err(corrupt());
        }
        let options = if extended { rd.u32()? } else { 5 };
        let mut filters = Vec::new();
        for _ in 0..n {
            let capacity = rd.u64()?;
            let error = rd.float()?;
            let items = rd.u64()?;
            let hashes = rd.u32()?;
            let (bits_per_element, power) = if extended {
                (rd.float()?, take_array::<1>(&mut rd.0)?[0])
            } else {
                (bits_per_element(error), 0)
            };
            let data = Cow::Borrowed(rd.bytes()?);
            filters.push(BloomFilter {
                capacity,
                error,
                items,
                hashes,
                bits_per_element,
                power,
                data,
            });
        }
        Self::from_parts(expansion, options | if scalable { 0 } else { 8 }, filters)
    }
}
impl Bloom<'_> {
    pub fn dump(&self, cursor: i64) -> (i64, Cow<'_, [u8]>) {
        if cursor == 0 {
            let mut bytes = Vec::new();
            bytes.extend(self.info().items.to_le_bytes());
            bytes.extend((self.filters.len() as u32).to_le_bytes());
            bytes.extend(self.options().to_le_bytes());
            bytes.extend(self.expansion.to_le_bytes());
            for f in &self.filters {
                bytes.extend((f.data.len() as u64).to_le_bytes());
                bytes.extend((f.data.len() as u64 * 8).to_le_bytes());
                bytes.extend(f.items.to_le_bytes());
                bytes.extend(f.error.to_bits().to_le_bytes());
                bytes.extend(f.bits_per_element.to_bits().to_le_bytes());
                bytes.extend(f.hashes.to_le_bytes());
                bytes.extend(f.capacity.to_le_bytes());
                bytes.push(f.power);
            }
            return (1, Cow::Owned(bytes));
        }
        let mut offset = usize::try_from(cursor.saturating_sub(1)).unwrap_or(usize::MAX);
        for f in &self.filters {
            if offset < f.data.len() {
                let n = (f.data.len() - offset).min(16 * 1024 * 1024);
                return (
                    cursor + n as i64,
                    Cow::Borrowed(&f.data[offset..offset + n]),
                );
            }
            offset = offset.saturating_sub(f.data.len());
        }
        (0, Cow::Borrowed(&[]))
    }
    pub fn from_dump(bytes: &[u8]) -> io::Result<Bloom<'static>> {
        Self::from_dump_impl::<false>(bytes, 0)
    }
    pub fn from_dump_bounded(bytes: &[u8], byte_limit: usize) -> io::Result<Bloom<'static>> {
        Self::from_dump_impl::<true>(bytes, byte_limit)
    }
    fn from_dump_impl<const BOUNDED: bool>(
        bytes: &[u8],
        byte_limit: usize,
    ) -> io::Result<Bloom<'static>> {
        let bad = || invalid("ERR received bad data");
        let mut rd = Reader(bytes);
        let items = rd.u64().map_err(|_| bad())?;
        let n = rd.u32().map_err(|_| bad())? as usize;
        let flags = rd.u32().map_err(|_| bad())?;
        let expansion = rd.u32().map_err(|_| bad())?;
        if n == 0 || n.checked_mul(53) != Some(rd.0.len()) || flags & !15 != 0 {
            return Err(bad());
        }
        let mut filters = Vec::new();
        let mut allocated = 32usize;
        for _ in 0..n {
            let bytes = usize::try_from(rd.u64()?).map_err(|_| bad())?;
            let bits = rd.u64()?;
            let size = rd.u64()?;
            let error = rd.float()?;
            let bpe = rd.float()?;
            let hashes = rd.u32()?;
            let capacity = rd.u64()?;
            let [power] = take_array(&mut rd.0)?;
            if bytes == 0 || bytes.checked_mul(8).map(|n| n as u64) != Some(bits) {
                return Err(bad());
            }
            let mut filter = BloomFilter {
                capacity,
                error,
                items: size,
                hashes,
                bits_per_element: bpe,
                power,
                data: Cow::Borrowed(&[]),
            };
            filter.validate_size(bytes).map_err(|_| bad())?;
            if BOUNDED {
                allocated = allocated.saturating_add(bytes).saturating_add(64);
                if allocated > byte_limit {
                    return Err(crate::resource_limit("sketch exceeds value budget"));
                }
            }
            filter.data = Cow::Owned(zeros(bytes)?);
            filters.push(filter);
        }
        if filters.iter().try_fold(0u64, |n, f| n.checked_add(f.items)) != Some(items) {
            return Err(bad());
        }
        Bloom::from_parts(expansion, flags, filters).map_err(|_| bad())
    }
    pub fn load_chunk(&mut self, cursor: i64, bytes: &[u8]) -> io::Result<()> {
        let offset = cursor
            .checked_sub(bytes.len() as i64)
            .and_then(|n| n.checked_sub(1));
        let Some(mut offset) = offset.and_then(|n| usize::try_from(n).ok()) else {
            return Err(invalid("ERR received bad data"));
        };
        for f in &mut self.filters {
            if offset < f.data.len() {
                let Some(end) = offset
                    .checked_add(bytes.len())
                    .filter(|n| *n <= f.data.len())
                else {
                    return Err(invalid("ERR invalid chunk - Too big for current filter"));
                };
                f.data.to_mut()[offset..end].copy_from_slice(bytes);
                return Ok(());
            }
            offset -= f.data.len();
        }
        Err(invalid("ERR invalid offset - no link found"))
    }
}
