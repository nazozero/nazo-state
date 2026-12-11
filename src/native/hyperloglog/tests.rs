use super::*;
use crate::ByteStore;
use std::time::{Duration, Instant};

mod parent_3207;

fn observed<T>(result: io::Result<T>) -> Result<T, (io::ErrorKind, String)> {
    result.map_err(|error| (error.kind(), error.to_string()))
}

fn header(encoding: u8, cache: u64) -> Vec<u8> {
    let mut raw = vec![0; 16];
    raw[..4].copy_from_slice(b"HYLL");
    raw[4] = encoding;
    raw[8..16].copy_from_slice(&cache.to_le_bytes());
    raw
}

fn sparse(body: &[u8], cache: u64) -> Vec<u8> {
    let mut raw = header(1, cache);
    raw.extend_from_slice(body);
    raw
}

fn dense(fill: u8, cache: u64) -> Vec<u8> {
    let mut raw = header(0, cache);
    raw.resize(12304, fill);
    raw
}

fn zero_run(body: &mut Vec<u8>, count: usize) {
    assert!((1..=REGISTERS).contains(&count));
    if count <= 64 {
        body.push((count - 1) as u8);
    } else {
        body.extend([0x40 | ((count - 1) >> 8) as u8, (count - 1) as u8]);
    }
}

// Compare the complete decoded state and two real Native calls. The second
// call covers cache refresh, sparse normalization and unusual estimates whose
// high bit leaves the cache invalid. Keep/error cases must retain the backing
// allocation and absolute deadline as well as their bytes.
fn exercise(raw: Option<&[u8]>) {
    let expected = parent_3207::HyperLogLog::decode(raw).map(|h| (h.header, h.dense, h.registers));
    let actual = HyperLogLog::decode(raw).map(|h| (h.header, h.dense, h.registers));
    assert_eq!(observed(actual), observed(expected));

    let store = ByteStore::new(1);
    let deadline = Instant::now() + Duration::from_secs(3600);
    if let Some(raw) = raw {
        store.put(b"h", raw, Some(deadline)).unwrap();
    }
    let db = Native::new(&store);
    let mut prior = raw.map(<[u8]>::to_vec);
    for _ in 0..2 {
        let before = store.read(b"h", |value| value.map(|v| v.as_ptr() as usize));
        let (expected, next, changed) = match parent_3207::count(prior.as_deref()) {
            Ok((Change::Keep, count)) => (Ok(count), prior.clone(), false),
            Ok((Change::Put { value, .. }, count)) => (Ok(count), Some(value), true),
            Ok((Change::Delete, _)) => panic!("PFCOUNT cannot delete a live HLL"),
            Err(error) => (Err((error.kind(), error.to_string())), prior.clone(), false),
        };
        assert_eq!(observed(db.pfcount(b"h")), expected);
        assert_eq!(store.get_owned(b"h"), next);
        assert_eq!(
            store.expiration(b"h"),
            next.as_ref().map(|_| Some(deadline))
        );
        if !changed {
            let after = store.read(b"h", |value| value.map(|v| v.as_ptr() as usize));
            assert_eq!(before, after);
        }
        prior = next;
    }
}

#[test]
fn cached_count_matches_parent_for_noncanonical_encodings_and_cache_bits() {
    exercise(None);
    let bodies = [
        vec![0x7f, 0xff],
        vec![0x5f, 0xff, 0x5f, 0xff],
        vec![0x40, 0, 0x7f, 0xfe],
        vec![0x3f; REGISTERS / 64],
        vec![0; REGISTERS],
        vec![0x83; REGISTERS / 4],
        [0x80, 0].repeat(REGISTERS / 2),
    ];
    for cache in [0, 17, (1u64 << 63) - 1, 1u64 << 63, u64::MAX] {
        for body in &bodies {
            let mut raw = sparse(body, cache);
            raw[5..8].copy_from_slice(&[0xff, 0x80, 0x13]);
            exercise(Some(&raw));
        }
        // All six-bit dense values, including ranks above the estimator's
        // normal 51-bit range, are accepted by the frozen decoder.
        for fill in [0, 1, 0xa5, 0xff] {
            let mut raw = dense(fill, cache);
            raw[5..8].copy_from_slice(&[0x7f, 0xfe, 0x81]);
            exercise(Some(&raw));
        }
    }
    for flag in 0..=255 {
        let mut raw = sparse(&[0x7f, 0xff], 0x0123_4567_89ab_cdef);
        raw[15] = flag;
        exercise(Some(&raw));
    }
}

#[test]
fn cached_count_matches_parent_for_every_sparse_opcode() {
    for byte in 0u8..=255 {
        let mut body = vec![byte];
        let count = if byte & 128 != 0 {
            usize::from(byte & 3) + 1
        } else if byte & 64 != 0 {
            body.push(0xa7);
            ((usize::from(byte & 63) << 8) | 0xa7) + 1
        } else {
            usize::from(byte & 63) + 1
        };
        zero_run(&mut body, REGISTERS - count);
        for cache in [23, (1u64 << 63) | 23] {
            exercise(Some(&sparse(&body, cache)));
        }
    }
}

#[test]
fn valid_cache_never_hides_sparse_corruption() {
    let bodies: &[&[u8]] = &[
        &[],
        &[0],
        &[0xff],
        &[0x40],
        &[0x7f],
        &[0x7f, 0xfe],
        &[0x7f, 0xff, 0],
        &[0x7f, 0xff, 0x40],
        &[0x7f, 0xff, 0x7f, 0xff],
        &[0x7f, 0xfd, 0x83],
    ];
    for body in bodies {
        for cache in [42, (1u64 << 63) | 42] {
            let raw = sparse(body, cache);
            let store = ByteStore::new(1);
            store.put(b"h", &raw, None).unwrap();
            let error = Native::new(&store).pfcount(b"h").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            assert_eq!(error.to_string(), CORRUPT);
            exercise(Some(&raw));
        }
    }
}

#[test]
fn wrong_header_errors_keep_their_priority_over_sparse_corruption() {
    let mut cases = vec![
        vec![],
        vec![0xff],
        vec![0xff, b'B'],
        vec![0xff, 0xff],
        b"not an HLL".to_vec(),
    ];
    let valid = sparse(&[0x7f, 0xff], 42);
    for length in 0..16 {
        cases.push(valid[..length].to_vec());
    }
    for encoding in [2, 128, 255] {
        let mut raw = sparse(&[0x40], 42);
        raw[4] = encoding;
        cases.push(raw);
    }
    let mut wrong_signature = sparse(&[0x40], 42);
    wrong_signature[0] = b'X';
    cases.push(wrong_signature);
    let mut escaped = vec![0xff, 0xff];
    escaped.extend_from_slice(&valid);
    cases.push(escaped);
    for length in [16, 17, 12303, 12305] {
        let mut raw = dense(0, 42);
        raw.resize(length, 0x40);
        cases.push(raw);
    }
    for raw in cases {
        let store = ByteStore::new(1);
        store.put(b"h", &raw, None).unwrap();
        let error = Native::new(&store).pfcount(b"h").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(error.to_string(), WRONG);
        exercise(Some(&raw));
    }
}

#[cfg(feature = "persistence")]
#[test]
fn cached_count_keeps_wal_bytes_and_deadlines_across_write_sync_reopen() -> io::Result<()> {
    use crate::{DurableStore, WriteStore};
    use std::{fs, path::PathBuf, sync::atomic::AtomicU64};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = Directory(std::env::temp_dir().join(format!(
        "nazo-hll-cache-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&directory.0)?;
    let wal = directory.0.join("state.wal");
    let cached = sparse(&[0x40, 0, 0x7f, 0xfe], 42);
    let corrupt = sparse(&[0x7f, 0xff, 0x40], 42);
    let deadline = Instant::now() + Duration::from_secs(3600);

    {
        let store = WriteStore::open_with_shards(&directory.0, 1)?;
        store.put(b"h", &cached, Some(deadline))?;
        store.put(b"corrupt", &corrupt, Some(deadline))?;
        store.durability_barrier()?;
        let before = fs::read(&wal)?;
        let db = Native::new(&store);
        assert_eq!(db.pfcount(b"h")?, 42);
        assert_eq!(db.pfcount(b"missing")?, 0);
        assert_eq!(db.pfcount(b"corrupt").unwrap_err().to_string(), CORRUPT);
        store.durability_barrier()?;
        assert_eq!(fs::read(&wal)?, before);
        assert_eq!(store.expiration(b"h")?, Some(Some(deadline)));
        assert_eq!(store.expiration(b"corrupt")?, Some(Some(deadline)));
    }

    let refreshed = {
        let store = DurableStore::open_with_shards(&directory.0, 1)?;
        let recovered_deadline = store.expiration(b"h")?.flatten().unwrap();
        let before = fs::read(&wal)?;
        let db = Native::new(&store);
        assert_eq!(
            store.read(b"h", |raw| raw.map(<[u8]>::to_vec))?,
            Some(cached.clone())
        );
        assert_eq!(db.pfcount(b"h")?, 42);
        assert_eq!(db.pfcount(b"missing")?, 0);
        assert_eq!(db.pfcount(b"corrupt").unwrap_err().to_string(), CORRUPT);
        assert_eq!(fs::read(&wal)?, before);
        assert_eq!(store.expiration(b"h")?, Some(Some(recovered_deadline)));

        // A dirty cache must still perform the parent's ordinary persisted
        // refresh, including normalization of a nonminimal sparse encoding.
        let mut dirty = cached.clone();
        dirty[15] |= 128;
        store.put(b"h", &dirty, Some(recovered_deadline))?;
        let before = fs::read(&wal)?;
        let (change, count) = parent_3207::count(Some(&dirty))?;
        let Change::Put {
            value: refreshed, ..
        } = change
        else {
            panic!("dirty cache must be replaced");
        };
        assert_eq!(db.pfcount(b"h")?, count);
        assert!(fs::read(&wal)?.len() > before.len());
        assert_eq!(store.expiration(b"h")?, Some(Some(recovered_deadline)));
        assert_eq!(
            store.read(b"h", |raw| raw.map(<[u8]>::to_vec))?,
            Some(refreshed.clone())
        );
        refreshed
    };

    let store = WriteStore::open_with_shards(&directory.0, 1)?;
    let recovered_deadline = store.expiration(b"h")?.flatten().unwrap();
    assert_eq!(
        store.read(b"h", |raw| raw.map(<[u8]>::to_vec))?,
        Some(refreshed)
    );
    assert_eq!(
        store.read(b"corrupt", |raw| raw.map(<[u8]>::to_vec))?,
        Some(corrupt)
    );
    let before = fs::read(&wal)?;
    assert_eq!(Native::new(&store).pfcount(b"h")?, 0);
    store.durability_barrier()?;
    assert_eq!(fs::read(&wal)?, before);
    assert_eq!(store.expiration(b"h")?, Some(Some(recovered_deadline)));
    Ok(())
}
