use super::*;
use crate::ByteStore;
use std::time::{Duration, Instant};

mod parent_6f3;

const OWNER: &[u8] = b"resident";
const INTRUDER: &[u8] = b"challenger";
const OTHER: &[u8] = b"other";
const STEP: u64 = 0x9e3779b97f4a7c15;
const MISSING: &str = "missing TopK fixture";

fn observed<T>(result: io::Result<T>) -> Result<T, (io::ErrorKind, String)> {
    result.map_err(|error| (error.kind(), error.to_string()))
}

fn encoded(sketch: &TopK<'_>) -> Vec<u8> {
    let mut out = vec![crate::native::ESC, b'K'];
    sketch.encode(&mut out).unwrap();
    out
}

fn parent_encoded(sketch: &parent_6f3::TopK<'_>) -> Vec<u8> {
    let mut out = vec![crate::native::ESC, b'K'];
    sketch.encode(&mut out).unwrap();
    out
}

fn open(raw: &[u8]) -> TopK<'_> {
    let Sketch::TopK(sketch) = Sketch::open(raw).unwrap() else {
        panic!("expected TopK fixture");
    };
    sketch
}

fn parent_open(raw: &[u8]) -> io::Result<parent_6f3::TopK<'_>> {
    // The frozen TopK decoder is exercised through the unchanged Sketch
    // framing. Invalid cases below use this type or an incomplete prefix.
    let body = raw
        .strip_prefix(&[crate::native::ESC, b'K'])
        .ok_or_else(|| {
            invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
        })?;
    let mut reader = Reader(body);
    let sketch = parent_6f3::TopK::decode(&mut reader)?;
    if !reader.0.is_empty() {
        return Err(corrupt());
    }
    Ok(sketch)
}

fn parent_step(raw: &[u8], item: &[u8], amount: u32) -> io::Result<(Vec<u8>, Option<Vec<u8>>)> {
    let mut sketch = parent_open(raw)?;
    let evicted = sketch.add(item, amount);
    Ok((parent_encoded(&sketch), evicted))
}

fn native_add<B: NativeBackend>(
    db: &Native<B>,
    key: &[u8],
    item: &[u8],
    amount: u32,
) -> io::Result<Option<Vec<u8>>> {
    db.sketch_update(
        key,
        b'K',
        || Err(invalid(MISSING)),
        |sketch| {
            let Sketch::TopK(sketch) = sketch else {
                unreachable!()
            };
            Ok(sketch.add(item, amount))
        },
    )
}

fn fixture(k: u32, width: u32, depth: u32, decay: f64, count: u32, seed: u64) -> Vec<u8> {
    let mut sketch = TopK::new(k, width, depth, decay).unwrap();
    for at in 0..width as usize * depth as usize {
        sketch.set_bucket(at, hash32(OWNER, 1919), count);
    }
    sketch.add(OWNER, 0);
    sketch.set_seed(seed);
    encoded(&sketch)
}

fn compare_stream(raw: &[u8], observations: &[(&[u8], u32)], owned: bool) {
    let mut expected = parent_open(raw).unwrap();
    let mut actual = open(raw);
    if owned {
        let _ = actual.buckets.to_mut();
    }
    for (step, &(item, amount)) in observations.iter().enumerate() {
        assert_eq!(
            actual.add(item, amount),
            expected.add(item, amount),
            "eviction at {step}"
        );
        assert_eq!(
            encoded(&actual),
            parent_encoded(&expected),
            "full state at {step}"
        );
        assert_eq!(actual.list(), expected.list(), "heap order at {step}");
        for item in [OWNER, INTRUDER, OTHER, b"".as_slice()] {
            assert_eq!(actual.count(item), expected.count(item));
            assert_eq!(actual.contains(item), expected.contains(item));
        }
    }
}

#[test]
fn unchanged_collision_keeps_borrowed_buckets_and_full_rng_state() {
    let decay = 0.9_f64;
    let count = 100_000u32;
    assert_eq!(
        decay.powf(255.).powf(f64::from(count / 255)) * decay.powf(f64::from(count % 255)),
        0.
    );
    assert_ne!(hash32(OWNER, 1919), hash32(INTRUDER, 1919));
    for (width, depth) in [(1, 1), (1, 4), (256, 4)] {
        for amount in [1u32, 1024, 100_000] {
            let seed = u64::MAX - 1;
            let raw = fixture(4, width, depth, decay, count, seed);
            let mut expected = parent_open(&raw).unwrap();
            let mut actual = open(&raw);
            let borrowed = actual.counters().as_ptr();
            assert!(matches!(actual.buckets, Cow::Borrowed(_)));
            assert_eq!(actual.add(INTRUDER, amount), expected.add(INTRUDER, amount));
            assert_eq!(encoded(&actual), parent_encoded(&expected));
            assert_eq!(
                actual.random,
                seed.wrapping_add(
                    STEP.wrapping_mul(u64::from(depth))
                        .wrapping_mul(u64::from(amount))
                )
            );
            assert_eq!(actual.counters(), open(&raw).counters());
            assert!(matches!(actual.buckets, Cow::Borrowed(_)));
            assert_eq!(actual.counters().as_ptr(), borrowed);
            // This is a structural ownership assertion, not an allocation
            // counter or an end-to-end performance measurement.
            assert_ne!(expected.counters().as_ptr(), borrowed);
            compare_stream(&raw, &[(INTRUDER, amount), (OWNER, 1), (OTHER, 2)], true);
        }
    }
}

#[test]
fn equal_count_replacement_still_materializes_and_preserves_zero_draw_success() {
    for (decay, depth, seed) in [(1., 4, 7), (f64::from_bits(1), 1, 0u64.wrapping_sub(STEP))] {
        let raw = fixture(1, 1, depth, decay, 1, seed);
        let mut expected = parent_open(&raw).unwrap();
        let mut actual = open(&raw);
        assert_eq!(actual.add(INTRUDER, 1), expected.add(INTRUDER, 1));
        assert!(matches!(actual.buckets, Cow::Owned(_)));
        for at in 0..depth as usize {
            // Comparing only the count would incorrectly skip this write.
            assert_eq!(actual.bucket(at), (hash32(INTRUDER, 1919), 1));
        }
        assert_eq!(encoded(&actual), parent_encoded(&expected));
        compare_stream(
            &raw,
            &[(INTRUDER, 1), (OTHER, 0), (OWNER, 1), (OTHER, 2)],
            false,
        );
    }
}

#[test]
fn mixed_rows_probability_boundaries_and_owned_streams_match_frozen_parent() {
    for decay in [
        1.,
        0.999_999,
        0.9,
        0.5,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ] {
        for seed in [0, 1, u64::MAX, 0u64.wrapping_sub(STEP)] {
            let raw = fixture(4, 7, 5, decay, 3, seed);
            let mut initial = open(&raw);
            for row in 0..initial.depth {
                let at = row as usize * initial.width as usize
                    + (hash32(INTRUDER, row) % initial.width) as usize;
                let (fp, count) = match row {
                    0 => (hash32(OWNER, 1919), 100_000),
                    1 => (hash32(OWNER, 1919), 0),
                    2 => (hash32(INTRUDER, 1919), u32::MAX),
                    3 => (hash32(OWNER, 1919), 1),
                    _ => (hash32(OWNER, 1919), 255),
                };
                initial.set_bucket(at, fp, count);
            }
            let raw = encoded(&initial);
            for owned in [false, true] {
                compare_stream(
                    &raw,
                    &[
                        (INTRUDER, 0),
                        (INTRUDER, 1),
                        (OWNER, 2),
                        (INTRUDER, 257),
                        (OTHER, 3),
                        (OWNER, 0),
                        (b"a\0b", 5),
                    ],
                    owned,
                );
            }
        }
    }
    for count in [0, 1, 254, 255, 256, 257, u32::MAX] {
        let raw = fixture(1, 1, 3, 0.9, count, u64::MAX);
        compare_stream(
            &raw,
            &[(OWNER, 0), (INTRUDER, 0), (OWNER, 1), (INTRUDER, 2)],
            false,
        );
    }
}

fn invalid_fixtures(raw: &[u8]) -> Vec<Vec<u8>> {
    let mut cases: Vec<_> = (0..raw.len()).map(|end| raw[..end].to_vec()).collect();
    for offset in [2, 6, 10] {
        let mut bad = raw.to_vec();
        bad[offset..offset + 4].fill(0);
        cases.push(bad);
    }
    for bits in [
        0,
        (-0.0_f64).to_bits(),
        (-1.0_f64).to_bits(),
        1.1_f64.to_bits(),
        f64::INFINITY.to_bits(),
        f64::NAN.to_bits(),
    ] {
        let mut bad = raw.to_vec();
        bad[14..22].copy_from_slice(&bits.to_le_bytes());
        cases.push(bad);
    }
    let mut bad = raw.to_vec();
    bad[2..6].copy_from_slice(&u32::MAX.to_le_bytes());
    cases.push(bad);
    let buckets = open(raw).counters().len();
    let mut bad = raw.to_vec();
    bad[30..34].copy_from_slice(&(buckets as u32 + 1).to_le_bytes());
    cases.push(bad);
    let mut bad = raw.to_vec();
    bad[34 + buckets + 8] = 2;
    cases.push(bad);
    let mut bad = raw.to_vec();
    bad.push(0);
    cases.push(bad);
    cases
}

#[test]
fn native_updates_preserve_complete_bytes_ttl_and_error_atomicity() {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let deadline = Instant::now() + Duration::from_secs(3600);
    let mut expected = fixture(1, 1, 4, 0.9, 100_000, u64::MAX);
    store.put(b"k", &expected, Some(deadline)).unwrap();
    for (item, amount) in [
        (INTRUDER, 1),
        (OTHER, 1024),
        (OWNER, 0),
        (OWNER, 1),
        (INTRUDER, 0),
    ] {
        let (next, evicted) = parent_step(&expected, item, amount).unwrap();
        assert_eq!(native_add(&db, b"k", item, amount).unwrap(), evicted);
        assert_eq!(store.get_owned(b"k"), Some(next.clone()));
        assert_eq!(store.expiration(b"k"), Some(Some(deadline)));
        expected = next;
    }

    let raw = fixture(1, 1, 4, 0.9, 100_000, 9);
    for bad in invalid_fixtures(&raw) {
        assert!(parent_open(&bad).is_err());
        store.put(b"bad", &bad, Some(deadline)).unwrap();
        let before = store.read(b"bad", |value| value.unwrap().as_ptr() as usize);
        assert_eq!(
            observed(native_add(&db, b"bad", INTRUDER, 1)),
            observed(parent_step(&bad, INTRUDER, 1).map(|(_, evicted)| evicted))
        );
        assert_eq!(store.get_owned(b"bad"), Some(bad));
        assert_eq!(store.expiration(b"bad"), Some(Some(deadline)));
        assert_eq!(
            store.read(b"bad", |value| value.unwrap().as_ptr() as usize),
            before
        );
    }
    for raw in [
        fixture(1, 1, 4, 0.9, 100_000, 9),
        fixture(1, 1, 4, 1., 1, 9),
    ] {
        store.put(b"k", &raw, Some(deadline)).unwrap();
        let before = store.read(b"k", |value| value.unwrap().as_ptr() as usize);
        let result = db.sketch_update(
            b"k",
            b'K',
            || Err(invalid(MISSING)),
            |sketch| {
                let Sketch::TopK(sketch) = sketch else {
                    unreachable!()
                };
                sketch.add(INTRUDER, 1);
                Err::<(), _>(invalid("stop after local update"))
            },
        );
        assert_eq!(
            observed(result),
            Err((
                io::ErrorKind::InvalidInput,
                "stop after local update".into()
            ))
        );
        assert_eq!(store.get_owned(b"k"), Some(raw));
        assert_eq!(store.expiration(b"k"), Some(Some(deadline)));
        assert_eq!(
            store.read(b"k", |value| value.unwrap().as_ptr() as usize),
            before
        );
    }
    assert_eq!(
        observed(native_add(&db, b"missing", INTRUDER, 1)),
        Err((io::ErrorKind::InvalidInput, MISSING.into()))
    );
    assert_eq!(store.get_owned(b"missing"), None);
}

#[cfg(feature = "persistence")]
#[test]
fn write_sync_reopen_preserves_rng_bytes_ttl_and_every_successful_put() -> io::Result<()> {
    use crate::{DurableStore, WriteStore};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let directory = Directory(std::env::temp_dir().join(format!(
        "nazo-topk-cow-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&directory.0)?;
    let wal = directory.0.join("state.wal");
    let deadline = Instant::now() + Duration::from_secs(3600);
    let mut expected = [
        (
            b"unchanged".as_slice(),
            fixture(1, 1, 4, 0.9, 100_000, u64::MAX),
        ),
        (b"replacement".as_slice(), fixture(1, 1, 4, 1., 1, u64::MAX)),
    ];
    let corrupt = expected[0].1[..20].to_vec();
    {
        let store = WriteStore::open_with_shards(&directory.0, 1)?;
        store.put(b"bad", &corrupt, Some(deadline))?;
        for (key, raw) in &mut expected {
            store.put(key, raw, Some(deadline))?;
            store.durability_barrier()?;
            let before = fs::metadata(&wal)?.len();
            let (next, evicted) = parent_step(raw, INTRUDER, 1)?;
            assert_eq!(native_add(&Native::new(&store), key, INTRUDER, 1)?, evicted);
            store.durability_barrier()?;
            assert!(fs::metadata(&wal)?.len() > before);
            assert_eq!(
                store.read(key, |raw| raw.map(<[u8]>::to_vec))?,
                Some(next.clone())
            );
            assert_eq!(store.expiration(key)?, Some(Some(deadline)));
            *raw = next;
        }
    }
    {
        let store = DurableStore::open_with_shards(&directory.0, 1)?;
        for (key, raw) in &mut expected {
            assert_eq!(
                store.read(key, |value| value.map(<[u8]>::to_vec))?,
                Some(raw.clone())
            );
            let recovered_deadline = store.expiration(key)?.flatten().unwrap();
            let before = fs::metadata(&wal)?.len();
            let (next, evicted) = parent_step(raw, INTRUDER, 2)?;
            assert_eq!(native_add(&Native::new(&store), key, INTRUDER, 2)?, evicted);
            assert!(fs::metadata(&wal)?.len() > before);
            assert_eq!(
                store.read(key, |value| value.map(<[u8]>::to_vec))?,
                Some(next.clone())
            );
            assert_eq!(store.expiration(key)?, Some(Some(recovered_deadline)));
            *raw = next;
        }
        let before = fs::read(&wal)?;
        assert!(native_add(&Native::new(&store), b"bad", INTRUDER, 1).is_err());
        assert_eq!(
            store.read(b"bad", |value| value.map(<[u8]>::to_vec))?,
            Some(corrupt.clone())
        );
        assert_eq!(fs::read(&wal)?, before);
    }
    {
        let store = WriteStore::open_with_shards(&directory.0, 1)?;
        for (key, raw) in &mut expected {
            assert_eq!(
                store.read(key, |value| value.map(<[u8]>::to_vec))?,
                Some(raw.clone())
            );
            let recovered_deadline = store.expiration(key)?.flatten().unwrap();
            let (next, evicted) = parent_step(raw, OTHER, 0)?;
            assert_eq!(next, *raw);
            let before = fs::metadata(&wal)?.len();
            assert_eq!(native_add(&Native::new(&store), key, OTHER, 0)?, evicted);
            store.durability_barrier()?;
            assert!(
                fs::metadata(&wal)?.len() > before,
                "unchanged postimage still uses the original Put"
            );
            assert_eq!(
                store.read(key, |value| value.map(<[u8]>::to_vec))?,
                Some(next.clone())
            );
            assert_eq!(store.expiration(key)?, Some(Some(recovered_deadline)));
            let before = fs::read(&wal)?;
            let result = Native::new(&store).sketch_update(
                key,
                b'K',
                || Err(invalid(MISSING)),
                |sketch| {
                    let Sketch::TopK(sketch) = sketch else {
                        unreachable!()
                    };
                    sketch.add(INTRUDER, 1);
                    Err::<(), _>(invalid("stop after local update"))
                },
            );
            assert!(result.is_err());
            store.durability_barrier()?;
            assert_eq!(fs::read(&wal)?, before);
            assert_eq!(
                store.read(key, |value| value.map(<[u8]>::to_vec))?,
                Some(next)
            );
            assert_eq!(store.expiration(key)?, Some(Some(recovered_deadline)));
        }
    }
    let store = DurableStore::open_with_shards(&directory.0, 1)?;
    for (key, raw) in expected {
        assert_eq!(
            store.read(key, |value| value.map(<[u8]>::to_vec))?,
            Some(raw)
        );
        assert!(store.expiration(key)?.flatten().is_some());
    }
    assert_eq!(
        store.read(b"bad", |value| value.map(<[u8]>::to_vec))?,
        Some(corrupt)
    );
    Ok(())
}
