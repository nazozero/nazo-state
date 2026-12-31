use super::{Cow, Reader, SketchError, append, corrupt, hash32, invalid, io, zeros};
pub struct CountMin<'a> {
    pub width: u32,
    pub depth: u32,
    pub cell_size: u32,
    pub count: u64,
    cells: Cow<'a, [u8]>,
}
impl<'a> CountMin<'a> {
    fn bytes(width: u32, depth: u32, cell_size: u32) -> io::Result<usize> {
        if width == 0 || depth == 0 {
            return Err(invalid("CMS: invalid width/depth"));
        }
        if ![1, 2, 4, 8].contains(&cell_size) {
            return Err(invalid("CMS: CELL_SIZE must be 1, 2, 4 or 8"));
        }
        (width as usize)
            .checked_mul(depth as usize)
            .and_then(|n| n.checked_mul(cell_size as usize))
            .ok_or_else(|| invalid("CMS: allocation failed"))
    }
    fn cell_max(&self) -> u64 {
        u64::MAX >> (64 - 8 * self.cell_size)
    }
    /// Reconstruct the sketch's counters without rehashing observations or
    /// allocating a second, initially empty counter matrix.
    pub fn from_parts(
        width: u32,
        depth: u32,
        cell_size: u32,
        count: u64,
        cells: Cow<'a, [u8]>,
    ) -> io::Result<Self> {
        if Self::bytes(width, depth, cell_size).ok() != Some(cells.len())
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
        let n = Self::bytes(width, depth, cell_size)?;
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
        let checked = |value: u64, max| {
            value
                .checked_add_signed(delta)
                .filter(|n| *n <= max)
                .ok_or_else(|| {
                    invalid(if delta >= 0 {
                        "CMS: INCRBY overflow"
                    } else {
                        "CMS: INCRBY underflow"
                    })
                })
        };
        let target = checked(self.count, i64::MAX as u64)?;
        let max = self.cell_max();
        let mut minimum = u64::MAX;
        for i in self.indexes(item) {
            minimum = minimum.min(checked(self.cell(i), max)?);
        }
        for i in self.indexes(item) {
            self.set(i, self.cell(i).wrapping_add_signed(delta));
        }
        self.count = target;
        Ok(minimum)
    }
    pub fn merge(&mut self, sources: &[(&Self, i64)]) -> io::Result<()> {
        *self = self.merged(sources)?;
        Ok(())
    }
    pub(super) fn merged(&self, sources: &[(&Self, i64)]) -> io::Result<Self> {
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
                .ok_or_else(|| SketchError::MergeOverflow.invalid())?;
            u64::try_from(sum).map_err(|_| {
                if sum < 0 {
                    SketchError::MergeUnderflow
                } else {
                    SketchError::MergeOverflow
                }
                .invalid()
            })
        };
        let count = weighted(None)?;
        let max = self.cell_max();
        let mut result = Self::new(self.width, self.depth, self.cell_size)?;
        let size = self.cell_size as usize;
        let mut overflow = count > i64::MAX as u64;
        for (i, cell) in result.cells.to_mut().chunks_exact_mut(size).enumerate() {
            let value = weighted(Some(i))?;
            // Arithmetic errors in later cells take precedence over width overflow.
            overflow |= value > max;
            cell.copy_from_slice(&value.to_le_bytes()[..size]);
        }
        if overflow {
            return Err(SketchError::MergeOverflow.invalid());
        }
        result.count = count;
        Ok(result)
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
        if Self::bytes(width, depth, cell_size).ok() != Some(cells.len()) {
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
