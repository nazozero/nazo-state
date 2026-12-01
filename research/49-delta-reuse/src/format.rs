// The EOF of an existing file is the only tail delimiter. A complete invalid
// header/body is damage. Never search ahead for a frame that happens to parse.
use std::io::{self, Read};

pub type Changes = Vec<(u64, Option<Vec<u8>>)>;
pub const MAX_BODY: usize = 16 * 1024 * 1024;
const DELETE: u32 = u32::MAX;
pub fn bad(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u32;
        let mut bit = 0;
        while bit < 8 {
            v = (v >> 1) ^ (0xedb88320 & (0u32.wrapping_sub(v & 1)));
            bit += 1;
        }
        table[i] = v;
        i += 1;
    }
    table
}
const CRC: [u32; 256] = crc_table();
fn crc(bytes: &[u8]) -> u32 {
    !bytes
        .iter()
        .fold(!0u32, |v, &b| (v >> 8) ^ CRC[((v as u8) ^ b) as usize])
}
pub fn parse_members(mut input: &[u8]) -> io::Result<Changes> {
    let mut changes = Vec::new();
    let mut previous = None;
    while !input.is_empty() {
        if input.len() < 12 {
            return Err(bad("short member"));
        }
        let key = u64::from_le_bytes(input[..8].try_into().unwrap());
        let size = u32::from_le_bytes(input[8..12].try_into().unwrap());
        if previous.is_some_and(|n| n >= key) {
            return Err(bad("noncanonical key order"));
        }
        previous = Some(key);
        input = &input[12..];
        let value = if size == DELETE {
            None
        } else {
            let (value, rest) = input
                .split_at_checked(size as usize)
                .ok_or_else(|| bad("short value"))?;
            input = rest;
            Some(value.to_vec())
        };
        changes.push((key, value));
    }
    if changes.is_empty() {
        return Err(bad("empty frame"));
    }
    Ok(changes)
}
pub fn encode(rank: u64, changes: &Changes) -> io::Result<Vec<u8>> {
    let size = changes
        .iter()
        .try_fold(8usize, |n, (_, v)| {
            n.checked_add(12)?
                .checked_add(v.as_ref().map_or(0, Vec::len))
        })
        .filter(|&n| n <= MAX_BODY)
        .ok_or_else(|| bad("frame too large"))?;
    let mut frame = Vec::with_capacity(12 + size);
    let length = (size as u32).to_le_bytes();
    frame.extend(length);
    frame.extend(crc(&length).to_le_bytes());
    frame.extend([0u8; 4]);
    frame.extend(rank.to_le_bytes());
    for (key, value) in changes {
        frame.extend(key.to_le_bytes());
        frame.extend(
            value
                .as_ref()
                .map_or(DELETE, |v| v.len() as u32)
                .to_le_bytes(),
        );
        if let Some(v) = value {
            frame.extend(v);
        }
    }
    let check = crc(&frame[12..]).to_le_bytes();
    frame[8..12].copy_from_slice(&check);
    Ok(frame)
}

pub enum Next {
    End,
    Short,
    Frame(u64, Changes, u64),
}
pub fn next(file: &mut impl Read, remaining: u64) -> io::Result<Next> {
    if remaining == 0 {
        return Ok(Next::End);
    }
    if remaining < 12 {
        return Ok(Next::Short);
    }
    let mut header = [0; 12];
    file.read_exact(&mut header)?;
    if crc(&header[..4]).to_le_bytes() != header[4..8] {
        return Err(bad("bad length checksum"));
    }
    let size = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    if !(20..=MAX_BODY).contains(&size) {
        return Err(bad("bad frame length"));
    }
    let total = 12 + size as u64;
    if remaining < total {
        return Ok(Next::Short);
    }
    let mut body = vec![0; size];
    file.read_exact(&mut body)?;
    if crc(&body).to_le_bytes() != header[8..12] {
        return Err(bad("bad body checksum"));
    }
    let rank = u64::from_le_bytes(body[..8].try_into().unwrap());
    if rank == 0 {
        return Err(bad("zero rank"));
    }
    Ok(Next::Frame(rank, parse_members(&body[8..])?, total))
}
