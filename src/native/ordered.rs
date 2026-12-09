//! Sorted hashes and sets share a sparse index over their packed records.
use super::{
    Change, ESC, corrupt,
    packed::{self, Pack},
};
use std::{cmp::Ordering, io};

const STRIDE: usize = 16;
const INDEX_MIN: usize = 64;
const OFFSET_BYTES: usize = size_of::<u64>();

#[derive(Clone, Copy)]
pub(super) struct Ordered<'a> {
    pub pack: Pack<'a>,
    index: &'a [u8],
}

impl<'a> Ordered<'a> {
    #[inline]
    pub fn is_indexed(value: Option<&[u8]>, tag: u8) -> bool {
        value.is_some_and(|bytes| bytes.starts_with(&[ESC, tag.to_ascii_uppercase()]))
    }

    #[inline(never)]
    pub fn find_indexed<const N: usize>(
        value: Option<&'a [u8]>,
        tag: u8,
        name: &[u8],
    ) -> io::Result<Option<[&'a [u8]; N]>> {
        Self::open(value, tag)?.find(name)
    }

    pub fn open(value: Option<&'a [u8]>, tag: u8) -> io::Result<Self> {
        let indexed = Self::is_indexed(value, tag);
        let expected = if indexed {
            tag.to_ascii_uppercase()
        } else {
            tag
        };
        let mut pack = Pack::open(value, expected)?;
        let index = if indexed {
            if pack.count < INDEX_MIN {
                return Err(corrupt());
            }
            let (index, data) = pack
                .data
                .split_at_checked(index_size(pack.count))
                .ok_or_else(corrupt)?;
            pack.data = data;
            index
        } else {
            &[]
        };
        if pack.count > pack.data.len() / 4 {
            return Err(corrupt());
        }
        Ok(Self { pack, index })
    }

    pub fn find<const N: usize>(self, name: &[u8]) -> io::Result<Option<[&'a [u8]; N]>> {
        let mut pack = self.pack;
        let mut end = pack.count;
        if !self.index.is_empty() {
            // Find the last indexed block whose first key is <= the requested key.
            let mut low = 0;
            let mut high = self.index.len() / OFFSET_BYTES;
            while low < high {
                let mid = low.midpoint(high);
                let mut probe = self.block(mid + 1)?;
                if probe.one()? <= name {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            if low != 0 {
                pack = self.block(low)?;
            }
            end = (end - low * STRIDE).min(STRIDE);
        }
        for _ in 0..end {
            let record = take::<N>(&mut pack)?;
            if record[0] >= name {
                return Ok((record[0] == name).then_some(record));
            }
        }
        Ok(None)
    }

    fn block(self, number: usize) -> io::Result<Pack<'a>> {
        let index = (number - 1) * OFFSET_BYTES;
        let offset =
            u64::from_le_bytes(self.index[index..index + OFFSET_BYTES].try_into().unwrap());
        let data = self.pack.data.get(offset as usize..).ok_or_else(corrupt)?;
        Ok(Pack { data, ..self.pack })
    }

    /// Rewrite a single entry without allocating a temporary tree. Records
    /// preceding and following the edit remain in order.
    pub fn edit_one<const N: usize>(
        self,
        tag: u8,
        name: &'a [u8],
        replacement: Option<[&'a [u8]; N]>,
    ) -> io::Result<(Change<Vec<u8>>, usize)> {
        let previous = self.find(name)?;
        if previous == replacement {
            return Ok((Change::Keep, 0));
        }
        let added = usize::from(previous.is_none());
        let removed = usize::from(replacement.is_none());
        let count = (self.pack.count - removed)
            .checked_add(added)
            .ok_or_else(corrupt)?;
        if count == 0 {
            return Ok((Change::Delete, removed));
        }
        let old_size = previous.as_ref().map_or(0, record_size);
        let new_size = replacement.as_ref().map_or(0, record_size);
        let payload = (self.pack.data.len() - old_size)
            .checked_add(new_size)
            .ok_or_else(corrupt)?;
        let mut writer = Writer::new(tag, count, payload)?;
        let mut pack = self.pack;
        let mut insert = replacement;
        let mut last: Option<&[u8]> = None;
        for _ in 0..pack.count {
            let record = take::<N>(&mut pack)?;
            if last.is_some_and(|last| last >= record[0]) {
                return Err(corrupt());
            }
            last = Some(record[0]);
            let order = record[0].cmp(name);
            if order != Ordering::Less
                && let Some(value) = insert.take()
            {
                writer.push(value)?;
            }
            if order != Ordering::Equal {
                writer.push(record)?;
            }
        }
        pack.done()?;
        if let Some(value) = insert {
            writer.push(value)?;
        }
        if writer.written != count {
            return Err(corrupt());
        }
        Ok((writer.finish(), added + removed))
    }
}

fn take<'a, const N: usize>(pack: &mut Pack<'a>) -> io::Result<[&'a [u8]; N]> {
    let mut fields = [&[][..]; N];
    for field in &mut fields {
        *field = pack.one()?;
    }
    Ok(fields)
}

fn record_size<const N: usize>(fields: &[&[u8]; N]) -> usize {
    fields.iter().map(|v| 4 + v.len()).sum()
}

fn index_size(count: usize) -> usize {
    if count >= INDEX_MIN {
        ((count - 1) / STRIDE) * OFFSET_BYTES
    } else {
        0
    }
}

pub(super) struct Writer {
    out: Vec<u8>,
    data_start: usize,
    written: usize,
}

impl Writer {
    pub(super) fn new(tag: u8, count: usize, payload: usize) -> io::Result<Self> {
        let index = index_size(count);
        let data_start = 6 + index;
        let mut out = Vec::with_capacity(data_start.saturating_add(payload));
        packed::write_header(
            &mut out,
            if index != 0 {
                tag.to_ascii_uppercase()
            } else {
                tag
            },
            count,
        )?;
        out.resize(data_start, 0);
        Ok(Self {
            out,
            data_start,
            written: 0,
        })
    }
    pub(super) fn push<const N: usize>(&mut self, fields: [&[u8]; N]) -> io::Result<()> {
        if self.data_start != 6 && self.written != 0 && self.written.is_multiple_of(STRIDE) {
            let index = 6 + (self.written / STRIDE - 1) * OFFSET_BYTES;
            let offset = (self.out.len() - self.data_start) as u64;
            self.out
                .get_mut(index..index + OFFSET_BYTES)
                .ok_or_else(corrupt)?
                .copy_from_slice(&offset.to_le_bytes());
        }
        for field in fields {
            packed::append(&mut self.out, field)?;
        }
        self.written += 1;
        Ok(())
    }
    pub(super) fn finish(self) -> Change<Vec<u8>> {
        Change::set(self.out)
    }
}

pub(super) fn write<'a, const N: usize>(
    tag: u8,
    count: usize,
    records: impl IntoIterator<Item = [&'a [u8]; N]>,
) -> io::Result<Change<Vec<u8>>> {
    if count == 0 {
        return Ok(Change::Delete);
    }
    let mut writer = Writer::new(tag, count, count.saturating_mul(4 * N))?;
    for record in records {
        writer.push(record)?;
    }
    Ok(writer.finish())
}
