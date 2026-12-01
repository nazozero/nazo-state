//! Research format for a single writer on a qualified local Linux filesystem.
use std::collections::BTreeMap;
use std::io::{self, ErrorKind};

mod disk;
pub mod native;
pub use disk::Disk;

pub type Changes = BTreeMap<Vec<u8>, (Option<Vec<u8>>, Option<(u64, u32)>)>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub revision: u64,
    pub value: Option<Vec<u8>>,
    pub expiry: Option<(u64, u32)>,
}
type Rows = BTreeMap<Vec<u8>, Record>;

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg)
}

/// Stable public research routing; collisions only affect cost. Power-of-two geometry required.
pub fn leaf_for(key: &[u8], leaves: u32) -> u32 {
    assert!(leaves.is_power_of_two() && leaves <= 1 << 30);
    let hash = key.iter().fold(0x811c9dc5_u32, |state, byte| {
        (state ^ u32::from(*byte)).wrapping_mul(0x01000193)
    });
    leaves + (hash & (leaves - 1))
}

pub fn path_for(key: &[u8], leaves: u32) -> impl Iterator<Item = u32> {
    std::iter::successors(Some(leaf_for(key, leaves)), |home| {
        (*home > 1).then_some(*home / 2)
    })
}

fn common(mut a: u32, mut b: u32) -> u32 {
    while a != b {
        if a > b {
            a /= 2;
        } else {
            b /= 2;
        }
    }
    a
}

/// CRC-32C (Castagnoli). For accidental corruption, without a collision-free or authenticity claim.
fn crc(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut word = i as u32;
            let mut j = 0;
            while j < 8 {
                word = (word >> 1) ^ (0x82f63b78 & 0u32.wrapping_sub(word & 1));
                j += 1;
            }
            table[i] = word;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(u32::MAX, |state, b| {
        (state >> 8) ^ TABLE[((state as u8) ^ b) as usize]
    })
}

// Distinct 31-bit home addresses map to distinct even-parity 32-bit words.
fn home_mask(home: u32) -> u32 {
    debug_assert!(home <= 0x7fff_ffff);
    (home << 1) | (home.count_ones() & 1)
}

fn seal(bytes: &mut Vec<u8>, mask: u32) {
    bytes.extend_from_slice(&(crc(bytes) ^ mask).to_le_bytes());
}

fn checked(bytes: &[u8], mask: u32) -> io::Result<&[u8]> {
    let n = bytes
        .len()
        .checked_sub(4)
        .ok_or_else(|| invalid("short checksum"))?;
    let (body, trailer) = bytes.split_at(n);
    if (crc(body) ^ mask).to_le_bytes() != trailer {
        return Err(invalid("checksum mismatch"));
    }
    Ok(body)
}

fn take<'a>(cursor: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (field, rest) = cursor
        .split_at_checked(n)
        .ok_or_else(|| invalid("short field"))?;
    *cursor = rest;
    Ok(field)
}

fn word<const N: usize>(cursor: &mut &[u8]) -> io::Result<[u8; N]> {
    Ok(take(cursor, N)?.try_into().expect("exact width"))
}

fn len32(bytes: &[u8]) -> io::Result<[u8; 4]> {
    u32::try_from(bytes.len())
        .map(u32::to_le_bytes)
        .map_err(|_| invalid("oversized field"))
}

fn encode(id: &[u8; 16], home: u32, rows: &Rows) -> io::Result<Vec<u8>> {
    let mut out = id.to_vec();
    for (key, r) in rows {
        out.extend(r.revision.to_le_bytes());
        out.extend(len32(key)?);
        out.extend(key);
        match (&r.value, r.expiry) {
            (None, None) => out.push(0),
            (Some(val), expiry) => {
                out.push(if expiry.is_some() { 2 } else { 1 });
                if let Some((sec, ns)) = expiry {
                    if ns >= 1_000_000_000 {
                        return Err(invalid("invalid nanoseconds"));
                    }
                    out.extend(sec.to_le_bytes());
                    out.extend(ns.to_le_bytes());
                }
                out.extend(len32(val)?);
                out.extend(val);
            }
            (None, Some(_)) => return Err(invalid("tombstone with expiry")),
        }
    }
    seal(&mut out, home_mask(home));
    Ok(out)
}

fn decode(raw: &[u8], id: &[u8; 16], home: u32, leaves: u32) -> io::Result<Rows> {
    let mut cur = checked(raw, home_mask(home))?;
    if take(&mut cur, 16)? != id {
        return Err(invalid("foreign store or home"));
    }
    let mut rows = Rows::new();
    while !cur.is_empty() {
        let revision = u64::from_le_bytes(word(&mut cur)?);
        let n = u32::from_le_bytes(word(&mut cur)?) as usize;
        let key = take(&mut cur, n)?;
        if revision == 0
            || !path_for(key, leaves).any(|h| h == home)
            || rows
                .last_key_value()
                .is_some_and(|(k, _)| k.as_slice() >= key)
        {
            return Err(invalid("invalid revision, route, or key order"));
        }
        let tag = word::<1>(&mut cur)?[0];
        let expiry = if tag == 2 {
            let sec = u64::from_le_bytes(word(&mut cur)?);
            let nanos = u32::from_le_bytes(word(&mut cur)?);
            if nanos >= 1_000_000_000 {
                return Err(invalid("invalid nanoseconds"));
            }
            Some((sec, nanos))
        } else {
            None
        };
        let value = match tag {
            0 => None,
            1 | 2 => {
                let n = u32::from_le_bytes(word(&mut cur)?) as usize;
                Some(take(&mut cur, n)?.to_vec())
            }
            _ => return Err(invalid("unknown row kind")),
        };
        rows.insert(
            key.to_vec(),
            Record {
                revision,
                value,
                expiry,
            },
        );
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn sample() -> Rows {
        BTreeMap::from([
            (
                vec![],
                Record {
                    revision: 3,
                    value: None,
                    expiry: None,
                },
            ),
            (
                b"multibyte".to_vec(),
                Record {
                    revision: u64::MAX,
                    value: Some(vec![0; 32]),
                    expiry: Some((99, 999_999_999)),
                },
            ),
        ])
    }

    #[test]
    fn crc_and_all_byte_cuts() {
        assert_eq!(crc(b"123456789"), 0xe3069283);
        let id = [0x91; 16];
        let raw = encode(&id, 1, &sample()).unwrap();
        assert_eq!(decode(&raw, &id, 1, 4).unwrap(), sample());
        for cut in 0..raw.len() {
            assert!(decode(&raw[..cut], &id, 1, 4).is_err());
        }
        for i in 0..raw.len() {
            for bit in 0..8 {
                let mut damaged = raw.clone();
                damaged[i] ^= 1 << bit;
                assert!(decode(&damaged, &id, 1, 4).is_err());
            }
        }
    }

    #[test]
    fn wrong_home_plus_one_bit_is_detected_but_two_tag_bits_can_cancel_it() {
        let id = std::array::from_fn(|i| i as u8);
        let leaves = 64;
        for from in 1..2 * leaves {
            let raw = encode(&id, from, &Rows::new()).unwrap();
            assert_eq!(raw.len(), 20);
            for to in 1..2 * leaves {
                if from == to {
                    continue;
                }
                assert!(decode(&raw, &id, to, leaves).is_err());
                for bit in 0..raw.len() * 8 {
                    let mut changed = raw.clone();
                    changed[bit / 8] ^= 1 << (bit % 8);
                    assert!(decode(&changed, &id, to, leaves).is_err());
                }
            }
        }
        let mut two_bits = encode(&id, 1, &Rows::new()).unwrap();
        two_bits[16] ^= 0x05;
        assert_eq!(two_bits, encode(&id, 3, &Rows::new()).unwrap());
        assert!(decode(&two_bits, &id, 3, leaves).is_ok());
    }

    #[test]
    fn crc_valid_but_wrong_identity_route_or_structure_rejected() {
        let id = [4; 16];
        let raw = encode(&id, 1, &sample()).unwrap();
        assert!(decode(&raw, &[0; 16], 1, 4).is_err());
        assert!(decode(&raw, &id, 2, 4).is_err());
        let wrong = if leaf_for(b"", 4) == 4 { 5 } else { 4 };
        assert!(decode(&encode(&id, wrong, &sample()).unwrap(), &id, wrong, 4).is_err());
        let mut bad = raw[..raw.len() - 4].to_vec();
        bad[16..24].fill(0);
        seal(&mut bad, home_mask(1));
        assert!(decode(&bad, &id, 1, 4).is_err());
        let mut duplicate = raw[..raw.len() - 4].to_vec();
        duplicate.extend_from_slice(&raw[16..29]);
        seal(&mut duplicate, home_mask(1));
        assert!(decode(&duplicate, &id, 1, 4).is_err());
    }

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn revision_overflow_and_absent_selected_head_preserve_evidence() -> io::Result<()> {
        let path = std::env::temp_dir().join(format!("nazo-home-format-{}", std::process::id()));
        let disk = Disk::create(&path, 1, 71)?;
        let scratch = Scratch(path.clone());
        drop(disk);
        let config = fs::read(path.join("FORMAT"))?;
        let id = config[8..24].try_into().unwrap();
        let saved = encode(&id, 1, &sample())?;
        let head = path.join("h-1");
        fs::write(&head, &saved)?;
        let mut disk = Disk::open(&path, 1, 71)?;
        let update = Changes::from([
            (b"multibyte".to_vec(), (Some(vec![]), None)),
            (b"other".to_vec(), (Some(vec![3]), None)),
        ]);
        assert!(disk.commit(update).is_err());
        assert_eq!(fs::read(&head)?, saved);
        assert!(disk.get(b"other")?.is_none());
        drop(disk);
        fs::rename(&head, path.join("stage-1"))?;
        let failure = Disk::open(&path, 1, 71).err().unwrap();
        assert_eq!(failure.kind(), ErrorKind::NotFound);
        assert_eq!(fs::read(path.join("stage-1"))?, saved);
        drop(scratch);
        Ok(())
    }
}
