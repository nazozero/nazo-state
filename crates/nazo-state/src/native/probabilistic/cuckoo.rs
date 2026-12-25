use super::{Cow, Reader, append, corrupt, hash64, invalid, io, take_array, zeros};
pub struct Cuckoo<'a> {
    pub bucket_size: u32,
    pub iterations: u32,
    pub expansion: u32,
    buckets: u64,
    pub items: u64,
    pub deleted: u64,
    filters: Vec<Cow<'a, [u8]>>,
}
pub struct CuckooInfo {
    pub bytes: usize,
    pub buckets: u64,
    pub filters: usize,
}
fn alternate(hash: u64, fp: u8) -> u64 {
    hash ^ (u64::from(fp) * 0x5bd1e995)
}
fn free(filter: &[u8], bucket_size: usize, hash: u64, fp: u8) -> Option<usize> {
    let buckets = filter.len() / bucket_size;
    [hash, alternate(hash, fp)].into_iter().find_map(|h| {
        let start = h as usize % buckets * bucket_size;
        filter[start..start + bucket_size]
            .iter()
            .position(|b| *b == 0)
            .map(|i| start + i)
    })
}
impl<'a> Cuckoo<'a> {
    pub fn new(
        capacity: u64,
        bucket_size: u32,
        iterations: u32,
        expansion: u32,
    ) -> io::Result<Self> {
        Self::new_impl::<false>(capacity, bucket_size, iterations, expansion, 0)
    }
    pub fn new_bounded(
        capacity: u64,
        bucket_size: u32,
        iterations: u32,
        expansion: u32,
        byte_limit: usize,
    ) -> io::Result<Self> {
        Self::new_impl::<true>(capacity, bucket_size, iterations, expansion, byte_limit)
    }
    fn new_impl<const BOUNDED: bool>(
        capacity: u64,
        bucket_size: u32,
        iterations: u32,
        expansion: u32,
        byte_limit: usize,
    ) -> io::Result<Self> {
        if bucket_size == 0 || bucket_size > 255 {
            return Err(invalid("BUCKETSIZE: value must be in the range [1, 255]"));
        }
        if capacity < u64::from(bucket_size) * 2 || capacity > 1_073_741_824 {
            return Err(invalid(
                "Capacity must be in the range [2 * BUCKETSIZE, 1073741824]",
            ));
        }
        if iterations == 0 || iterations > 65535 {
            return Err(invalid(
                "MAXITERATIONS: value must be in the range [1, 65535]",
            ));
        }
        if expansion > 32768 {
            return Err(invalid("EXPANSION: value must be in the range [0, 32768]"));
        }
        let buckets = (capacity / u64::from(bucket_size))
            .checked_next_power_of_two()
            .ok_or_else(|| invalid("ERR allocation failed"))?;
        let expansion = if expansion == 0 {
            0
        } else {
            expansion.checked_next_power_of_two().unwrap_or(0)
        };
        let n = usize::try_from(buckets)
            .ok()
            .and_then(|b| b.checked_mul(bucket_size as usize))
            .ok_or_else(|| invalid("ERR allocation failed"))?;
        if BOUNDED && n.saturating_add(56) > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        Ok(Self {
            bucket_size,
            iterations,
            expansion,
            buckets,
            items: 0,
            deleted: 0,
            filters: vec![Cow::Owned(zeros(n)?)],
        })
    }
    /// Import the physical fingerprint buckets without replaying insertions.
    pub fn from_parts(
        bucket_size: u32,
        iterations: u32,
        expansion: u32,
        buckets: u64,
        items: u64,
        deleted: u64,
        filters: Vec<Cow<'a, [u8]>>,
    ) -> io::Result<Self> {
        if !(1..=255).contains(&bucket_size)
            || !(1..=65535).contains(&iterations)
            || expansion > 32768
            || !buckets.is_power_of_two()
            || buckets > 0x00ff_ffff_ffff_ffff
            || filters.is_empty()
            || filters.len() > u16::MAX as usize
            || (expansion == 0 && filters.len() != 1)
            || filters.iter().any(|filter| {
                !filter.len().is_multiple_of(bucket_size as usize)
                    || !(filter.len() / bucket_size as usize).is_power_of_two()
                    || (filter.len() / bucket_size as usize) as u64 > 0x00ff_ffff_ffff_ffff
            })
        {
            return Err(corrupt());
        }
        Ok(Self {
            bucket_size,
            iterations,
            expansion,
            buckets,
            items,
            deleted,
            filters,
        })
    }
    pub fn filters(&self) -> &[Cow<'a, [u8]>] {
        &self.filters
    }
    pub fn count(&self, item: &[u8]) -> u64 {
        let hash = hash64(item, 0);
        let fp = (hash % 255 + 1) as u8;
        let size = self.bucket_size as usize;
        self.filters
            .iter()
            .map(|f| {
                [hash, alternate(hash, fp)]
                    .into_iter()
                    .map(|h| {
                        let at = h as usize % (f.len() / size) * size;
                        f[at..at + size].iter().filter(|&&b| b == fp).count() as u64
                    })
                    .sum::<u64>()
            })
            .sum()
    }
    pub fn add(&mut self, item: &[u8], unique: bool) -> io::Result<bool> {
        self.add_impl::<false>(item, unique, 0, &mut 0)
    }
    pub fn add_bounded(
        &mut self,
        item: &[u8],
        unique: bool,
        byte_limit: usize,
        work: &mut usize,
    ) -> io::Result<bool> {
        if self.info().bytes > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        self.add_impl::<true>(item, unique, byte_limit, work)
    }
    fn add_impl<const BOUNDED: bool>(
        &mut self,
        item: &[u8],
        unique: bool,
        byte_limit: usize,
        work: &mut usize,
    ) -> io::Result<bool> {
        let charge = |work: &mut usize, n| -> io::Result<()> {
            if BOUNDED {
                *work = work
                    .checked_sub(n)
                    .ok_or_else(|| crate::resource_limit("sketch update exceeds work budget"))?;
            }
            Ok(())
        };
        if BOUNDED && unique {
            charge(
                work,
                self.filters
                    .len()
                    .saturating_mul(self.bucket_size as usize)
                    .saturating_mul(2),
            )?;
        }
        if unique && self.count(item) != 0 {
            return Ok(false);
        }
        let hash = hash64(item, 0);
        let fp = (hash % 255 + 1) as u8;
        let size = self.bucket_size as usize;
        for filter in self.filters.iter_mut().rev() {
            charge(work, size * 2)?;
            if let Some(at) = free(filter, size, hash, fp) {
                filter.to_mut()[at] = fp;
                self.items += 1;
                return Ok(true);
            }
        }
        let last = self.filters.last_mut().expect("initial filter").to_mut();
        let mut path = Vec::new();
        let mut value = fp;
        let mut bucket = hash as usize % (last.len() / size);
        for step in 0..self.iterations as usize {
            if let Err(error) = charge(work, size + 1) {
                for (at, prior) in path.into_iter().rev() {
                    last[at] = prior;
                }
                return Err(error);
            }
            let at = bucket * size + step % size;
            path.push((at, last[at]));
            std::mem::swap(&mut last[at], &mut value);
            bucket = alternate(bucket as u64, value) as usize % (last.len() / size);
            let start = bucket * size;
            if let Some(empty) = last[start..start + size].iter().position(|b| *b == 0) {
                last[start + empty] = value;
                self.items += 1;
                return Ok(true);
            }
        }
        for (at, value) in path.into_iter().rev() {
            last[at] = value;
        }
        if self.expansion == 0 {
            return Err(super::SketchError::Full.invalid());
        }
        if self.filters.len() == u16::MAX as usize {
            return Err(invalid("ERR allocation failed"));
        }
        // RDB version four preserves each subfilter's size independently.
        // Future growth is based on the configured base, not the last layer.
        let n = u64::from(self.expansion)
            .checked_pow(self.filters.len() as u32)
            .and_then(|growth| self.buckets.checked_mul(growth))
            .filter(|buckets| *buckets <= 0x00ff_ffff_ffff_ffff)
            .and_then(|buckets| usize::try_from(buckets).ok())
            .and_then(|buckets| buckets.checked_mul(size))
            .ok_or_else(|| invalid("ERR allocation failed"))?;
        if BOUNDED && self.info().bytes.saturating_add(n).saturating_add(16) > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        let mut next = zeros(n)?;
        let at = free(&next, size, hash, fp).expect("empty filter");
        next[at] = fp;
        self.filters.push(Cow::Owned(next));
        self.items += 1;
        Ok(true)
    }
    pub fn delete(&mut self, item: &[u8]) -> bool {
        let hash = hash64(item, 0);
        let fp = (hash % 255 + 1) as u8;
        let size = self.bucket_size as usize;
        for filter in self.filters.iter_mut().rev() {
            for h in [hash, alternate(hash, fp)] {
                let start = h as usize % (filter.len() / size) * size;
                if let Some(i) = filter[start..start + size].iter().position(|b| *b == fp) {
                    filter.to_mut()[start + i] = 0;
                    self.items -= 1;
                    self.deleted += 1;
                    if self.filters.len() > 1 && self.deleted as f64 > self.items as f64 * 0.1 {
                        self.compact(false);
                    }
                    return true;
                }
            }
        }
        false
    }
    /// Conservative bound of bytes visited and candidate bucket probes when
    /// compacting newer physical layers into older layers.
    pub fn compaction_work(&self) -> usize {
        self.filters
            .iter()
            .enumerate()
            .skip(1)
            .fold(0usize, |work, (index, filter)| {
                work.saturating_add(
                    filter.len().saturating_mul(
                        2 + index
                            .saturating_mul(self.bucket_size as usize)
                            .saturating_mul(2),
                    ),
                )
            })
    }
    pub fn delete_bounded(
        &mut self,
        item: &[u8],
        byte_limit: usize,
        work: usize,
    ) -> io::Result<bool> {
        if self.info().bytes > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        let probes = self
            .filters
            .len()
            .saturating_mul(self.bucket_size as usize)
            .saturating_mul(2);
        let compact = self.filters.len() > 1
            && self.deleted.saturating_add(1) as f64 > self.items.saturating_sub(1) as f64 * 0.1;
        if probes.saturating_add(if compact { self.compaction_work() } else { 0 }) > work {
            return Err(crate::resource_limit("sketch update exceeds work budget"));
        }
        Ok(self.delete(item))
    }
    pub fn compact_bounded(
        &mut self,
        keep_going: bool,
        byte_limit: usize,
        work: usize,
    ) -> io::Result<()> {
        if self.info().bytes > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        if self.compaction_work() > work {
            return Err(crate::resource_limit("sketch update exceeds work budget"));
        }
        self.compact(keep_going);
        Ok(())
    }
    pub fn compact(&mut self, keep_going: bool) {
        let size = self.bucket_size as usize;
        for index in (1..self.filters.len()).rev() {
            let (older, current) = self.filters.split_at_mut(index);
            let current = current[0].to_mut();
            for (at, value) in current.iter_mut().enumerate().filter(|(_, v)| **v != 0) {
                let hash = (at / size) as u64;
                for filter in older.iter_mut() {
                    if let Some(slot) = free(filter, size, hash, *value) {
                        filter.to_mut()[slot] = *value;
                        *value = 0;
                        break;
                    }
                }
            }
            if current.iter().all(|b| *b == 0) {
                if index == self.filters.len() - 1 {
                    self.filters.pop();
                }
            } else if !keep_going {
                break;
            }
        }
        self.deleted = 0;
    }
    pub fn info(&self) -> CuckooInfo {
        CuckooInfo {
            bytes: 40 + self.filters.iter().map(|f| 16 + f.len()).sum::<usize>(),
            buckets: self.buckets,
            filters: self.filters.len(),
        }
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        for n in [self.bucket_size, self.iterations, self.expansion] {
            out.extend(n.to_le_bytes());
        }
        for n in [self.buckets, self.items, self.deleted] {
            out.extend(n.to_le_bytes());
        }
        out.extend((self.filters.len() as u32).to_le_bytes());
        for filter in &self.filters {
            append(out, filter)?;
        }
        Ok(())
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let bucket_size = rd.u32()?;
        let iterations = rd.u32()?;
        let expansion = rd.u32()?;
        let buckets = rd.u64()?;
        let items = rd.u64()?;
        let deleted = rd.u64()?;
        let n = rd.u32()? as usize;
        if bucket_size == 0 || n == 0 || n > rd.0.len() / 4 {
            return Err(corrupt());
        }
        let mut filters = Vec::new();
        for _ in 0..n {
            let f = rd.bytes()?;
            if f.is_empty() || !f.len().is_multiple_of(bucket_size as usize) {
                return Err(corrupt());
            }
            filters.push(Cow::Borrowed(f));
        }
        Self::from_parts(
            bucket_size,
            iterations,
            expansion,
            buckets,
            items,
            deleted,
            filters,
        )
    }
}
impl Cuckoo<'_> {
    pub fn debug(&self) -> String {
        format!(
            "bktsize:{} buckets:{} items:{} deletes:{} filters:{} max_iterations:{} expansion:{}",
            self.bucket_size,
            self.buckets,
            self.items,
            self.deleted,
            self.filters.len(),
            self.iterations,
            self.expansion
        )
    }
    pub fn dump(&self, cursor: i64) -> io::Result<(i64, Option<Cow<'_, [u8]>>)> {
        if cursor < 0 {
            return Err(invalid("Invalid position"));
        }
        if self.items == 0 {
            return Ok((0, None));
        }
        if cursor == 0 {
            let mut bytes = Vec::new();
            for n in [
                self.items,
                self.buckets,
                self.deleted,
                self.filters.len() as u64,
            ] {
                bytes.extend(n.to_le_bytes());
            }
            for n in [self.bucket_size, self.iterations, self.expansion] {
                bytes.extend((n as u16).to_le_bytes());
            }
            return Ok((1, Some(Cow::Owned(bytes))));
        }
        let mut offset = (cursor - 1) as usize;
        for f in &self.filters {
            if offset < f.len() {
                // The module returns an entire small subfilter even when a
                // caller starts from an interior cursor.
                let start = if f.len() <= 16 * 1024 * 1024 {
                    0
                } else {
                    offset
                };
                let n = (f.len() - start).min(16 * 1024 * 1024);
                return Ok((cursor + n as i64, Some(Cow::Borrowed(&f[start..start + n]))));
            }
            offset -= f.len();
        }
        Ok((0, None))
    }
    pub fn from_dump(bytes: &[u8]) -> io::Result<Cuckoo<'static>> {
        Self::from_dump_impl::<false>(bytes, 0)
    }
    pub fn from_dump_bounded(bytes: &[u8], byte_limit: usize) -> io::Result<Cuckoo<'static>> {
        Self::from_dump_impl::<true>(bytes, byte_limit)
    }
    fn from_dump_impl<const BOUNDED: bool>(
        bytes: &[u8],
        byte_limit: usize,
    ) -> io::Result<Cuckoo<'static>> {
        if bytes.len() != 38 {
            return Err(invalid("Invalid header"));
        }
        let mut rd = Reader(bytes);
        let items = rd.u64()?;
        let buckets = rd.u64()?;
        let deleted = rd.u64()?;
        let n = rd.u64()?;
        let bucket = u32::from(u16::from_le_bytes(take_array(&mut rd.0)?));
        let iterations = u32::from(u16::from_le_bytes(take_array(&mut rd.0)?));
        let expansion = u32::from(u16::from_le_bytes(take_array(&mut rd.0)?));
        if buckets == 0
            || !buckets.is_power_of_two()
            || n == 0
            || n > u16::MAX as u64
            || bucket == 0
            || bucket > 255
            || iterations == 0
            || expansion > 32768
            || expansion == 0 && n != 1
        {
            return Err(invalid("Couldn't create filter!"));
        }
        let mut length = usize::try_from(buckets)
            .ok()
            .and_then(|n| n.checked_mul(bucket as usize))
            .ok_or_else(|| invalid("Couldn't create filter!"))?;
        let mut filters = Vec::new();
        let mut allocated = 40usize;
        for i in 0..n {
            if BOUNDED {
                allocated = allocated.saturating_add(length).saturating_add(16);
                if allocated > byte_limit {
                    return Err(crate::resource_limit("sketch exceeds value budget"));
                }
            }
            filters.push(Cow::Owned(zeros(length)?));
            if i + 1 < n {
                length = length
                    .checked_mul(expansion as usize)
                    .ok_or_else(|| invalid("Couldn't create filter!"))?;
            }
        }
        Ok(Cuckoo {
            items,
            deleted,
            buckets,
            bucket_size: bucket,
            iterations,
            expansion,
            filters,
        })
    }
    pub fn load_chunk(&mut self, cursor: i64, bytes: &[u8]) -> io::Result<()> {
        let offset = cursor
            .checked_sub(bytes.len() as i64)
            .and_then(|n| n.checked_sub(1));
        let Some(mut offset) = offset
            .and_then(|n| usize::try_from(n).ok())
            .filter(|_| !bytes.is_empty())
        else {
            return Err(invalid("Couldn't load chunk!"));
        };
        for f in &mut self.filters {
            if offset < f.len() {
                let Some(end) = offset.checked_add(bytes.len()).filter(|n| *n <= f.len()) else {
                    break;
                };
                f.to_mut()[offset..end].copy_from_slice(bytes);
                return Ok(());
            }
            offset -= f.len();
        }
        Err(invalid("Couldn't load chunk!"))
    }
}
