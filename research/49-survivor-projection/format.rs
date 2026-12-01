// Isolated format. Eight-byte canonical keys use the inline case; all others
// carry a checked length. The CRC/EOF contract follows 27456852.
use std::io::{self, Read};
pub(crate) type Changes = Vec<(Vec<u8>, Option<Vec<u8>>)>;
pub(crate) const MAX: usize = 16 << 20;
pub(crate) fn bad(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}
const fn crc_table() -> [u32; 256] {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut x = i as u32;
        let mut b = 0;
        while b < 8 {
            x = (x >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(x & 1)));
            b += 1;
        }
        t[i] = x;
        i += 1;
    }
    t
}
const TABLE: [u32; 256] = crc_table();
fn crc(b: &[u8]) -> u32 {
    !b.iter()
        .fold(!0u32, |v, &x| (v >> 8) ^ TABLE[((v as u8) ^ x) as usize])
}
const DELETE: u32 = 1 << 30;
const LONG_KEY: u32 = 1 << 31;
pub(crate) fn encode<'a>(
    rank: u64,
    members: impl IntoIterator<Item = (&'a [u8], Option<&'a [u8]>)>,
) -> io::Result<Vec<u8>> {
    let mut out = vec![0; 12];
    out.extend(rank.to_le_bytes());
    let mut count = 0;
    for (key, value) in members {
        let n = value.map_or(0, <[u8]>::len);
        if key.len() > MAX
            || n > MAX
            || out.len() + 4 + usize::from(key.len() != 8) * 4 + key.len() + n > MAX + 12
        {
            return Err(bad("frame too large"));
        }
        let mut flags = n as u32;
        if value.is_none() {
            flags |= DELETE;
        }
        if key.len() != 8 {
            flags |= LONG_KEY;
        }
        out.extend(flags.to_le_bytes());
        if key.len() != 8 {
            out.extend((key.len() as u32).to_le_bytes());
        }
        out.extend(key);
        if let Some(v) = value {
            out.extend(v);
        }
        count += 1;
    }
    if count == 0 || rank == 0 {
        return Err(bad("empty decision"));
    }
    let length = ((out.len() - 12) as u32).to_le_bytes();
    out[..4].copy_from_slice(&length);
    out[4..8].copy_from_slice(&crc(&length).to_le_bytes());
    let sum = crc(&out[12..]);
    out[8..12].copy_from_slice(&sum.to_le_bytes());
    Ok(out)
}
fn take<'a>(data: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (a, b) = data
        .split_at_checked(n)
        .ok_or_else(|| bad("short member"))?;
    *data = b;
    Ok(a)
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().unwrap())
}
pub(crate) fn next(r: &mut impl Read, remaining: u64) -> io::Result<Option<(u64, Changes, u64)>> {
    if remaining < 12 {
        return Ok(None);
    }
    let mut h = [0; 12];
    r.read_exact(&mut h)?;
    if crc(&h[..4]) != u32le(&h[4..8]) {
        return Err(bad("bad length crc"));
    }
    let n = u32le(&h[..4]) as usize;
    if !(16..=MAX).contains(&n) {
        return Err(bad("bad length"));
    }
    if remaining < 12 + n as u64 {
        return Ok(None);
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    if crc(&b) != u32le(&h[8..]) {
        return Err(bad("bad body crc"));
    }
    let mut body = b.as_slice();
    let rank = u64::from_le_bytes(take(&mut body, 8)?.try_into().unwrap());
    if rank == 0 {
        return Err(bad("zero generation"));
    }
    let mut members = Changes::new();
    while !body.is_empty() {
        let flags = u32le(take(&mut body, 4)?);
        let klen = if flags & LONG_KEY != 0 {
            let n = u32le(take(&mut body, 4)?) as usize;
            if n == 8 {
                return Err(bad("noncanonical key length"));
            }
            n
        } else {
            8
        };
        let len = (flags & !(LONG_KEY | DELETE)) as usize;
        let key = take(&mut body, klen)?.to_vec();
        if members.last().is_some_and(|(p, _)| p >= &key) {
            return Err(bad("unordered members"));
        }
        let val = if flags & DELETE != 0 {
            if len != 0 {
                return Err(bad("bad tombstone"));
            }
            None
        } else {
            Some(take(&mut body, len)?.to_vec())
        };
        members.push((key, val));
    }
    if members.is_empty() {
        return Err(bad("empty members"));
    }
    Ok(Some((rank, members, 12 + n as u64)))
}
