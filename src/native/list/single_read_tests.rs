//! Common parent/candidate oracle for the recovered single-read change. This
//! file and its cfg(test) module declaration can be copied unchanged to b49ee6a.

use super::*;
use crate::ByteStore;

const KEY: &[u8] = b"single-read";
type VisitCase<'a> = (
    i64,
    i64,
    Option<usize>,
    Option<usize>,
    &'a [usize],
    Option<io::ErrorKind>,
);

// Freeze the old visitor, including reverse buffering before the first
// callback. Discarded records use one(), as in the recovered A parent, so this
// also checks the interaction with B's no-materialization skip path.
fn legacy_visit(
    raw: Option<&[u8]>,
    start: i64,
    stop: i64,
    mut visit: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<usize> {
    let mut view = ListView::open(raw)?;
    let bounds = range(view.h.count, start, stop);
    if bounds.start <= view.h.count - bounds.end {
        for _ in 0..bounds.start {
            view.one(true)?;
        }
        for _ in bounds.clone() {
            visit(&view.one(true)?)?;
        }
    } else {
        for _ in bounds.end..view.h.count {
            view.one(false)?;
        }
        let mut values = Vec::with_capacity(bounds.len());
        for _ in bounds.clone() {
            values.push(view.one(false)?);
        }
        for value in values.iter().rev() {
            visit(value)?;
        }
    }
    Ok(bounds.len())
}

fn legacy_index(raw: Option<&[u8]>, index: i64) -> io::Result<Option<Vec<u8>>> {
    let mut values = Vec::new();
    legacy_visit(raw, index, index, |value| {
        values.push(value.to_vec());
        Ok(())
    })?;
    Ok(values.pop())
}

fn outcome<T>(result: io::Result<T>) -> Result<T, (io::ErrorKind, String)> {
    result.map_err(|error| (error.kind(), error.to_string()))
}

fn compare_index(db: &Native<&ByteStore>, raw: Option<&[u8]>, index: i64) {
    let actual = outcome(db.lindex(KEY, index));
    // Public composition and the frozen internal visitor are separate oracles.
    let public = outcome(db.lrange(KEY, index, index).map(|mut values| values.pop()));
    let legacy = outcome(legacy_index(raw, index));
    assert_eq!(actual, public, "public LINDEX/LRANGE, index={index}");
    assert_eq!(actual, legacy, "frozen visitor, index={index}");
}

fn callback(visited: &mut Vec<Vec<u8>>, value: &[u8], stop_after: Option<usize>) -> io::Result<()> {
    visited.push(value.to_vec());
    if stop_after == Some(visited.len()) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "single-read callback stopped",
        ));
    }
    Ok(())
}

fn compare_visits(
    db: &Native<&ByteStore>,
    raw: Option<&[u8]>,
    first: i64,
    last: i64,
    stop_after: Option<usize>,
    expected_values: &[Vec<u8>],
    expected_error: Option<io::ErrorKind>,
) {
    let mut actual_values = Vec::new();
    let actual = outcome(db.visit_lrange(KEY, first, last, |value| {
        callback(&mut actual_values, value, stop_after)
    }));
    let mut legacy_values = Vec::new();
    let legacy = outcome(legacy_visit(raw, first, last, |value| {
        callback(&mut legacy_values, value, stop_after)
    }));
    assert_eq!(
        actual, legacy,
        "range {first}..={last}, stop={stop_after:?}"
    );
    assert_eq!(actual_values, legacy_values, "callback order/count");
    assert_eq!(
        actual_values, expected_values,
        "independent callback expectation"
    );
    match expected_error {
        Some(kind) => assert_eq!(actual.unwrap_err().0, kind),
        None => assert_eq!(actual.unwrap(), expected_values.len()),
    }
}

#[test]
fn single_index_matches_public_and_frozen_oracles_at_boundaries() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let indices = [i64::MIN, -6, -5, -3, -1, 0, 1, 2, 3, 4, 5, i64::MAX];
    for index in indices {
        compare_index(&db, None, index);
        assert_eq!(db.lindex(KEY, index)?, None);
    }
    db.set(KEY, b"wrong type")?;
    let wrong = store.get_owned(KEY).unwrap();
    for index in [i64::MIN, -1, 0, i64::MAX] {
        compare_index(&db, Some(&wrong), index);
        assert!(db.lindex(KEY, index).is_err());
    }
    db.del(KEY)?;
    let values = [b"".as_slice(), b"one", b"\0\xff", b"three", b"four"];
    db.rpush(KEY, &values)?;
    let raw = store.get_owned(KEY).unwrap();
    for index in indices {
        compare_index(&db, Some(&raw), index);
        let position = if index < 0 {
            values.len() as i128 + index as i128
        } else {
            index as i128
        };
        let expected = usize::try_from(position)
            .ok()
            .and_then(|i| values.get(i))
            .map(|v| v.to_vec());
        assert_eq!(db.lindex(KEY, index)?, expected);
    }
    for (first, last) in [
        (1, 1),
        (3, 3),
        (0, 1),
        (3, 4),
        (2, 1),
        (4, 3),
        (8, 7),
        (-8, -7),
    ] {
        let expected: Vec<_> = values[range(values.len(), first, last)]
            .iter()
            .map(|v| v.to_vec())
            .collect();
        compare_visits(&db, Some(&raw), first, last, None, &expected, None);
    }
    assert_eq!(store.get_owned(KEY), Some(raw));
    Ok(())
}

#[test]
fn single_read_keeps_error_precedence_and_callback_timing() -> io::Result<()> {
    use io::ErrorKind::{Interrupted, InvalidData};
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let values = [b"a".as_slice(), b"b", b"c", b"d", b"e"];
    let original = encode_list(&values)?;
    // first, last, damaged record, callback stop, observed logical positions,
    // error. Damage beyond the visited side must remain unobserved; reverse
    // multi-row traversal validates selected records before invoking callbacks.
    let cases: &[VisitCase<'_>] = &[
        (1, 1, Some(0), None, &[], Some(InvalidData)),
        (1, 1, Some(1), None, &[], Some(InvalidData)),
        (1, 1, Some(4), None, &[1], None),
        (3, 3, Some(4), None, &[], Some(InvalidData)),
        (3, 3, Some(3), None, &[], Some(InvalidData)),
        (3, 3, Some(0), None, &[3], None),
        (0, 1, Some(1), None, &[0], Some(InvalidData)),
        (3, 4, Some(3), None, &[], Some(InvalidData)),
        (3, 4, Some(4), None, &[], Some(InvalidData)),
        (0, 4, Some(4), Some(1), &[0], Some(Interrupted)),
        (3, 4, Some(3), Some(1), &[], Some(InvalidData)),
        (3, 4, None, Some(1), &[3], Some(Interrupted)),
        (1, 1, None, Some(1), &[1], Some(Interrupted)),
        (3, 3, None, Some(1), &[3], Some(Interrupted)),
        (2, 1, None, None, &[], None),
        (2, 1, Some(0), None, &[], Some(InvalidData)),
        (4, 3, None, None, &[], None),
        (4, 3, Some(4), None, &[], Some(InvalidData)),
    ];
    for &(first, last, damaged, stop, seen, error) in cases {
        let mut raw = original.clone();
        if let Some(index) = damaged {
            let at = ring::HEADER + index * 9;
            raw[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        }
        store.set(KEY, &raw);
        let expected: Vec<_> = seen.iter().map(|&i| values[i].to_vec()).collect();
        compare_visits(&db, Some(&raw), first, last, stop, &expected, error);
        if first == last {
            compare_index(&db, Some(&raw), first);
        }
        assert_eq!(store.get_owned(KEY), Some(raw));
    }

    // A valid selected record still fails before its callback if consuming the
    // claimed final record leaves bytes. This also covers the singleton path.
    let mut raw = encode_list(&[b"first", b"later"])?;
    let mut head = ring::Head::open(Some(&raw))?;
    head.count = 1;
    raw[..ring::HEADER].copy_from_slice(&head.bytes());
    store.set(KEY, &raw);
    compare_visits(&db, Some(&raw), 0, 0, None, &[], Some(InvalidData));
    compare_index(&db, Some(&raw), 0);
    assert_eq!(store.get_owned(KEY), Some(raw));
    Ok(())
}

#[test]
fn single_read_handles_wrapped_selected_and_skipped_payloads() -> io::Result<()> {
    let large = vec![b'X'; 32 * 1024];
    let spacer = vec![b'Y'; large.len() + 1];
    let small: Vec<_> = (0..7).map(|i| vec![i; 32]).collect();
    for left in [false, true] {
        let store = ByteStore::new(1);
        let db = Native::new(&store);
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
            "selected end really wraps"
        );
        let mut expected = small.clone();
        if left {
            expected.insert(0, large.clone());
        } else {
            expected.push(large.clone());
        }
        assert_eq!(db.lrange(KEY, 0, -1)?, expected);
        for index in [-9, -8, -2, -1, 0, 1, 6, 7, 8] {
            compare_index(&db, Some(&raw), index);
        }
        let selected = if left { 0 } else { 7 };
        let after_skip = if left { 1 } else { 6 };
        for index in [selected, after_skip] {
            compare_visits(
                &db,
                Some(&raw),
                index,
                index,
                None,
                &[expected[index as usize].clone()],
                None,
            );
            compare_visits(
                &db,
                Some(&raw),
                index,
                index,
                Some(1),
                &[expected[index as usize].clone()],
                Some(io::ErrorKind::Interrupted),
            );
        }
        assert_eq!(store.get_owned(KEY), Some(raw));
    }
    Ok(())
}
