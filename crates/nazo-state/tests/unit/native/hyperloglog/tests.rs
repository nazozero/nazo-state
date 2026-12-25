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

fn threshold_sparse(total: usize, split_zero_tail: bool, cache: u64) -> Vec<u8> {
    // Alternating singleton values each need one byte, followed by one long
    // zero run needing two. The canonical HYLL length is exactly `total`.
    let occupied = total - 18;
    let mut body: Vec<_> = (0..occupied)
        .map(|index| 0x80 | (((index & 1) as u8) << 2))
        .collect();
    if split_zero_tail {
        body.resize(REGISTERS, 0);
    } else {
        zero_run(&mut body, REGISTERS - occupied);
    }
    let mut raw = sparse(&body, cache);
    raw[5..8].copy_from_slice(&[0xa5, 0x80, 0xff]);
    raw
}

fn parent_replacement(raw: &[u8]) -> (Vec<u8>, u64) {
    let (change, count) = parent_3207::count(Some(raw)).unwrap();
    let Change::Put { value, .. } = change else {
        panic!("fixture requires an invalid cached count");
    };
    (value, count)
}

#[test]
fn streaming_count_uses_canonical_3000_byte_threshold_only_on_refresh() {
    for total in [2999, 3000, 3001] {
        for split in [false, true] {
            let raw = threshold_sparse(total, split, 1 << 63);
            let (expected, _) = parent_replacement(&raw);
            assert_eq!(expected[4], u8::from(total <= 3000));
            assert_eq!(expected.len(), if total <= 3000 { total } else { 12304 });
            assert_eq!(&expected[5..8], &raw[5..8]);
            exercise(Some(&raw));

            let cached = threshold_sparse(total, split, 41);
            let (change, count) = parent_3207::count(Some(&cached)).unwrap();
            assert!(matches!(change, Change::Keep));
            assert_eq!(count, 41);
            let (change, count) = super::count::read(Some(&cached)).unwrap();
            assert!(matches!(change, Change::Keep));
            assert_eq!(count, 41);
            // Even over-threshold nonminimal sparse bytes remain untouched
            // when their cache is valid; exercise also checks allocation/TTL.
            exercise(Some(&cached));
        }
    }
}

#[test]
fn streaming_count_coalesces_equal_runs_across_original_opcode_boundaries() {
    for value in 0u8..=32 {
        for first in [1, 3, 4, 5, 63, 64, 65, 255, 256] {
            let mut body = Vec::new();
            for count in [first, 1] {
                if value == 0 {
                    zero_run(&mut body, count);
                } else {
                    let mut remaining = count;
                    while remaining != 0 {
                        let group = remaining.min(4);
                        body.push(0x80 | ((value - 1) << 2) | (group - 1) as u8);
                        remaining -= group;
                    }
                }
            }
            // Consecutive short/long zero forms describe one logical run.
            zero_run(&mut body, 1);
            zero_run(&mut body, 64);
            zero_run(&mut body, REGISTERS - first - 66);
            for cache in [17, 1 << 63] {
                let raw = sparse(&body, cache);
                assert!(parent_3207::HyperLogLog::decode(Some(&raw)).is_ok());
                exercise(Some(&raw));
            }
        }
    }
}

#[test]
fn streaming_dense_histogram_preserves_every_rank_and_six_bit_alignment() {
    for rank in 0u8..=63 {
        let mut parent = parent_3207::HyperLogLog::decode(None).unwrap();
        parent.dense = true;
        parent.header[5..8].copy_from_slice(&[rank, rank ^ 0x80, 0xff]);
        parent.registers.fill(rank);
        exercise(Some(&parent.encoded()));
        for alignment in 0..4 {
            parent.registers.fill(0);
            parent.registers[alignment] = rank;
            parent.registers[REGISTERS - 4 + alignment] = rank;
            exercise(Some(&parent.encoded()));
        }
    }
    let mut state = 0x39d1_0245_acef_7789u64;
    for _ in 0..32 {
        let mut raw = dense(0, 1 << 63);
        for byte in &mut raw[16..] {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = state as u8;
        }
        exercise(Some(&raw));
    }
}

#[test]
fn streaming_count_matches_parent_for_each_header_byte_and_repeated_high_cache_bit() {
    for initial in [
        sparse(&[0x5f, 0xff, 0x5f, 0xff], 1 << 63),
        dense(0xff, 1 << 63),
    ] {
        for offset in 0..16 {
            for byte in [0, 1, 0x7f, 0x80, 0xfe, 0xff] {
                let mut raw = initial.clone();
                raw[offset] = byte;
                exercise(Some(&raw));
            }
        }
    }
    let raw = dense(0xff, 1 << 63);
    let (expected, count) = parent_replacement(&raw);
    assert_eq!(count, u64::MAX);
    assert_ne!(expected[15] & 128, 0);
    let (again, again_count) = parent_replacement(&expected);
    assert_eq!(again_count, count);
    assert_eq!(again, expected);
    let (change, actual_count) = super::count::read(Some(&expected)).unwrap();
    let Change::Put { value, .. } = change else {
        panic!("high-bit estimate must preserve the parent's repeated Put decision");
    };
    assert_eq!(actual_count, count);
    assert_eq!(value, expected);
    exercise(Some(&raw));
}

#[cfg(feature = "persistence")]
#[test]
fn streaming_threshold_and_high_rank_refreshes_keep_write_sync_reopen_bytes() -> io::Result<()> {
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
        "nazo-hll-stream-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&directory.0)?;
    let cases = [
        threshold_sparse(3000, true, 1 << 63),
        threshold_sparse(3001, false, 1 << 63),
        dense(0xff, 1 << 63),
    ];
    let expected: Vec<_> = cases.iter().map(|raw| parent_replacement(raw)).collect();
    let deadline = Instant::now() + Duration::from_secs(3600);
    let wal = directory.0.join("state.wal");
    {
        let store = WriteStore::open_with_shards(&directory.0, 1)?;
        for (index, raw) in cases.iter().enumerate() {
            let key = index.to_le_bytes();
            store.put(&key, raw, Some(deadline))?;
            let db = Native::new(&store);
            assert_eq!(db.pfcount(&key)?, expected[index].1);
            assert_eq!(
                store.read(&key, |raw| raw.map(<[u8]>::to_vec))?,
                Some(expected[index].0.clone())
            );
            assert_eq!(store.expiration(&key)?, Some(Some(deadline)));
        }
        store.durability_barrier()?;
    }
    {
        let store = DurableStore::open_with_shards(&directory.0, 1)?;
        for (index, raw) in cases.iter().enumerate() {
            let key = index.to_le_bytes();
            let reopened_deadline = store.expiration(&key)?.flatten().unwrap();
            assert_eq!(
                store.read(&key, |raw| raw.map(<[u8]>::to_vec))?,
                Some(expected[index].0.clone())
            );
            store.put(&key, raw, Some(reopened_deadline))?;
            let before = fs::read(&wal)?;
            let db = Native::new(&store);
            assert_eq!(db.pfcount(&key)?, expected[index].1);
            assert!(fs::read(&wal)?.len() > before.len());
            assert_eq!(
                store.read(&key, |raw| raw.map(<[u8]>::to_vec))?,
                Some(expected[index].0.clone())
            );
            assert_eq!(store.expiration(&key)?, Some(Some(reopened_deadline)));
            let before = fs::read(&wal)?;
            assert_eq!(db.pfcount(&key)?, expected[index].1);
            // Parent semantics deliberately append another refresh when the
            // accepted estimator result still has its high cache bit set.
            if expected[index].0[15] & 128 == 0 {
                assert_eq!(fs::read(&wal)?, before);
            } else {
                assert!(fs::read(&wal)?.len() > before.len());
            }
        }
    }
    let store = WriteStore::open_with_shards(&directory.0, 1)?;
    for (index, (bytes, _)) in expected.iter().enumerate() {
        let key = index.to_le_bytes();
        assert_eq!(
            store.read(&key, |raw| raw.map(<[u8]>::to_vec))?,
            Some(bytes.clone())
        );
        assert!(store.expiration(&key)?.flatten().is_some());
    }
    Ok(())
}

#[cfg(feature = "search")]
#[test]
fn aggregate_hll_merges_only_valid_search_registers() {
    let mut left = AggregateHll::default();
    assert_eq!(left.estimate(), 0.);
    left.add_hash(0);
    left.add_hash(0x01000008);
    let mut right = AggregateHll::default();
    right.add_hash(0x01000001);
    right.add_hash(0xff000002_u64 << 32);
    let mut raw = right.encode();
    let mut expected = vec![0; 261];
    expected[4..7].copy_from_slice(&[8, 25, 4]);
    raw[260] = 26;
    raw[7] = 12;
    left.merge_encoded(&raw);
    left.merge_encoded(&raw[..260]);
    raw[260] = 2;
    raw[4] = 9;
    left.merge_encoded(&raw);
    assert_eq!(left.encode(), expected);
    expected[260] = 2;
    for _ in 0..2 {
        left.merge_encoded(&right.encode());
    }
    assert_eq!(left.encode(), expected);
    assert_eq!(left.estimate(), 3.);
}
