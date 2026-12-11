//! Isolated frozen-parent encoding/hash helpers for the supplemental driver.
//! Reader/zeros/hash32: src/native/probabilistic.rs; arrays/size/append:
//! src/native/packed.rs; error helpers: src/native/mod.rs. All from exact
//! 6f3e7a0807aafeb78c6c3f14b57a4218d0695649, copied without algorithm changes.
#![allow(dead_code)]
use std::{borrow::Cow, io};
#[path = "cow_parent_6f3.rs"]
mod parent;
pub use parent::{TopK, TopKMember};

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(take_array(&mut self.0)?))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(take_array(&mut self.0)?))
    }
    fn float(&mut self) -> io::Result<f64> {
        Ok(f64::from_bits(self.u64()?))
    }
    fn bytes(&mut self) -> io::Result<&'a [u8]> {
        let n = self.u32()? as usize;
        let (raw, rest) = self.0.split_at_checked(n).ok_or_else(corrupt)?;
        self.0 = rest;
        Ok(raw)
    }
}
fn zeros(n: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(n)
        .map_err(|_| invalid("ERR allocation failed"))?;
    data.resize(n, 0);
    Ok(data)
}
pub fn hash32(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1e995;
    let mut h = seed ^ data.len() as u32;
    let (chunks, tail) = data.as_chunks::<4>();
    for &bytes in chunks {
        let mut k = u32::from_le_bytes(bytes);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M) ^ k;
    }
    if !tail.is_empty() {
        let mut word = [0; 4];
        word[..tail.len()].copy_from_slice(tail);
        h ^= u32::from_le_bytes(word);
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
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
pub(super) fn append(out: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    out.extend(size(value.len())?);
    out.extend_from_slice(value);
    Ok(())
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn wrong_type() -> io::Error {
    invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
}
fn corrupt() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid encoded collection")
}


pub fn encoded(value: &TopK<'_>) -> io::Result<Vec<u8>> {
    let mut out = vec![0xff, b'K'];
    value.encode(&mut out)?;
    Ok(out)
}
