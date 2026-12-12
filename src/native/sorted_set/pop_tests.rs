use super::*;

// Retain the pre-optimization implementation as an independent byte-for-byte
// oracle. In particular, it accepts decodable noncanonical ordering and does
// not normalize signed zero or duplicate members.
fn original_pop(raw: Option<&[u8]>, count: usize, max: bool) -> io::Result<PopChange> {
    let mut pack = Pack::open(raw, ZSET)?;
    let total = pack.count;
    let take = count.min(total);
    let mut out = header(ZSET, total - take)?;
    let mut result = Vec::with_capacity(take);
    for i in 0..total {
        let (member, score) = next(&mut pack)?;
        if if max { i >= total - take } else { i < take } {
            result.push((member.to_vec(), score))
        } else {
            out.extend_from_slice(&score.to_le_bytes());
            append(&mut out, member)?
        }
    }
    pack.done()?;
    if max {
        result.reverse()
    }
    Ok((
        if take == 0 {
            Change::Keep
        } else if take == total {
            Change::Delete
        } else {
            Change::set(out)
        },
        result,
    ))
}

fn encoded(rows: &[(&[u8], f64)]) -> Vec<u8> {
    let mut raw = header(ZSET, rows.len()).unwrap();
    for &(member, score) in rows {
        raw.extend_from_slice(&score.to_le_bytes());
        append(&mut raw, member).unwrap();
    }
    raw
}

fn assert_same(raw: Option<&[u8]>, count: usize, max: bool) {
    let actual = pop(raw, count, max);
    let expected = original_pop(raw, count, max);
    match (actual, expected) {
        (Ok((actual_change, actual_rows)), Ok((expected_change, expected_rows))) => {
            match (actual_change, expected_change) {
                (Change::Keep, Change::Keep) | (Change::Delete, Change::Delete) => {}
                (
                    Change::Put {
                        value: actual,
                        expires_at: actual_expiry,
                    },
                    Change::Put {
                        value: expected,
                        expires_at: expected_expiry,
                    },
                ) => {
                    assert_eq!(actual, expected, "encoded rows, count={count}, max={max}");
                    assert_eq!(actual_expiry, expected_expiry);
                }
                (actual, expected) => {
                    panic!("change mismatch, count={count}, max={max}: {actual:?} != {expected:?}");
                }
            }
            let bits = |rows: Vec<(Vec<u8>, f64)>| {
                rows.into_iter()
                    .map(|(member, score)| (member, score.to_bits()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                bits(actual_rows),
                bits(expected_rows),
                "returned rows, count={count}, max={max}"
            );
        }
        (Err(actual), Err(expected)) => {
            assert_eq!(actual.kind(), expected.kind());
            assert_eq!(actual.to_string(), expected.to_string());
        }
        (actual, expected) => {
            panic!("result mismatch, count={count}, max={max}: {actual:?} != {expected:?}");
        }
    }
}

#[test]
fn sorted_pop_preserves_bytes_and_order_for_every_retained_slice() {
    let ordered = encoded(&[
        (b"negative-infinity", f64::NEG_INFINITY),
        (b"", -1.),
        (b"\x00\xff", -0.),
        (b"\xff\x00", 0.),
        (b"a", 3.5),
        (b"b", 3.5),
        (b"positive-infinity", f64::INFINITY),
    ]);
    let noncanonical = encoded(&[
        (b"duplicate", 9.),
        (b"", -0.),
        (b"duplicate", f64::NEG_INFINITY),
        (b"\xff\0\x80", f64::INFINITY),
        (b"duplicate", 0.),
        (b"last", -9.),
    ]);
    let empty = encoded(&[]);
    let single = encoded(&[(b"\0\xff", -0.)]);
    for raw in [
        None,
        Some(empty.as_slice()),
        Some(single.as_slice()),
        Some(ordered.as_slice()),
        Some(noncanonical.as_slice()),
    ] {
        for count in (0..=9).chain([usize::MAX]) {
            for max in [false, true] {
                assert_same(raw, count, max);
            }
        }
    }
}

#[test]
fn sorted_pop_matches_original_for_long_members_and_noncanonical_rows() {
    let members: Vec<_> = (0..33).map(|i| vec![(i % 11) as u8; i * 127]).collect();
    let rows: Vec<_> = members
        .iter()
        .enumerate()
        .map(|(i, member)| (member.as_slice(), (32 - i) as f64))
        .collect();
    let raw = encoded(&rows);
    for count in [0, 1, 2, 16, 31, 32, 33, 34, usize::MAX] {
        for max in [false, true] {
            assert_same(Some(&raw), count, max);
        }
    }
}

#[test]
fn sorted_pop_preserves_complete_validation_for_noop_partial_and_full_pop() {
    let valid = encoded(&[(b"first", 1.), (b"second", -0.), (b"third", f64::INFINITY)]);
    let mut cases = vec![b"wrong-type".to_vec()];
    for len in 0..valid.len() {
        cases.push(valid[..len].to_vec());
    }
    let mut trailing = valid.clone();
    trailing.push(0);
    cases.push(trailing);
    let mut excessive_length = valid.clone();
    excessive_length[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
    cases.push(excessive_length);
    let mut too_many_rows = valid.clone();
    too_many_rows[2..6].copy_from_slice(&4u32.to_le_bytes());
    cases.push(too_many_rows);
    let mut too_few_rows = valid;
    too_few_rows[2..6].copy_from_slice(&2u32.to_le_bytes());
    cases.push(too_few_rows);
    for nan in [f64::NAN, f64::from_bits(0x7ff0_0000_0000_0001)] {
        cases.push(encoded(&[(b"first", 1.), (b"invalid", nan)]));
    }
    for raw in &cases {
        for count in [0, 1, 2, 3, usize::MAX] {
            for max in [false, true] {
                assert_same(Some(raw), count, max);
                assert!(pop(Some(raw), count, max).is_err());
            }
        }
    }
}
