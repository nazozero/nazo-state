// Standalone logical-payload codec model. Its input is the original serializer's exact output.
// The production WAL's envelope, actual system calls and typed codecs are outside this model.
use std::io::{self, ErrorKind};

const LIMIT: usize = 8192;
const OUTER_HEADER: usize = 20;
const REF_HEADER: usize = 7;

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "invalid reference")
}

// CRC-32/ISO-HDLC, for a replayed payload's integrity check. Exact equality at encode time
// comes from comparing the bytes. This CRC does not authenticate a malicious edit.
fn crc32(bytes: &[u8]) -> u32 {
    let mut acc = !0u32;
    for &byte in bytes {
        acc ^= u32::from(byte);
        for _ in 0..8 {
            acc = (acc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(acc & 1));
        }
    }
    !acc
}

#[derive(Default)]
struct Anchor(Option<Vec<u8>>);

impl Anchor {
    fn remember(&mut self, raw: &[u8]) {
        self.0 = (raw.len() <= LIMIT).then(|| raw.to_vec());
    }

    fn encode(&mut self, raw: &[u8]) -> Vec<u8> {
        if raw.len() <= LIMIT && let Some(base) = &self.0 {
            let prefix = base.iter().zip(raw).take_while(|(a, b)| a == b).count();
            if prefix > REF_HEADER {
                let mut record = vec![1];
                record.extend_from_slice(&(prefix as u16).to_le_bytes());
                record.extend_from_slice(&crc32(raw).to_le_bytes());
                record.extend_from_slice(&raw[prefix..]);
                return record;
            }
        }
        let mut record = vec![0];
        record.extend_from_slice(raw);
        self.remember(raw);
        record
    }

    fn decode(&mut self, record: &[u8]) -> io::Result<Vec<u8>> {
        match record.first() {
            Some(0) => {
                let raw = &record[1..];
                self.remember(raw);
                Ok(raw.to_vec())
            }
            Some(1) if record.len() >= REF_HEADER => {
                let base = self.0.as_deref().ok_or_else(invalid)?;
                let keep = u16::from_le_bytes([record[1], record[2]]) as usize;
                let tail = &record[REF_HEADER..];
                if keep > base.len() || tail.len() > LIMIT - keep {
                    return Err(invalid());
                }
                let expected_crc = u32::from_le_bytes(record[3..7].try_into().unwrap());
                let raw = [&base[..keep], tail].concat();
                if crc32(&raw) != expected_crc {
                    return Err(invalid());
                }
                Ok(raw)
            }
            _ => Err(invalid()),
        }
    }
}

fn verify_stream(inputs: &[Vec<u8>]) -> (usize, usize, usize) {
    let mut writer = Anchor::default();
    let mut reader = Anchor::default();
    let mut old_size = 0;
    let mut new_size = 0;
    let mut refs = 0;
    for raw in inputs {
        let frame = writer.encode(raw);
        assert_eq!(reader.decode(&frame).unwrap(), *raw);
        old_size += OUTER_HEADER + raw.len();
        new_size += OUTER_HEADER + frame.len();
        refs += usize::from(frame[0] == 1);
    }
    (old_size, new_size, refs)
}

fn main() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    let mut terms = vec![vec![], vec![0], vec![1; 7], vec![1; 8]];
    for prefix in 0..=9 {
        for suffix in [0, 1] {
            let mut raw = vec![1; prefix];
            raw.extend_from_slice(&[suffix; 4]);
            terms.push(raw);
        }
    }
    let mut histories = 0u64;
    for a in &terms {
        for b in &terms {
            for c in &terms {
                verify_stream(&[a.clone(), b.clone(), c.clone()]);
                histories += 1;
            }
        }
    }
    verify_stream(&[vec![1; LIMIT], vec![1; LIMIT], vec![2; LIMIT + 1], vec![1; LIMIT]]);

    let mut writer = Anchor::default();
    let literal = writer.encode(b"same exact bytes: 1");
    let reference = writer.encode(b"same exact bytes: 2");
    assert_eq!((literal[0], reference[0]), (0, 1));
    let mut fresh = Anchor::default();
    assert!(fresh.decode(&reference).is_err());
    fresh.decode(&literal).unwrap();
    for i in 0..reference.len() {
        assert!(fresh.decode(&reference[..i]).is_err());
    }
    for byte in 1..reference.len() {
        for bit in 0..8 {
            let mut bad = reference.clone();
            bad[byte] ^= 1 << bit;
            assert!(fresh.decode(&bad).is_err());
        }
    }
    let mut wrong_base = Anchor::default();
    wrong_base.remember(b"Same exact bytes: 1");
    assert!(wrong_base.decode(&reference).is_err());
    // On checkpoint replacement or extent reuse, start the next segment from an independent literal.
    let after_rotation = Anchor::default().encode(b"same exact bytes: 3");
    assert_eq!(after_rotation[0], 0);
    assert!(Anchor::default().decode(&after_rotation).is_ok());

    let stable: Vec<Vec<u8>> = (0..65u64).map(|n| {
        let mut raw = vec![42; 4096];
        raw.extend_from_slice(&n.to_le_bytes());
        raw
    }).collect();
    let varied: Vec<Vec<u8>> = (0..65u8).map(|n| vec![n; 4104]).collect();
    let stable_stats = verify_stream(&stable);
    let varied_stats = verify_stream(&varied);
    assert_eq!(stable_stats.2, 64);
    assert_eq!(varied_stats.2, 0);
    println!("histories={histories}; boundary=ok; truncated_ref=reject; changed_ref_fields=reject; wrong_anchor_control=reject");
    println!("stable 4KiB prefix: frames=65 old={} candidate={} references={}", stable_stats.0, stable_stats.1, stable_stats.2);
    println!("distinguishable first byte: frames=65 old={} candidate={} references={}", varied_stats.0, varied_stats.1, varied_stats.2);
}
