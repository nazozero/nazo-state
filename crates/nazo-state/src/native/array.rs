//! Sparse unsigned-index arrays. The fixed-width directory borrows values and
//! supports point lookups without materializing the array or its empty span.
use super::{Change, Native, NativeBackend, corrupt, invalid, wrong_type};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const HEADER: usize = 44;
const SLICE: usize = 24;
const RECORD: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrayConfig {
    pub slice_size: u32,
    pub sparse_max: u32,
    pub sparse_min: u32,
}

impl Default for ArrayConfig {
    fn default() -> Self {
        Self {
            slice_size: 4096,
            sparse_max: 10,
            sparse_min: 5,
        }
    }
}

pub(crate) struct ArraySettings(std::sync::atomic::AtomicU64);
impl Default for ArraySettings {
    fn default() -> Self {
        Self(std::sync::atomic::AtomicU64::new(
            ArrayConfig::default().packed(),
        ))
    }
}
impl ArraySettings {
    fn get(&self) -> ArrayConfig {
        let bits = self.0.load(std::sync::atomic::Ordering::Relaxed);
        ArrayConfig {
            slice_size: bits as u32,
            sparse_max: (bits >> 32) as u16 as u32,
            sparse_min: (bits >> 48) as u16 as u32,
        }
    }
    fn set(&self, config: ArrayConfig) -> io::Result<()> {
        config.validate()?;
        self.0
            .store(config.packed(), std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}
impl ArrayConfig {
    fn packed(self) -> u64 {
        u64::from(self.slice_size)
            | u64::from(self.sparse_max) << 32
            | u64::from(self.sparse_min) << 48
    }
    pub fn validate(self) -> io::Result<()> {
        if !(256..=65536).contains(&self.slice_size) {
            return Err(invalid("array-slice-size must be between 256 and 65536"));
        }
        if !self.slice_size.is_power_of_two() {
            return Err(invalid("array-slice-size must be a power of two"));
        }
        if self.sparse_max > 256 || self.sparse_min > 256 {
            return Err(invalid("array sparse thresholds must be between 0 and 256"));
        }
        if self.sparse_max != 0 && self.sparse_min >= self.sparse_max {
            return Err(invalid(
                "array-sparse-kmax must be greater than array-sparse-kmin when non-zero",
            ));
        }
        Ok(())
    }
}
impl crate::ByteStore {
    pub fn array_config(&self) -> ArrayConfig {
        self.array_settings.get()
    }
    pub fn set_array_config(&self, config: ArrayConfig) -> io::Result<()> {
        self.array_settings.set(config)
    }
}

fn u32_at(bytes: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(at..at + 4)
            .ok_or_else(corrupt)?
            .try_into()
            .unwrap(),
    ))
}
fn u64_at(bytes: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from_le_bytes(
        bytes
            .get(at..at + 8)
            .ok_or_else(corrupt)?
            .try_into()
            .unwrap(),
    ))
}

#[derive(Clone, Copy)]
pub struct ArrayView<'a> {
    pub present: bool,
    pub len: u64,
    pub cursor: Option<u64>,
    pub slice_size: u32,
    pub directory_capacity: u32,
    pub super_blocks: u32,
    super_directory: bool,
    slices: &'a [u8],
    records: &'a [u8],
    data: &'a [u8],
}

impl<'a> ArrayView<'a> {
    pub fn open(raw: Option<&'a [u8]>) -> io::Result<Self> {
        let Some(raw) = raw else {
            return Ok(Self {
                present: false,
                len: 0,
                cursor: None,
                slice_size: 4096,
                directory_capacity: 0,
                super_blocks: 0,
                super_directory: false,
                slices: &[],
                records: &[],
                data: &[],
            });
        };
        if !raw.starts_with(&[super::ESC, b'a']) {
            return Err(wrong_type());
        }
        if raw.len() < HEADER || raw[2] != 1 || raw[3] > 1 {
            return Err(corrupt());
        }
        let count = usize::try_from(u64_at(raw, 4)?).map_err(|_| corrupt())?;
        let slice_count = u32_at(raw, 40)? as usize;
        let slice_end = slice_count
            .checked_mul(SLICE)
            .and_then(|n| n.checked_add(HEADER))
            .ok_or_else(corrupt)?;
        let record_end = count
            .checked_mul(RECORD)
            .and_then(|n| n.checked_add(slice_end))
            .ok_or_else(corrupt)?;
        let (prefix, data) = raw.split_at_checked(record_end).ok_or_else(corrupt)?;
        let cursor = u64_at(raw, 20)?;
        let view = Self {
            present: true,
            len: u64_at(raw, 12)?,
            cursor: (cursor != u64::MAX).then_some(cursor),
            slice_size: u32_at(raw, 28)?,
            directory_capacity: u32_at(raw, 32)?,
            super_blocks: u32_at(raw, 36)?,
            super_directory: raw[3] == 1,
            slices: &prefix[HEADER..slice_end],
            records: &prefix[slice_end..],
            data,
        };
        if !view.slice_size.is_power_of_two()
            || !(256..=65536).contains(&view.slice_size)
            || count != 0 && u64_at(view.records, (count - 1) * RECORD + 8)? != data.len() as u64
            || count == 0 && !data.is_empty()
        {
            return Err(corrupt());
        }
        Ok(view)
    }
    pub fn count(self) -> usize {
        self.records.len() / RECORD
    }
    pub fn slice_count(self) -> usize {
        self.slices.len() / SLICE
    }
    pub fn materialization_work(self) -> usize {
        self.count().saturating_add(self.slice_count())
    }
    pub fn next_index(self) -> Option<u64> {
        match self.cursor {
            None => Some(0),
            Some(n) if n == u64::MAX - 1 => None,
            Some(n) => Some(n + 1),
        }
    }
    fn record(self, position: usize) -> io::Result<(u64, &'a [u8])> {
        let at = position.checked_mul(RECORD).ok_or_else(corrupt)?;
        let index = u64_at(self.records, at)?;
        let end = usize::try_from(u64_at(self.records, at + 8)?).map_err(|_| corrupt())?;
        let start = if position == 0 {
            0
        } else {
            usize::try_from(u64_at(self.records, at - 8)?).map_err(|_| corrupt())?
        };
        Ok((index, self.data.get(start..end).ok_or_else(corrupt)?))
    }
    fn lower(self, index: u64, inclusive: bool) -> io::Result<usize> {
        let (mut lo, mut hi) = (0, self.count());
        while lo < hi {
            let middle = lo + (hi - lo) / 2;
            let found = u64_at(self.records, middle * RECORD)?;
            if found < index || !inclusive && found == index {
                lo = middle + 1;
            } else {
                hi = middle;
            }
        }
        Ok(lo)
    }
    pub fn get(self, index: u64) -> io::Result<Option<&'a [u8]>> {
        let position = self.lower(index, true)?;
        if position == self.count() {
            return Ok(None);
        }
        let (found, value) = self.record(position)?;
        Ok((found == index).then_some(value))
    }
    pub fn range(self, start: u64, end: u64) -> io::Result<ArrayEntries<'a>> {
        Ok(ArrayEntries {
            view: self,
            lo: self.lower(start.min(end), true)?,
            hi: self.lower(start.max(end), false)?,
            reverse: start > end,
        })
    }
    pub fn entries(self) -> ArrayEntries<'a> {
        ArrayEntries {
            view: self,
            lo: 0,
            hi: self.count(),
            reverse: false,
        }
    }
    pub fn slice_statistics(self) -> io::Result<ArraySliceStatistics> {
        let mut stats = ArraySliceStatistics::default();
        for raw in self.slices.as_chunks::<SLICE>().0 {
            let capacity = u32_at(raw, 12)? as u64;
            let used = u32_at(raw, 16)? as u64;
            if raw[20] == 1 {
                stats.dense += 1;
                stats.dense_capacity += capacity;
                stats.dense_used += used;
            } else {
                stats.sparse += 1;
                stats.sparse_capacity += capacity;
            }
        }
        Ok(stats)
    }
}

pub struct ArrayEntries<'a> {
    view: ArrayView<'a>,
    lo: usize,
    hi: usize,
    reverse: bool,
}
impl<'a> Iterator for ArrayEntries<'a> {
    type Item = io::Result<(u64, &'a [u8])>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.lo == self.hi {
            return None;
        }
        let index = if self.reverse {
            self.hi -= 1;
            self.hi
        } else {
            let index = self.lo;
            self.lo += 1;
            index
        };
        Some(self.view.record(index))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.hi - self.lo;
        (n, Some(n))
    }
}
impl ExactSizeIterator for ArrayEntries<'_> {}

#[derive(Default)]
pub struct ArraySliceStatistics {
    pub dense: u64,
    pub sparse: u64,
    pub dense_capacity: u64,
    pub dense_used: u64,
    pub sparse_capacity: u64,
}

#[derive(Clone, Copy)]
struct Slice {
    offset: u32,
    capacity: u32,
    count: u32,
    dense: bool,
}
impl Slice {
    fn dense(offset: u32, size: u32) -> Self {
        Self {
            offset: offset.min(size - 8),
            capacity: 8,
            count: 0,
            dense: true,
        }
    }
    fn grow(&mut self, offset: u32, size: u32) {
        if offset < self.offset {
            let end = self.offset + self.capacity;
            self.capacity = (end - offset).next_power_of_two().max(8).min(size);
            self.offset = end.saturating_sub(self.capacity);
        } else if offset >= self.offset + self.capacity {
            while offset >= self.offset + self.capacity && self.capacity < size {
                self.capacity *= 2;
            }
            self.offset = self.offset.min(size - self.capacity);
        }
    }
}

/// Rebuild an array from its logical entries and insertion cursor.
///
/// Persistence formats do not carry the local slice layout. Reconstruct that
/// layout once using the receiving store's configuration. Repeated indices
/// replace earlier entries, as they do when loading a Redis array.
pub fn encode_array<'a>(
    entries: impl IntoIterator<Item = (u64, &'a [u8])>,
    cursor: Option<u64>,
    config: ArrayConfig,
) -> io::Result<Vec<u8>> {
    config.validate()?;
    if cursor == Some(u64::MAX) {
        return Err(invalid("invalid array insertion cursor"));
    }
    let mut array = ArrayState::new(config);
    array.cursor = cursor;
    for (index, value) in entries {
        if index == u64::MAX {
            return Err(invalid("invalid array index"));
        }
        array.set(index, value);
    }
    match array.encode()? {
        Change::Put { value, .. } => Ok(value),
        _ => Err(invalid("empty array cannot be persisted")),
    }
}

struct ArrayState<'a> {
    entries: BTreeMap<u64, &'a [u8]>,
    slices: BTreeMap<u64, Slice>,
    cursor: Option<u64>,
    config: ArrayConfig,
    super_directory: bool,
    directory_capacity: u32,
}
impl<'a> ArrayState<'a> {
    fn new(config: ArrayConfig) -> Self {
        Self {
            entries: BTreeMap::new(),
            slices: BTreeMap::new(),
            cursor: None,
            config,
            super_directory: false,
            directory_capacity: 0,
        }
    }
    fn open(raw: Option<&'a [u8]>, mut config: ArrayConfig) -> io::Result<Self> {
        let view = ArrayView::open(raw)?;
        if !view.present {
            return Ok(Self::new(config));
        }
        config.slice_size = view.slice_size;
        let mut slices = BTreeMap::new();
        for raw in view.slices.as_chunks::<SLICE>().0 {
            slices.insert(
                u64_at(raw, 0)?,
                Slice {
                    offset: u32_at(raw, 8)?,
                    capacity: u32_at(raw, 12)?,
                    count: u32_at(raw, 16)?,
                    dense: raw[20] == 1,
                },
            );
        }
        let entries: BTreeMap<_, _> = view.entries().collect::<io::Result<_>>()?;
        if entries.len() != view.count() {
            return Err(corrupt());
        }
        Ok(Self {
            entries,
            slices,
            cursor: view.cursor,
            config,
            super_directory: view.super_directory,
            directory_capacity: view.directory_capacity,
        })
    }
    fn len(&self) -> u64 {
        self.entries
            .last_key_value()
            .map_or(0, |(&index, _)| index + 1)
    }
    fn blocks(&self) -> usize {
        self.slices
            .keys()
            .map(|index| index / 2048)
            .collect::<BTreeSet<_>>()
            .len()
    }
    fn grow_directory(&mut self, slice: u64) {
        if !self.super_directory && slice >= 2048 {
            self.super_directory = true;
            self.directory_capacity = 4;
        }
        if self.super_directory {
            while self.directory_capacity < self.blocks() as u32 {
                self.directory_capacity *= 2;
            }
        } else {
            self.directory_capacity = self
                .directory_capacity
                .max((slice as u32 + 1).next_power_of_two());
        }
    }
    fn promote(&mut self, id: u64) {
        let base = id * u64::from(self.config.slice_size);
        let mut entries = self
            .entries
            .range(base..=base + u64::from(self.config.slice_size) - 1);
        let Some((&first, _)) = entries.next() else {
            self.slices
                .insert(id, Slice::dense(0, self.config.slice_size));
            return;
        };
        let last = entries.next_back().map_or(first, |(&index, _)| index);
        let size = ((last - first + 1) as u32).next_power_of_two().max(8);
        let slice = self.slices.get_mut(&id).unwrap();
        slice.dense = true;
        slice.capacity = size;
        slice.offset = ((first - base) as u32).min(self.config.slice_size - size);
    }
    fn prepare_contiguous(&mut self, start: u64, end: u64) {
        if self.config.sparse_max == 0 || start == end {
            return;
        }
        let size = u64::from(self.config.slice_size);
        for id in start / size..=end / size {
            let lo = start.max(id * size);
            let hi = end.min(id * size + size - 1);
            let span = hi - lo + 1;
            match self.slices.get(&id) {
                None if span > u64::from(self.config.sparse_max) => {
                    self.slices
                        .insert(id, Slice::dense((lo % size) as u32, self.config.slice_size));
                }
                Some(slice) if !slice.dense => {
                    let existing = self.entries.range(lo..=hi).count() as u64;
                    if u64::from(slice.count) + span - existing > u64::from(self.config.sparse_max)
                    {
                        self.promote(id);
                    }
                }
                _ => {}
            }
        }
    }
    fn set(&mut self, index: u64, value: &'a [u8]) {
        let size = self.config.slice_size;
        let id = index / u64::from(size);
        let offset = (index % u64::from(size)) as u32;
        let exists = self.entries.contains_key(&index);
        self.slices.entry(id).or_insert_with(|| {
            if self.config.sparse_max == 0 {
                Slice::dense(offset, size)
            } else {
                Slice {
                    offset: 0,
                    capacity: self.config.sparse_max.min(4),
                    count: 0,
                    dense: false,
                }
            }
        });
        if !exists && self.slices[&id].count >= self.config.sparse_max && !self.slices[&id].dense {
            self.promote(id);
        }
        let slice = self.slices.get_mut(&id).unwrap();
        if slice.dense {
            slice.grow(offset, size);
        } else if !exists && slice.count == slice.capacity {
            slice.capacity = (slice.capacity * 2).min(self.config.sparse_max);
        }
        slice.count += u32::from(!exists);
        self.entries.insert(index, value);
        self.grow_directory(id);
    }
    fn delete(&mut self, index: u64) -> bool {
        if self.entries.remove(&index).is_none() {
            return false;
        }
        let id = index / u64::from(self.config.slice_size);
        let slice = self.slices.get_mut(&id).unwrap();
        slice.count -= 1;
        if slice.count == 0 {
            self.slices.remove(&id);
            if !self.super_directory {
                self.directory_capacity = self
                    .slices
                    .last_key_value()
                    .map_or(0, |(&last, _)| (last as u32 + 1).next_power_of_two());
            }
        } else if slice.dense
            && self.config.sparse_max != 0
            && slice.count <= self.config.sparse_min
            && slice.count <= self.config.sparse_max
            && slice.capacity >= 4 * self.config.sparse_min
            && slice.capacity > 8
        {
            slice.dense = false;
            slice.offset = 0;
            slice.capacity = self.config.sparse_min;
        }
        true
    }
    fn encode(&self) -> io::Result<Change<Vec<u8>>> {
        if self.entries.is_empty() {
            return Ok(Change::Delete);
        }
        let mut out = Vec::new();
        out.extend_from_slice(&[super::ESC, b'a', 1, u8::from(self.super_directory)]);
        out.extend_from_slice(&(self.entries.len() as u64).to_le_bytes());
        out.extend_from_slice(&self.len().to_le_bytes());
        out.extend_from_slice(&self.cursor.unwrap_or(u64::MAX).to_le_bytes());
        out.extend_from_slice(&self.config.slice_size.to_le_bytes());
        out.extend_from_slice(&self.directory_capacity.to_le_bytes());
        out.extend_from_slice(
            &(if self.super_directory {
                self.blocks() as u32
            } else {
                0
            })
            .to_le_bytes(),
        );
        out.extend_from_slice(
            &u32::try_from(self.slices.len())
                .map_err(|_| invalid("ERR array too large"))?
                .to_le_bytes(),
        );
        for (&id, slice) in &self.slices {
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&slice.offset.to_le_bytes());
            out.extend_from_slice(&slice.capacity.to_le_bytes());
            out.extend_from_slice(&slice.count.to_le_bytes());
            out.extend_from_slice(&[u8::from(slice.dense), 0, 0, 0]);
        }
        let mut offset = 0u64;
        for (&index, value) in &self.entries {
            offset = offset
                .checked_add(value.len() as u64)
                .ok_or_else(|| invalid("ERR array too large"))?;
            out.extend_from_slice(&index.to_le_bytes());
            out.extend_from_slice(&offset.to_le_bytes());
        }
        for value in self.entries.values() {
            out.extend_from_slice(value);
        }
        Ok(Change::set(out))
    }
}

impl<B: NativeBackend> Native<B> {
    pub fn read_array<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(ArrayView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0.native_read(key, |raw| read(ArrayView::open(raw)?))?
    }
    pub fn read_array_projected<R>(
        &self,
        key: &[u8],
        read: impl FnOnce(ArrayView<'_>) -> io::Result<R>,
    ) -> io::Result<R> {
        self.0
            .native_read_projected(key, |raw| read(ArrayView::open(raw)?))?
    }
    pub fn arset(&self, key: &[u8], index: u64, values: &[&[u8]]) -> io::Result<usize> {
        let last = index
            .checked_add(values.len().saturating_sub(1) as u64)
            .filter(|last| *last != u64::MAX)
            .ok_or_else(|| invalid("ERR array index overflow"))?;
        if values.is_empty() {
            return Err(invalid("ERR at least one value is required"));
        }
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let before = array.entries.len();
            array.prepare_contiguous(index, last);
            for (position, value) in values.iter().enumerate() {
                array.set(index + position as u64, value);
            }
            Ok((array.encode()?, array.entries.len() - before))
        })
    }
    pub fn armset(&self, key: &[u8], values: &[(u64, &[u8])]) -> io::Result<usize> {
        if values.iter().any(|(index, _)| *index == u64::MAX) {
            return Err(invalid("ERR invalid array index"));
        }
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let before = array.entries.len();
            for &(index, value) in values {
                array.set(index, value);
            }
            Ok((array.encode()?, array.entries.len() - before))
        })
    }
    pub fn ardel(&self, key: &[u8], indices: &[u64]) -> io::Result<usize> {
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let count = indices.iter().filter(|&&index| array.delete(index)).count();
            Ok((
                if count == 0 {
                    Change::Keep
                } else {
                    array.encode()?
                },
                count,
            ))
        })
    }
    pub fn ardelrange(&self, key: &[u8], ranges: &[(u64, u64)]) -> io::Result<usize> {
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let before = array.entries.len();
            for &(start, end) in ranges {
                let indices: Vec<_> = array
                    .entries
                    .range(start.min(end)..=start.max(end))
                    .map(|(&index, _)| index)
                    .collect();
                for index in indices {
                    array.delete(index);
                }
            }
            let count = before - array.entries.len();
            Ok((
                if count == 0 {
                    Change::Keep
                } else {
                    array.encode()?
                },
                count,
            ))
        })
    }
    pub fn arseek(&self, key: &[u8], next: u64) -> io::Result<bool> {
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            if raw.is_none() {
                return Ok((Change::Keep, false));
            }
            array.cursor = next.checked_sub(1);
            Ok((array.encode()?, true))
        })
    }
    pub fn arinsert(&self, key: &[u8], values: &[&[u8]]) -> io::Result<u64> {
        if values.is_empty() {
            return Err(invalid("ERR at least one value is required"));
        }
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let first = array.cursor.map_or(Some(0), |index| index.checked_add(1));
            let last = first
                .and_then(|index| index.checked_add(values.len() as u64 - 1))
                .filter(|last| *last != u64::MAX)
                .ok_or_else(|| invalid("ERR insert index overflow"))?;
            let first = first.unwrap();
            array.prepare_contiguous(first, last);
            for (position, value) in values.iter().enumerate() {
                array.set(first + position as u64, value);
            }
            array.cursor = Some(last);
            Ok((array.encode()?, last))
        })
    }
    pub fn arring(&self, key: &[u8], size: u64, values: &[&[u8]]) -> io::Result<u64> {
        if size == 0 {
            return Err(invalid("ERR size must be positive"));
        }
        if values.is_empty() {
            return Err(invalid("ERR at least one value is required"));
        }
        let config = self.0.native_array_config();
        self.edit(key, |raw| {
            let mut array = ArrayState::open(raw, config)?;
            let span = array.len();
            if span != 0
                && (size < span
                    || size > span && array.cursor.is_some_and(|index| index + 1 < span))
            {
                let anchor = array.cursor.map_or(span - 1, |index| index % span);
                let mut index = anchor;
                let mut retained = Vec::new();
                while retained.len() < size.min(span) as usize {
                    let Some(&value) = array.entries.get(&index) else {
                        break;
                    };
                    retained.push(value);
                    index = if index == 0 { span - 1 } else { index - 1 };
                }
                array = ArrayState::new(config);
                for (index, value) in retained.into_iter().rev().enumerate() {
                    array.set(index as u64, value);
                    array.cursor = Some(index as u64);
                }
            }
            let mut index = 0;
            for value in values {
                index = array.cursor.map_or(0, |index| index + 1) % size;
                array.set(index, value);
                array.cursor = Some(index);
            }
            Ok((array.encode()?, index))
        })
    }
}
