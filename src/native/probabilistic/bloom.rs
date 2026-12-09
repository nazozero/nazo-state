use super::*;
pub struct Bloom<'a> {
    pub expansion: u32,
    pub scalable: bool,
    filters: Vec<Filter<'a>>,
}
struct Filter<'a> {
    capacity: u64,
    error: f64,
    items: u64,
    hashes: u32,
    bits: Cow<'a, [u8]>,
}
pub struct BloomInfo {
    pub capacity: u64,
    pub bytes: usize,
    pub items: u64,
    pub filters: usize,
    pub expansion: Option<u32>,
}
impl<'a> Filter<'a> {
    fn new(capacity: u64, error: f64) -> io::Result<Self> {
        if capacity == 0 {
            return Err(invalid("ERR capacity must be greater than 0"));
        }
        if error <= 0. || error >= 1. || !error.is_finite() {
            return Err(invalid(
                "ERR error rate must be in the range (0.000000, 1.000000)",
            ));
        }
        let per = -error.ln() / 0.480453013918201;
        let bits = (capacity as f64 * per).floor().max(1.);
        if bits > usize::MAX as f64 - 64. {
            return Err(invalid("ERR allocation failed"));
        }
        let bytes = (bits as usize).div_ceil(64) * 8;
        Ok(Self {
            capacity,
            error,
            items: 0,
            hashes: (std::f64::consts::LN_2 * per).ceil() as u32,
            bits: Cow::Owned(zeros(bytes)?),
        })
    }
    fn positions(&self, item: &[u8]) -> impl Iterator<Item = usize> + use<> {
        let a = hash64(item, 0xc6a4a7935bd1e995);
        let b = hash64(item, a);
        let size = self.bits.len() as u64 * 8;
        let n = self.hashes;
        (0..n).map(move |i| {
            a.wrapping_add(u64::from(i).wrapping_mul(b))
                .wrapping_rem(size) as usize
        })
    }
    fn contains(&self, item: &[u8]) -> bool {
        self.positions(item)
            .all(|i| self.bits[i / 8] & (1 << (i % 8)) != 0)
    }
    fn add(&mut self, item: &[u8]) {
        for i in self.positions(item) {
            self.bits.to_mut()[i / 8] |= 1 << (i % 8);
        }
        self.items += 1;
    }
}
impl<'a> Bloom<'a> {
    pub fn new(capacity: u64, error: f64, expansion: u32, scalable: bool) -> io::Result<Self> {
        if capacity == 0 || capacity > 1_073_741_824 {
            return Err(invalid("ERR capacity must be in the range [1, 1073741824]"));
        }
        if expansion > 32768 {
            return Err(invalid("ERR expansion must be in the range [0, 32768]"));
        }
        let scalable = scalable && expansion != 0;
        Ok(Self {
            expansion,
            scalable,
            filters: vec![Filter::new(
                capacity,
                error * if scalable { 0.5 } else { 1. },
            )?],
        })
    }
    pub fn contains(&self, item: &[u8]) -> bool {
        self.filters.iter().rev().any(|f| f.contains(item))
    }
    pub fn add(&mut self, item: &[u8]) -> io::Result<bool> {
        if self.contains(item) {
            return Ok(false);
        }
        let last = self.filters.last().expect("first filter");
        if last.items == last.capacity {
            if !self.scalable {
                return Err(invalid("ERR non scaling filter is full"));
            }
            let capacity = last
                .capacity
                .checked_mul(u64::from(self.expansion))
                .ok_or_else(|| invalid("ERR allocation failed"))?;
            self.filters.push(Filter::new(capacity, last.error * 0.5)?);
        }
        self.filters.last_mut().expect("first filter").add(item);
        Ok(true)
    }
    pub fn info(&self) -> BloomInfo {
        BloomInfo {
            capacity: self.filters.iter().map(|f| f.capacity).sum(),
            bytes: 32
                + self
                    .filters
                    .iter()
                    .map(|f| 64 + f.bits.len())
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
                "bytes:{} bits:{} hashes:{} hashwidth:64 capacity:{} size:{} ratio:{}",
                f.bits.len(),
                f.bits.len() * 8,
                f.hashes,
                f.capacity,
                f.items,
                f.error
            )
        }));
        out
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        out.extend(self.expansion.to_le_bytes());
        out.push(u8::from(self.scalable));
        out.extend((self.filters.len() as u32).to_le_bytes());
        for f in &self.filters {
            out.extend(f.capacity.to_le_bytes());
            out.extend(f.error.to_bits().to_le_bytes());
            out.extend(f.items.to_le_bytes());
            out.extend(f.hashes.to_le_bytes());
            append(out, &f.bits)?;
        }
        Ok(())
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let expansion = rd.u32()?;
        let [scalable] = take_array(&mut rd.0)?;
        let n = rd.u32()?;
        if n == 0 || n as usize > rd.0.len() / 32 || scalable > 1 {
            return Err(corrupt());
        }
        let mut filters = Vec::new();
        for _ in 0..n {
            let capacity = rd.u64()?;
            let error = rd.float()?;
            let items = rd.u64()?;
            let hashes = rd.u32()?;
            let bits = Cow::Borrowed(rd.bytes()?);
            if bits.is_empty() || hashes == 0 {
                return Err(corrupt());
            }
            filters.push(Filter {
                capacity,
                error,
                items,
                hashes,
                bits,
            });
        }
        Ok(Self {
            expansion,
            scalable: scalable != 0,
            filters,
        })
    }
}
impl Bloom<'_> {
    pub fn dump(&self, cursor: i64) -> (i64, Cow<'_, [u8]>) {
        if cursor == 0 {
            let mut bytes = Vec::new();
            bytes.extend(self.info().items.to_le_bytes());
            bytes.extend((self.filters.len() as u32).to_le_bytes());
            bytes.extend((5u32 | if self.scalable { 0 } else { 8 }).to_le_bytes());
            bytes.extend(self.expansion.to_le_bytes());
            for f in &self.filters {
                bytes.extend((f.bits.len() as u64).to_le_bytes());
                bytes.extend((f.bits.len() as u64 * 8).to_le_bytes());
                bytes.extend(f.items.to_le_bytes());
                bytes.extend(f.error.to_bits().to_le_bytes());
                bytes.extend((-f.error.ln() / 0.480453013918201).to_bits().to_le_bytes());
                bytes.extend(f.hashes.to_le_bytes());
                bytes.extend(f.capacity.to_le_bytes());
                bytes.push(0);
            }
            return (1, Cow::Owned(bytes));
        }
        let mut offset = usize::try_from(cursor.saturating_sub(1)).unwrap_or(usize::MAX);
        for f in &self.filters {
            if offset < f.bits.len() {
                let n = (f.bits.len() - offset).min(16 * 1024 * 1024);
                return (
                    cursor + n as i64,
                    Cow::Borrowed(&f.bits[offset..offset + n]),
                );
            }
            offset = offset.saturating_sub(f.bits.len());
        }
        (0, Cow::Borrowed(&[]))
    }
    // The RedisBloom wire header computes hashes with this rounded LN2 constant.
    // Retain that computation to validate imported headers at rounding boundaries.
    #[allow(clippy::approx_constant)]
    pub fn from_dump(bytes: &[u8]) -> io::Result<Bloom<'static>> {
        let bad = || invalid("ERR received bad data");
        let mut rd = Reader(bytes);
        let items = rd.u64().map_err(|_| bad())?;
        let n = rd.u32().map_err(|_| bad())? as usize;
        let flags = rd.u32().map_err(|_| bad())?;
        let expansion = rd.u32().map_err(|_| bad())?;
        if n == 0 || n.checked_mul(53) != Some(rd.0.len()) || !matches!(flags, 5 | 13) {
            return Err(bad());
        }
        let mut filters = Vec::new();
        for _ in 0..n {
            let bytes = usize::try_from(rd.u64()?).map_err(|_| bad())?;
            let bits = rd.u64()?;
            let size = rd.u64()?;
            let error = rd.float()?;
            let bpe = rd.float()?;
            let hashes = rd.u32()?;
            let capacity = rd.u64()?;
            let [power] = take_array(&mut rd.0)?;
            if bytes == 0
                || bytes.checked_mul(8).map(|n| n as u64) != Some(bits)
                || power != 0
                || capacity == 0
                || !error.is_finite()
                || error <= 0.
                || error >= 1.
                || !bpe.is_finite()
                || bpe <= 0.
                || hashes != (0.693147180559945 * bpe).ceil() as u32
            {
                return Err(bad());
            }
            filters.push(Filter {
                capacity,
                error,
                items: size,
                hashes,
                bits: Cow::Owned(zeros(bytes)?),
            });
        }
        if filters.iter().try_fold(0u64, |n, f| n.checked_add(f.items)) != Some(items) {
            return Err(bad());
        }
        Ok(Bloom {
            expansion,
            scalable: flags & 8 == 0,
            filters,
        })
    }
    pub fn load_chunk(&mut self, cursor: i64, bytes: &[u8]) -> io::Result<()> {
        let offset = cursor
            .checked_sub(bytes.len() as i64)
            .and_then(|n| n.checked_sub(1));
        let Some(mut offset) = offset.and_then(|n| usize::try_from(n).ok()) else {
            return Err(invalid("ERR received bad data"));
        };
        for f in &mut self.filters {
            if offset < f.bits.len() {
                let Some(end) = offset
                    .checked_add(bytes.len())
                    .filter(|n| *n <= f.bits.len())
                else {
                    return Err(invalid("ERR invalid chunk - Too big for current filter"));
                };
                f.bits.to_mut()[offset..end].copy_from_slice(bytes);
                return Ok(());
            }
            offset -= f.bits.len();
        }
        Err(invalid("ERR invalid offset - no link found"))
    }
}
