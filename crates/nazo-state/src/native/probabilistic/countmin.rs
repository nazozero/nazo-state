use super::{Cow, Reader, append, corrupt, hash32, invalid, io, zeros};
pub struct CountMin<'a> {
    pub width: u32,
    pub depth: u32,
    pub cell_size: u32,
    pub count: u64,
    cells: Cow<'a, [u8]>,
}
impl<'a> CountMin<'a> {
    /// Reconstruct the sketch's counters without rehashing observations or
    /// allocating a second, initially empty counter matrix.
    pub fn from_parts(
        width: u32,
        depth: u32,
        cell_size: u32,
        count: u64,
        cells: Cow<'a, [u8]>,
    ) -> io::Result<Self> {
        let size = (width as usize)
            .checked_mul(depth as usize)
            .and_then(|n| n.checked_mul(cell_size as usize));
        if width == 0
            || depth == 0
            || ![1, 2, 4, 8].contains(&cell_size)
            || size != Some(cells.len())
            || count > i64::MAX as u64
            || cell_size == 8
                && cells
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|raw| u64::from_le_bytes(*raw) > i64::MAX as u64)
        {
            return Err(corrupt());
        }
        Ok(Self {
            width,
            depth,
            cell_size,
            count,
            cells,
        })
    }
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }
    pub fn new(width: u32, depth: u32, cell_size: u32) -> io::Result<Self> {
        Self::new_impl::<false>(width, depth, cell_size, 0)
    }
    pub fn new_bounded(
        width: u32,
        depth: u32,
        cell_size: u32,
        byte_limit: usize,
    ) -> io::Result<Self> {
        Self::new_impl::<true>(width, depth, cell_size, byte_limit)
    }
    fn new_impl<const BOUNDED: bool>(
        width: u32,
        depth: u32,
        cell_size: u32,
        byte_limit: usize,
    ) -> io::Result<Self> {
        if width == 0 || depth == 0 {
            return Err(invalid("CMS: invalid width/depth"));
        }
        if ![1, 2, 4, 8].contains(&cell_size) {
            return Err(invalid("CMS: CELL_SIZE must be 1, 2, 4 or 8"));
        }
        let n = (width as usize)
            .checked_mul(depth as usize)
            .and_then(|n| n.checked_mul(cell_size as usize))
            .ok_or_else(|| invalid("CMS: allocation failed"))?;
        if BOUNDED && n.saturating_add(26) > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        Ok(Self {
            width,
            depth,
            cell_size,
            count: 0,
            cells: Cow::Owned(zeros(n)?),
        })
    }
    fn cell(&self, i: usize) -> u64 {
        let n = self.cell_size as usize;
        let mut raw = [0; 8];
        raw[..n].copy_from_slice(&self.cells[i * n..(i + 1) * n]);
        u64::from_le_bytes(raw)
    }
    fn set(&mut self, i: usize, value: u64) {
        let n = self.cell_size as usize;
        self.cells.to_mut()[i * n..(i + 1) * n].copy_from_slice(&value.to_le_bytes()[..n]);
    }
    fn indexes<'b>(&self, item: &'b [u8]) -> impl Iterator<Item = usize> + use<'b> {
        let width = self.width;
        (0..self.depth)
            .map(move |row| (hash32(item, row) % width) as usize + row as usize * width as usize)
    }
    pub fn query(&self, item: &[u8]) -> u64 {
        self.indexes(item).map(|i| self.cell(i)).min().unwrap_or(0)
    }
    pub fn increment(&mut self, item: &[u8], delta: i64) -> io::Result<u64> {
        let target = self
            .count
            .checked_add_signed(delta)
            .filter(|n| *n <= i64::MAX as u64)
            .ok_or_else(|| {
                invalid(if delta >= 0 {
                    "CMS: INCRBY overflow"
                } else {
                    "CMS: INCRBY underflow"
                })
            })?;
        let max = if self.cell_size == 8 {
            u64::MAX
        } else {
            (1u64 << (8 * self.cell_size)) - 1
        };

        let mut minimum = u64::MAX;
        for i in self.indexes(item) {
            let v = self
                .cell(i)
                .checked_add_signed(delta)
                .filter(|n| *n <= max)
                .ok_or_else(|| {
                    invalid(if delta >= 0 {
                        "CMS: INCRBY overflow"
                    } else {
                        "CMS: INCRBY underflow"
                    })
                })?;
            minimum = minimum.min(v);
        }
        for i in self.indexes(item) {
            self.set(i, self.cell(i).wrapping_add_signed(delta));
        }
        self.count = target;
        Ok(minimum)
    }
    pub fn merge(&mut self, sources: &[(&Self, i64)]) -> io::Result<()> {
        if sources
            .iter()
            .any(|(s, _)| s.width != self.width || s.depth != self.depth)
        {
            return Err(invalid("CMS: width/depth is not equal"));
        }
        let weighted = |at: Option<usize>| -> io::Result<u64> {
            let sum = sources
                .iter()
                .try_fold(0i128, |sum, (s, w)| {
                    sum.checked_add(i128::from(at.map_or(s.count, |i| s.cell(i))) * i128::from(*w))
                })
                .ok_or_else(|| invalid("CMS: overflow"))?;
            u64::try_from(sum).map_err(|_| invalid("CMS: underflow"))
        };
        let count = weighted(None)?;
        let max = if self.cell_size == 8 {
            u64::MAX
        } else {
            (1u64 << (8 * self.cell_size)) - 1
        };
        let cells = (0..self.width as usize * self.depth as usize)
            .map(|i| weighted(Some(i)))
            .collect::<io::Result<Vec<_>>>()?;
        if count > i64::MAX as u64 || cells.iter().any(|v| *v > max) {
            return Err(invalid("CMS: overflow"));
        }
        self.count = count;
        for (i, value) in cells.into_iter().enumerate() {
            self.set(i, value);
        }
        Ok(())
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        for n in [self.width, self.depth, self.cell_size] {
            out.extend(n.to_le_bytes());
        }
        out.extend(self.count.to_le_bytes());
        append(out, &self.cells)
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let width = rd.u32()?;
        let depth = rd.u32()?;
        let cell_size = rd.u32()?;
        let count = rd.u64()?;
        let cells = Cow::Borrowed(rd.bytes()?);
        if width == 0
            || depth == 0
            || ![1, 2, 4, 8].contains(&cell_size)
            || (width as usize)
                .checked_mul(depth as usize)
                .and_then(|n| n.checked_mul(cell_size as usize))
                != Some(cells.len())
        {
            return Err(corrupt());
        }
        Ok(Self {
            width,
            depth,
            cell_size,
            count,
            cells,
        })
    }
}
