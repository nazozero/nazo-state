use super::{ESC, corrupt, invalid, wrong_type};
use std::io;

// Lengths are fixed-width and little-endian. A read can skip any field without
// touching its contents. The count makes cardinality queries constant time.
#[derive(Clone, Copy)]
pub(super) struct Pack<'a> {
    pub count: usize,
    pub data: &'a [u8],
}
impl<'a> Pack<'a> {
    pub fn open(value: Option<&'a [u8]>, tag: u8) -> io::Result<Self> {
        let Some(bytes) = value else {
            return Ok(Self {
                count: 0,
                data: &[],
            });
        };
        if !bytes.starts_with(&[ESC, tag]) {
            return Err(wrong_type());
        }
        let mut data = &bytes[2..];
        let count = u32::from_le_bytes(take_array(&mut data)?) as usize;
        Ok(Self { count, data })
    }
    #[inline(always)]
    pub fn one(&mut self) -> io::Result<&'a [u8]> {
        take(&mut self.data)
    }
    pub fn done(self) -> io::Result<()> {
        if self.data.is_empty() {
            Ok(())
        } else {
            Err(corrupt())
        }
    }
}
#[inline(always)]
pub(super) fn take<'a>(input: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let size = u32::from_le_bytes(take_array(input)?) as usize;
    let (bytes, rest) = input.split_at_checked(size).ok_or_else(corrupt)?;
    *input = rest;
    Ok(bytes)
}
pub(super) fn take_array<const N: usize>(data: &mut &[u8]) -> io::Result<[u8; N]> {
    let (bytes, rest) = data.split_first_chunk::<N>().ok_or_else(corrupt)?;
    *data = rest;
    Ok(*bytes)
}
fn size(n: usize) -> io::Result<[u8; 4]> {
    Ok(u32::try_from(n)
        .map_err(|_| invalid("collection too large"))?
        .to_le_bytes())
}
pub(super) fn header(tag: u8, count: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(6);
    write_header(&mut out, tag, count)?;
    Ok(out)
}
pub(super) fn write_header(out: &mut Vec<u8>, tag: u8, count: usize) -> io::Result<()> {
    out.extend([ESC, tag]);
    out.extend(size(count)?);
    Ok(())
}
pub(super) fn append(out: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    out.extend(size(value.len())?);
    out.extend_from_slice(value);
    Ok(())
}
pub(super) fn range(len: usize, start: i64, stop: i64) -> std::ops::Range<usize> {
    let len = len as i128;
    let index = |n: i64| {
        if n < 0 {
            len + i128::from(n)
        } else {
            i128::from(n)
        }
    };
    let lo = index(start).clamp(0, len) as usize;
    let hi = (index(stop) + 1).clamp(0, len) as usize;
    lo..hi.max(lo)
}
