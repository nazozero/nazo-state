use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op<B> {
    Put {
        key: B,
        value: B,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: B,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Bulk(pub Vec<u8>);

impl Serialize for Bulk {
    fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        ser.serialize_bytes(&self.0)
    }
}
impl<'de> Deserialize<'de> for Bulk {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        Ok(Bulk(<&[u8]>::deserialize(de)?.to_vec()))
    }
}

pub type Row = Vec<Op<Bulk>>;
pub type Plain = Vec<Op<Vec<u8>>>;

pub fn write_varint(mut n: u64, out: &mut Vec<u8>) {
    while n >= 128 {
        out.push((n as u8) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn take_varint(input: &mut &[u8]) -> Result<u64, &'static str> {
    let mut n = 0;
    for i in 0..10 {
        let (&byte, tail) = input.split_first().ok_or("short integer")?;
        *input = tail;
        if i == 9 && byte > 1 {
            return Err("overflow");
        }
        if i > 0 && byte == 0 {
            return Err("overlong integer");
        }
        n |= u64::from(byte & 127) << (i * 7);
        if byte < 128 {
            return Ok(n);
        }
    }
    Err("overflow")
}
fn take_slice<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
    let (head, tail) = input.split_at_checked(n).ok_or("short byte string")?;
    *input = tail;
    Ok(head)
}
fn length(input: &mut &[u8]) -> Result<usize, &'static str> {
    take_varint(input)?
        .try_into()
        .map_err(|_| "length out of range")
}
fn sized<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], &'static str> {
    let n = length(input)?;
    take_slice(input, n)
}
fn key(op: &Op<Bulk>) -> &[u8] {
    match op {
        Op::Put { key, .. } | Op::Delete { key } => &key.0,
    }
}
const END: u8 = 4;
const PREFIX: u8 = 8;
const DELETE: u8 = 0;
const PUT: u8 = 1;
const EXPIRES: u8 = 2;

pub fn first_capacity(ops: &[Op<Bulk>]) -> usize {
    let Some(first) = ops.first() else {
        return 0;
    };
    16 + key(first).len()
        + match first {
            Op::Put { value, .. } => value.0.len(),
            Op::Delete { .. } => 0,
        }
}
// A frame-local experiment on the explicit byte service schema. Empty checkpoint is [].
// Never consult a preceding frame. Key order and duplicate operations are preserved.
pub fn compact<const FRONT: bool>(ops: &[Op<Bulk>]) -> Result<Vec<u8>, &'static str> {
    if ops.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(first_capacity(ops));
    let mut prev: &[u8] = &[];
    for (idx, op) in ops.iter().enumerate() {
        let k = key(op);
        let last = idx + 1 == ops.len();
        let mut tag = match op {
            Op::Delete { .. } => DELETE,
            Op::Put {
                expires_at: Some(_),
                ..
            } => EXPIRES,
            Op::Put {
                expires_at: None, ..
            } => PUT,
        };
        if last {
            tag |= END;
        }
        // Test at most 63 bytes. No data-dependent sort or key dictionary.
        let prefix = if FRONT && k.len() >= 4 && prev.len() >= 4 && k[..4] == prev[..4] {
            4 + k[4..]
                .iter()
                .zip(&prev[4..])
                .take(59)
                .take_while(|(a, b)| a == b)
                .count()
        } else {
            0
        };
        if prefix != 0 {
            tag |= PREFIX;
        }
        out.push(tag);
        if prefix != 0 {
            out.push(prefix as u8);
        }
        let suffix = &k[prefix..];
        if !last || !matches!(op, Op::Delete { .. }) {
            write_varint(suffix.len() as u64, &mut out);
        }
        out.extend_from_slice(suffix);
        if let Op::Put {
            value, expires_at, ..
        } = op
        {
            if let Some(deadline) = expires_at {
                let d = deadline
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "negative SystemTime is outside the Serde domain")?;
                write_varint(d.as_secs(), &mut out);
                write_varint(u64::from(d.subsec_nanos()), &mut out);
            }
            if !last {
                write_varint(value.0.len() as u64, &mut out);
            }
            out.extend_from_slice(&value.0);
        }
        prev = k;
    }
    Ok(out)
}

pub fn expand(mut input: &[u8]) -> Result<Row, &'static str> {
    let mut ops = Row::new();
    if input.is_empty() {
        return Ok(ops);
    }
    loop {
        let tag = take_slice(&mut input, 1)?[0];
        let kind = tag & 3;
        if tag > 15 || kind > EXPIRES {
            return Err("invalid operation tag");
        }
        let last = tag & END != 0;
        let prefix = if tag & PREFIX != 0 {
            let n = take_slice(&mut input, 1)?[0] as usize;
            if !(4..=63).contains(&n) {
                return Err("prefix out of range");
            }
            n
        } else {
            0
        };
        let suffix = if last && kind == DELETE {
            std::mem::take(&mut input)
        } else {
            sized(&mut input)?
        };
        let k = if prefix == 0 {
            suffix.to_vec()
        } else {
            let prev = ops.last().ok_or("missing prior key")?;
            let anchor = key(prev).get(..prefix).ok_or("prefix exceeds key")?;
            let mut k = Vec::with_capacity(
                anchor
                    .len()
                    .checked_add(suffix.len())
                    .ok_or("key overflow")?,
            );
            k.extend_from_slice(anchor);
            k.extend_from_slice(suffix);
            k
        };
        let op = if kind == DELETE {
            Op::Delete { key: Bulk(k) }
        } else {
            let expires_at = if kind == EXPIRES {
                let sec = take_varint(&mut input)?;
                let nanos = take_varint(&mut input)?;
                if nanos >= 1_000_000_000 {
                    return Err("nanos out of range");
                }
                Some(
                    UNIX_EPOCH
                        .checked_add(Duration::new(sec, nanos as u32))
                        .ok_or("timestamp overflow")?,
                )
            } else {
                None
            };
            let v = if last {
                std::mem::take(&mut input)
            } else {
                sized(&mut input)?
            };
            Op::Put {
                key: Bulk(k),
                value: Bulk(v.to_vec()),
                expires_at,
            }
        };
        ops.push(op);
        if last {
            return if input.is_empty() {
                Ok(ops)
            } else {
                Err("trailing data")
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_and_boundaries() {
        for bad in [
            &[3u8][..],
            &[8, 4, 0],
            &[12, 7],
            &[1, 0],
            &[5, 128, 0],
            &[6, 0, 0, 128, 148, 235, 220, 3],
            &[2, 255, 255, 255, 255, 255, 255, 255, 255, 255, 2],
        ] {
            assert!(expand(bad).is_err(), "{bad:?}");
        }
        for length in [0, 1, 3, 4, 5, 62, 63, 64, 127, 128, 255, 16_384] {
            let mut key2 = vec![19; length];
            key2.push(7);
            let row = vec![
                Op::Put {
                    key: Bulk(vec![19; length]),
                    value: Bulk(vec![0; length]),
                    expires_at: None,
                },
                Op::Delete { key: Bulk(key2) },
            ];
            for bytes in [
                compact::<false>(&row).unwrap(),
                compact::<true>(&row).unwrap(),
            ] {
                assert_eq!(expand(&bytes).unwrap(), row);
            }
            assert!(compact::<true>(&row).unwrap().len() <= compact::<false>(&row).unwrap().len());
        }
        assert!(expand(&[]).unwrap().is_empty());
    }
}

#[cfg(test)]
mod differential {
    use super::*;
    use crate::{frame, verify};
    #[test]
    fn three_member_exact_and_physical_faults() {
        let keyspace = [b"".as_slice(), b"same/x", b"same/y", b"prefix-elsewhere"];
        let make = |i: usize| {
            let key = Bulk(keyspace[i / 3].to_vec());
            match i % 3 {
                0 => Op::Delete { key },
                tag => Op::Put {
                    key,
                    value: Bulk(vec![0, i as u8, 255]),
                    expires_at: if tag == 2 {
                        Some(UNIX_EPOCH + Duration::new(1_800_000_000, 999_999_999))
                    } else {
                        None
                    },
                },
            }
        };
        for a in 0..12 {
            for b in 0..12 {
                for c in 0..12 {
                    let row = vec![make(a), make(b), make(c)];
                    let literal = compact::<false>(&row).unwrap();
                    let front = compact::<true>(&row).unwrap();
                    assert!(front.len() <= literal.len());
                    assert_eq!(expand(&literal).unwrap(), row);
                    assert_eq!(expand(&front).unwrap(), row);
                }
            }
        }
        let row = vec![make(4), make(8), make(10)];
        let bytes = compact::<true>(&row).unwrap();
        for i in 0..(20 + bytes.len()) * 8 {
            let mut damaged = frame(bytes.clone());
            let pos = i / 8;
            if pos < 20 {
                damaged.header[pos] ^= 1 << (i % 8)
            } else {
                damaged.payload[pos - 20] ^= 1 << (i % 8)
            }
            assert!(verify(&damaged).is_err());
        }
        let mut cut = frame(bytes);
        while cut.payload.pop().is_some() {
            assert!(verify(&cut).is_err());
        }
        let invalid = vec![Op::Put {
            key: Bulk(vec![]),
            value: Bulk(vec![]),
            expires_at: UNIX_EPOCH.checked_sub(Duration::from_secs(1)),
        }];
        assert!(compact::<true>(&invalid).is_err());
        assert!(postcard::to_stdvec(&invalid).is_err());
    }
}
