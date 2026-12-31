//! Immutable logical rows in member order. Graph edges belong to DiskANN.
use super::{Embedding, Encoding, VECTOR, VectorInfo, corrupt};
use crate::native::packed::{Pack, append, header, take, take_array};
use std::{borrow::Cow, io};
fn num(data: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take_array(data)?) as usize)
}
fn part<'a>(data: &mut &'a [u8], len: usize) -> io::Result<&'a [u8]> {
    let (a, b) = data.split_at_checked(len).ok_or_else(corrupt)?;
    *data = b;
    Ok(a)
}

#[derive(Clone, Copy)]
pub(super) struct Config {
    pub dim: usize,
    pub input_dim: usize,
    pub enc: Encoding,
    pub m: usize,
    pub uid: u64,
    pub serial: u64,
    pub attrs: usize,
}

const LOGICAL: u8 = 0x84;

pub(super) struct View<'a> {
    pub config: Config,
    pub count: usize,
    pub projection: Option<&'a [u8]>,
    pub ef: usize,
    node_ids: &'a [u8],
    offsets: &'a [u8],
    body: &'a [u8],
}

pub(super) struct Row<'a> {
    pub member: &'a [u8],
    pub attr: Option<&'a [u8]>,
    pub embedding: Embedding<'a>,
}

impl<'a> View<'a> {
    pub fn open(value: &'a [u8]) -> io::Result<Self> {
        let pack = Pack::open(Some(value), VECTOR)?;
        let count = pack.count;
        let mut d = pack.data;
        let dim = num(&mut d)?;
        let input_dim = num(&mut d)?;
        let enc = Encoding::from_byte(take_array::<1>(&mut d)?[0])?;
        let format = take_array::<1>(&mut d)?[0];
        if format != LOGICAL {
            return Err(corrupt());
        }
        let m = num(&mut d)?;
        let uid = u64::from_le_bytes(take_array(&mut d)?);
        let serial = u64::from_le_bytes(take_array(&mut d)?);
        let attrs = num(&mut d)?;
        let ef = num(&mut d)?;
        if !(1..=super::MAX_VECTOR_DIMENSIONS).contains(&dim)
            || !super::VectorAdd::M_RANGE.contains(&m)
            || attrs > count
        {
            return Err(corrupt());
        }
        let (projection, node_ids) = {
            let projection = take(&mut d)?;
            validate_projection(dim, input_dim, projection)?;
            (
                (!projection.is_empty()).then_some(projection),
                part(&mut d, count.checked_mul(8).ok_or_else(corrupt)?)?,
            )
        };
        let offsets = part(&mut d, node_ids.len())?;
        Ok(Self {
            config: Config {
                dim,
                input_dim,
                enc,
                m,
                uid,
                serial,
                attrs,
            },
            count,
            projection,
            ef,
            node_ids,
            offsets,
            body: d,
        })
    }

    pub fn info(&self) -> VectorInfo {
        let c = self.config;
        VectorInfo {
            encoding: c.enc,
            m: c.m,
            dim: c.dim,
            input: c.input_dim.max(c.dim),
            count: self.count,
            level: 1,
            attrs: c.attrs,
            uid: c.uid,
            serial: c.serial,
        }
    }

    pub fn node_id(&self, id: usize) -> io::Result<u64> {
        if id >= self.count {
            return Err(corrupt());
        }
        Ok(u64::from_le_bytes(
            self.node_ids[id * 8..id * 8 + 8].try_into().unwrap(),
        ))
    }

    fn offset(&self, id: usize) -> io::Result<usize> {
        let bytes = self.offsets.get(id * 8..id * 8 + 8).ok_or_else(corrupt)?;
        usize::try_from(u64::from_le_bytes(bytes.try_into().unwrap())).map_err(|_| corrupt())
    }

    fn raw_row(&self, id: usize) -> io::Result<&'a [u8]> {
        if id >= self.count {
            return Err(corrupt());
        }
        let start = self.offset(id)?;
        let end = if id + 1 == self.count {
            self.body.len()
        } else {
            self.offset(id + 1)?
        };
        self.body.get(start..end).ok_or_else(corrupt)
    }

    pub fn row(&self, id: usize) -> io::Result<Row<'a>> {
        let mut d = self.raw_row(id)?;
        let member = take(&mut d)?;
        let attr_size = num(&mut d)?;
        let attr = if attr_size == u32::MAX as usize {
            None
        } else {
            Some(part(&mut d, attr_size)?)
        };
        let l2 = f32::from_le_bytes(take_array(&mut d)?);
        let range = f32::from_le_bytes(take_array(&mut d)?);
        let coords = part(&mut d, self.config.enc.bytes(self.config.dim))?;
        if !d.is_empty() {
            return Err(corrupt());
        }
        Ok(Row {
            member,
            attr,
            embedding: Embedding {
                l2,
                range,
                data: Cow::Borrowed(coords),
            },
        })
    }

    pub fn find(&self, member: &[u8]) -> io::Result<Option<(usize, Row<'a>)>> {
        let (pos, row) = self.lower_bound(member)?;
        Ok(row.map(|row| (pos, row)))
    }

    pub(super) fn lower_bound(&self, member: &[u8]) -> io::Result<(usize, Option<Row<'a>>)> {
        let (mut a, mut b) = (0, self.count);
        while a < b {
            let mid = a + (b - a) / 2;
            let row = self.row(mid)?;
            match row.member.cmp(member) {
                std::cmp::Ordering::Equal => return Ok((mid, Some(row))),
                std::cmp::Ordering::Greater => b = mid,
                std::cmp::Ordering::Less => a = mid + 1,
            }
        }
        Ok((a, None))
    }

    pub(super) fn edit_logical(
        &self,
        member: &[u8],
        previous: Option<&(usize, Row<'_>)>,
        embedding: Option<&Embedding<'_>>,
        attr: Option<&[u8]>,
    ) -> io::Result<Vec<u8>> {
        let count = self.count - usize::from(previous.is_some()) + usize::from(embedding.is_some());
        let mut c = self.config;
        c.attrs = c.attrs - usize::from(previous.is_some_and(|(_, row)| row.attr.is_some()))
            + usize::from(attr.is_some());
        // This generation follows the resident counter, independently of node IDs.
        c.serial = c.serial.wrapping_add(1);
        let mut image = LogicalImage::new(c, count, self.ef, self.projection)?;
        image.out.reserve(self.body.len());
        let mut pending = if let Some(value) = embedding {
            let uid = if let Some((i, row)) = previous
                && value.matches(row.embedding.l2, row.embedding.range, |bytes| {
                    bytes == row.embedding.data.as_ref()
                }) {
                self.node_id(*i)?
            } else {
                self.node_ids
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|id| u64::from_le_bytes(*id))
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .filter(|&id| id != u64::MAX)
                    .ok_or_else(corrupt)?
            };
            Some((uid, value))
        } else {
            None
        };
        for id in 0..self.count {
            if previous.is_some_and(|(i, _)| *i == id) {
                continue;
            }
            let row = self.row(id)?;
            if member <= row.member
                && let Some((uid, value)) = pending.take()
            {
                image.push(uid, member, attr, value)?;
            }
            image.push(self.node_id(id)?, row.member, row.attr, &row.embedding)?;
        }
        if let Some((uid, value)) = pending {
            image.push(uid, member, attr, value)?;
        }
        Ok(image.finish())
    }
}

pub(super) fn projection_bytes(dim: usize, input: usize) -> Option<usize> {
    input.checked_mul(dim)?.checked_mul(size_of::<f32>())
}

pub(super) fn validate_projection(dim: usize, input: usize, matrix: &[u8]) -> io::Result<()> {
    if (input != 0 && !(dim..=super::MAX_VECTOR_DIMENSIONS).contains(&input))
        || (!matrix.is_empty() && projection_bytes(dim, input) != Some(matrix.len()))
    {
        return Err(corrupt());
    }
    Ok(())
}

fn write_embedding(
    out: &mut Vec<u8>,
    member: &[u8],
    attr: Option<&[u8]>,
    embedding: &Embedding<'_>,
) -> io::Result<()> {
    append(out, member)?;
    if let Some(attr) = attr {
        append(out, attr)?;
    } else {
        out.extend(u32::MAX.to_le_bytes());
    }
    out.extend(embedding.l2.to_le_bytes());
    out.extend(embedding.range.to_le_bytes());
    out.extend_from_slice(&embedding.data);
    Ok(())
}

/// Write one logical image in member order. The ID and offset directories are filled
/// in place. Offsets stay wide even when the image exceeds four GiB.
pub(super) struct LogicalImage {
    out: Vec<u8>,
    ids: usize,
    count: usize,
    next: usize,
}

impl LogicalImage {
    pub(super) fn new(
        c: Config,
        count: usize,
        ef: usize,
        projection: Option<&[u8]>,
    ) -> io::Result<Self> {
        let mut out = header(VECTOR, count)?;
        out.extend((c.dim as u32).to_le_bytes());
        out.extend((c.input_dim as u32).to_le_bytes());
        out.push(c.enc as u8);
        out.push(LOGICAL);
        out.extend((c.m as u32).to_le_bytes());
        out.extend(c.uid.to_le_bytes());
        out.extend(c.serial.to_le_bytes());
        out.extend((c.attrs as u32).to_le_bytes());
        out.extend((ef as u32).to_le_bytes());
        append(&mut out, projection.unwrap_or_default())?;
        let ids = out.len();
        out.resize(
            count
                .checked_mul(16)
                .and_then(|len| ids.checked_add(len))
                .ok_or_else(corrupt)?,
            0,
        );
        Ok(Self {
            out,
            ids,
            count,
            next: 0,
        })
    }

    pub(super) fn push(
        &mut self,
        id: u64,
        member: &[u8],
        attr: Option<&[u8]>,
        embedding: &Embedding<'_>,
    ) -> io::Result<()> {
        let i = self.next;
        self.next += 1;
        let off = self.ids + i * 8;
        let index = off + self.count * 8;
        let offset = (self.out.len() - self.ids - self.count * 16) as u64;
        self.out[off..off + 8].copy_from_slice(&id.to_le_bytes());
        self.out[index..index + 8].copy_from_slice(&offset.to_le_bytes());
        write_embedding(&mut self.out, member, attr, embedding)?;
        Ok(())
    }

    pub(super) fn finish(self) -> Vec<u8> {
        debug_assert_eq!(self.next, self.count);
        self.out
    }
}
