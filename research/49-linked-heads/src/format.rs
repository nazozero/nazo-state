//! Canonical immutable transaction afterimages. Integers are little endian.
//! The caller checks routing against the fixed, schema-bound store topology.
use std::collections::BTreeMap;
use std::io::{self, ErrorKind};

const MAGIC: &[u8; 8] = b"NZHEAD\0\x01";
const HEADER: usize = 8 + 8 + 4;
const BUCKET_HEADER: usize = 4 + 8 + 4;
const ENTRY_HEADER: usize = 4 + 4 + 1;
const CRC: usize = 4;
pub(crate) const OBJECT_OVERHEAD: u64 = (HEADER + CRC) as u64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Cell {
    pub value: Vec<u8>,
    pub expiry: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Bucket {
    pub id: u32,
    pub generation: u64,
    pub entries: BTreeMap<Vec<u8>, Cell>,
}

/// Exact length for a validated component. Generation changes preserve its size.
pub(crate) fn bucket_wire_len(bucket: &Bucket) -> u64 {
    BUCKET_HEADER as u64
        + bucket
            .entries
            .iter()
            .map(|(key, cell)| {
                ENTRY_HEADER as u64
                    + key.len() as u64
                    + cell.value.len() as u64
                    + if cell.expiry.is_some() { 8 } else { 0 }
            })
            .sum::<u64>()
}

fn len32(n: usize) -> io::Result<[u8; 4]> {
    u32::try_from(n)
        .map(u32::to_le_bytes)
        .map_err(|_| io::Error::new(ErrorKind::InvalidInput, "length exceeds wire format"))
}

pub(crate) fn encode(schema: u64, buckets: &[Bucket]) -> io::Result<Vec<u8>> {
    if buckets.is_empty() || buckets.windows(2).any(|p| p[0].id >= p[1].id) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "expected sorted distinct buckets",
        ));
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend(schema.to_le_bytes());
    out.extend(len32(buckets.len())?);
    for bucket in buckets {
        if bucket.generation == 0 && !bucket.entries.is_empty() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "nonempty genesis bucket",
            ));
        }
        out.extend(bucket.id.to_le_bytes());
        out.extend(bucket.generation.to_le_bytes());
        out.extend(len32(bucket.entries.len())?);
        for (key, cell) in &bucket.entries {
            out.extend(len32(key.len())?);
            out.extend(len32(cell.value.len())?);
            out.push(u8::from(cell.expiry.is_some()));
            if let Some(expiry) = cell.expiry {
                out.extend(expiry.to_le_bytes());
            }
            out.extend_from_slice(key);
            out.extend_from_slice(&cell.value);
        }
    }
    out.extend(crc32fast::hash(&out).to_le_bytes());
    Ok(out)
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason)
}

fn take<'a>(cursor: &mut &'a [u8], len: usize) -> io::Result<&'a [u8]> {
    let (field, tail) = cursor
        .split_at_checked(len)
        .ok_or_else(|| invalid("short field"))?;
    *cursor = tail;
    Ok(field)
}

fn word<const N: usize>(cursor: &mut &[u8]) -> io::Result<[u8; N]> {
    Ok(take(cursor, N)?
        .try_into()
        .expect("take returned exactly N bytes"))
}

pub(crate) fn decode(schema: u64, raw: &[u8]) -> io::Result<Vec<Bucket>> {
    if raw.len() < HEADER + CRC {
        return Err(invalid("short object"));
    }
    let (mut body, trailer) = raw.split_at(raw.len() - CRC);
    if crc32fast::hash(body).to_le_bytes() != trailer {
        return Err(invalid("object checksum mismatch"));
    }
    if take(&mut body, MAGIC.len())? != MAGIC || u64::from_le_bytes(word(&mut body)?) != schema {
        return Err(invalid("object format or schema mismatch"));
    }
    let count = u32::from_le_bytes(word(&mut body)?) as usize;
    if count == 0 || count > body.len() / BUCKET_HEADER {
        return Err(invalid("invalid bucket count"));
    }
    let mut buckets: Vec<Bucket> = Vec::new();
    for _ in 0..count {
        let id = u32::from_le_bytes(word(&mut body)?);
        if buckets.last().is_some_and(|prev| prev.id >= id) {
            return Err(invalid("unordered or duplicate bucket"));
        }
        let generation = u64::from_le_bytes(word(&mut body)?);
        let n = u32::from_le_bytes(word(&mut body)?) as usize;
        if n > body.len() / ENTRY_HEADER || (generation == 0 && n != 0) {
            return Err(invalid("invalid entry count"));
        }
        let mut entries: BTreeMap<Vec<u8>, Cell> = BTreeMap::new();
        for _ in 0..n {
            let key_len = u32::from_le_bytes(word(&mut body)?) as usize;
            let val_len = u32::from_le_bytes(word(&mut body)?) as usize;
            let expiry = match word(&mut body)? {
                [0] => None,
                [1] => Some(u64::from_le_bytes(word(&mut body)?)),
                _ => return Err(invalid("invalid expiry flag")),
            };
            let key = take(&mut body, key_len)?;
            let value = take(&mut body, val_len)?;
            if entries
                .last_key_value()
                .is_some_and(|(prev, _)| prev.as_slice() >= key)
            {
                return Err(invalid("unordered or duplicate key"));
            }
            entries.insert(
                key.to_vec(),
                Cell {
                    value: value.to_vec(),
                    expiry,
                },
            );
        }
        buckets.push(Bucket {
            id,
            generation,
            entries,
        });
    }
    if !body.is_empty() {
        return Err(invalid("trailing object data"));
    }
    Ok(buckets)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Bucket {
        Bucket {
            id: u32::MAX,
            generation: u64::MAX,
            entries: BTreeMap::from([
                (
                    vec![],
                    Cell {
                        value: vec![],
                        expiry: None,
                    },
                ),
                (
                    b"a".to_vec(),
                    Cell {
                        value: vec![1, 2],
                        expiry: Some(0),
                    },
                ),
                (
                    b"b".to_vec(),
                    Cell {
                        value: vec![],
                        expiry: Some(u64::MAX),
                    },
                ),
            ]),
        }
    }

    fn resign(raw: &mut [u8]) {
        let n = raw.len() - CRC;
        let crc = crc32fast::hash(&raw[..n]).to_le_bytes();
        raw[n..].copy_from_slice(&crc);
    }

    #[test]
    fn canonical_mixed_round_trip() {
        let buckets = [
            Bucket {
                id: 0,
                generation: 0,
                entries: BTreeMap::new(),
            },
            sample(),
        ];
        let raw = encode(13, &buckets).unwrap();
        assert_eq!(
            raw.len() as u64,
            OBJECT_OVERHEAD + buckets.iter().map(bucket_wire_len).sum::<u64>()
        );
        assert_eq!(decode(13, &raw).unwrap(), buckets);
        assert!(decode(14, &raw).is_err());
        for cut in 0..raw.len() {
            assert!(decode(13, &raw[..cut]).is_err());
        }
        for i in 0..raw.len() {
            let mut changed = raw.clone();
            changed[i] ^= 1;
            assert!(decode(13, &changed).is_err());
        }
    }

    #[test]
    fn checksum_valid_structural_errors() {
        let raw = encode(7, &[sample()]).unwrap();
        let mut variants = vec![];
        let mut duplicate_key = raw.clone();
        let key_b = duplicate_key.len() - CRC - 1;
        duplicate_key[key_b] = b'a';
        variants.push(duplicate_key);
        let mut out_of_order = raw.clone();
        out_of_order[key_b] = b'A';
        variants.push(out_of_order);
        let mut bad_expiry = raw.clone();
        bad_expiry[HEADER + BUCKET_HEADER + 8] = 2;
        variants.push(bad_expiry);
        let mut nonempty_genesis = raw.clone();
        nonempty_genesis[HEADER + 4..HEADER + 12].fill(0);
        variants.push(nonempty_genesis);
        let mut excessive_count = raw.clone();
        excessive_count[16..20].fill(0xff);
        variants.push(excessive_count);
        let mut bad_length = raw.clone();
        bad_length[HEADER + BUCKET_HEADER..HEADER + BUCKET_HEADER + 4].fill(0xff);
        variants.push(bad_length);
        let mut trailing = raw;
        trailing.insert(trailing.len() - CRC, 0);
        variants.push(trailing);
        let empty = Bucket {
            id: 0,
            generation: 1,
            entries: BTreeMap::new(),
        };
        let mut duplicate_bucket = encode(7, &[empty, sample()]).unwrap();
        duplicate_bucket[HEADER + BUCKET_HEADER..HEADER + BUCKET_HEADER + 4].fill(0);
        variants.push(duplicate_bucket);
        for mut invalid in variants {
            resign(&mut invalid);
            assert!(decode(7, &invalid).is_err());
        }
    }

    #[test]
    fn writer_rejects_invalid_buckets() {
        let a = sample();
        assert!(encode(1, &[]).is_err());
        assert!(encode(1, &[a.clone(), a.clone()]).is_err());
        assert!(encode(1, &[Bucket { generation: 0, ..a }]).is_err());
    }
}
