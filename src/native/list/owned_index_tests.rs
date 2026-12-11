//! Common parent/candidate checks for taking the selected Cow's ownership.
//! Copy this file and its cfg(test) declaration unchanged to parent 3549cd7.
//! The original three single_read_tests and their frozen visitor stay intact.

use super::*;
use crate::ByteStore;

const KEY: &[u8] = b"owned-index";
type IndexOutcome = Result<Option<Vec<u8>>, (io::ErrorKind, String)>;

// Freeze 3549cd7's LINDEX composition. This candidate does not change the
// public visitor, whose earlier implementation also has a separate frozen
// oracle in single_read_tests.rs.
fn legacy_index(db: &Native<&ByteStore>, index: i64) -> io::Result<Option<Vec<u8>>> {
    let mut value = None;
    db.visit_lrange(KEY, index, index, |bytes| {
        value = Some(bytes.to_vec());
        Ok(())
    })?;
    Ok(value)
}

fn outcome(result: io::Result<Option<Vec<u8>>>) -> IndexOutcome {
    result.map_err(|error| (error.kind(), error.to_string()))
}

fn compared_index(db: &Native<&ByteStore>, index: i64) -> IndexOutcome {
    let actual = outcome(db.lindex(KEY, index));
    let legacy = outcome(legacy_index(db, index));
    assert_eq!(actual, legacy, "old visitor composition, index={index}");
    actual
}

fn corrupt_outcome() -> IndexOutcome {
    Err((
        io::ErrorKind::InvalidData,
        "invalid encoded collection".to_owned(),
    ))
}

#[test]
fn owned_index_results_are_independent_after_mutation_deletion_and_store_drop() -> io::Result<()> {
    let large = vec![b'X'; 32 * 1024];
    let spacer = vec![b'Y'; large.len() + 1];
    let small: Vec<_> = (0..7).map(|i| vec![i; 32]).collect();
    for left in [false, true] {
        let small_at = if left { 0 } else { small.len() - 1 };
        let (mut expected_large, mut expected_small) = (large.clone(), small[small_at].clone());
        expected_large[0] ^= 0xff;
        expected_small[0] ^= 0xff;
        let (saved_large, saved_small) = {
            let store = ByteStore::new(1);
            let db = Native::new(&store);
            // The same public-operation wrap recipe as single_read_tests.
            let mut initial = vec![large.as_slice(), spacer.as_slice()];
            initial.extend(small.iter().map(Vec::as_slice));
            db.rpush(KEY, &initial)?;
            assert_eq!(db.lpop(KEY)?.as_deref(), Some(large.as_slice()));
            db.rpush(KEY, &[&large])?;
            assert_eq!(db.lpop(KEY)?.as_deref(), Some(spacer.as_slice()));
            if left {
                for value in &small {
                    assert_eq!(db.lpop(KEY)?.as_deref(), Some(value.as_slice()));
                    db.rpush(KEY, &[value])?;
                }
            }
            let raw = store.get_owned(KEY).unwrap();
            let mut view = ListView::open(Some(&raw))?;
            assert!(
                matches!(view.one(left)?, Cow::Owned(_)),
                "large payload wraps"
            );
            assert!(
                matches!(view.one(left)?, Cow::Borrowed(_)),
                "neighbor is contiguous"
            );

            let large_index = if left { 0 } else { -1 };
            let small_index = if left { 1 } else { -2 };
            let mut saved_large = compared_index(&db, large_index)
                .expect("valid wrapped record")
                .expect("selected wrapped index");
            let mut saved_small = compared_index(&db, small_index)
                .expect("valid contiguous record")
                .expect("selected contiguous index");
            assert_eq!(saved_large, large);
            assert_eq!(saved_small, small[small_at]);
            saved_large[0] ^= 0xff;
            saved_small[0] ^= 0xff;
            assert_eq!(
                store.get_owned(KEY),
                Some(raw),
                "returned bytes never alias the ring"
            );
            assert!(db.del(KEY)?);
            assert!(!db.exists(KEY)?);
            (saved_large, saved_small)
        };
        // Both returned allocations remain usable after their backend is gone.
        assert_eq!(saved_large, expected_large);
        assert_eq!(saved_small, expected_small);
    }
    Ok(())
}

#[test]
fn owned_index_preserves_left_tie_direction_and_unvisited_corruption() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let original = encode_list(&[b"a", b"b", b"c", b"d", b"e"])?;
    for damaged in [0, 2, 4] {
        let mut raw = original.clone();
        let at = ring::HEADER + damaged * 9;
        raw[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        store.set(KEY, &raw);
        for index in [2, -3] {
            let expected = if damaged <= 2 {
                corrupt_outcome()
            } else {
                // The equal-distance choice must remain left. Right-side
                // damage is outside the old reader's observation boundary.
                Ok(Some(b"c".to_vec()))
            };
            assert_eq!(compared_index(&db, index), expected, "damaged={damaged}");
        }
        assert_eq!(store.get_owned(KEY), Some(raw));
    }
    Ok(())
}

#[test]
fn owned_index_extremes_keep_header_errors_and_do_not_scan_unselected_records() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let indices = [i64::MIN, -4, 3, i64::MAX];
    for index in indices {
        assert_eq!(compared_index(&db, index), Ok(None), "missing key");
    }
    db.set(KEY, b"string")?;
    let wrong = store.get_owned(KEY).unwrap();
    for index in indices {
        assert_eq!(
            compared_index(&db, index),
            Err((
                io::ErrorKind::InvalidInput,
                "WRONGTYPE Operation against a key holding the wrong kind of value".to_owned(),
            )),
        );
    }
    assert_eq!(store.get_owned(KEY), Some(wrong));

    let original = encode_list(&[b"".as_slice(), b"\0\xff", b"tail"])?;
    let head = ring::Head::open(Some(&original))?;
    let mut bad_headers = vec![original[..ring::HEADER - 1].to_vec()];
    for (offset, value) in [
        (2, 0),
        (2, head.used / 8 + 1),
        (10, head.capacity),
        (18, head.capacity + 1),
    ] {
        let mut raw = original.clone();
        raw[offset..offset + 8].copy_from_slice(&(value as u64).to_le_bytes());
        bad_headers.push(raw);
    }
    for raw in bad_headers {
        store.set(KEY, &raw);
        for index in indices {
            assert_eq!(compared_index(&db, index), corrupt_outcome(), "bad header");
        }
        assert_eq!(store.get_owned(KEY), Some(raw));
    }

    let mut bad_length = original.clone();
    bad_length[ring::HEADER..ring::HEADER + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let mut bad_final_cursor = original.clone();
    bad_final_cursor[2..10].copy_from_slice(&1u64.to_le_bytes());
    for raw in [bad_length, bad_final_cursor] {
        store.set(KEY, &raw);
        // A valid header still permits an empty range without inspecting the
        // body. Reading the first record must expose the independent defect.
        for index in indices {
            assert_eq!(compared_index(&db, index), Ok(None), "unselected body");
        }
        assert_eq!(compared_index(&db, 0), corrupt_outcome(), "selected body");
        assert_eq!(store.get_owned(KEY), Some(raw));
    }
    Ok(())
}
