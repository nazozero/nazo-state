//! Independent deterministic-time checks, included as a child of map.rs.
//! These tests exercise the real RegionMap; they do not replace it with a model.
use super::RegionMap;
use crate::joint_cell::HORIZON_INFINITY;
use std::time::{Duration, Instant};

type Map<const H: u8> = RegionMap<u64, u64, true, false, false, false, H>;

fn fixture<const H: u8>() -> (Map<H>, Instant) {
    let mut map = Map::<H>::new(12);
    let anchor = Instant::now() + Duration::from_secs(2);
    // Set the private clock origin before any records or finite hints exist.
    map.anchor = anchor;
    (map, anchor)
}

fn at(anchor: Instant, tick: u64) -> Instant {
    anchor
        .checked_add(Duration::from_nanos(tick))
        .expect("the test target must represent the requested Instant offset")
}

#[test]
fn finite_encoding_never_becomes_infinity_and_is_monotone_at_both_clips() {
    let (map, anchor) = fixture::<1>();
    let infinity = HORIZON_INFINITY;
    let cases = [
        (anchor - Duration::from_secs(1), 0),
        (anchor - Duration::from_nanos(1), 0),
        (anchor, 0),
        (at(anchor, 1), 1),
        (at(anchor, 2), 2),
        (at(anchor, infinity - 2), infinity - 2),
        (at(anchor, infinity - 1), infinity - 1),
        (at(anchor, infinity), infinity - 1),
        (at(anchor, infinity + 1), infinity - 1),
        (at(anchor, u64::MAX), infinity - 1),
    ];
    for (instant, expected) in cases {
        assert_eq!(map.encode_deadline(Some(instant)), expected);
        assert_eq!(map.encoded_time(instant), expected);
        assert!(expected < infinity);
    }
    for pair in cases.windows(2) {
        assert!(pair[0].0 <= pair[1].0);
        assert!(map.encoded_time(pair[0].0) <= map.encoded_time(pair[1].0));
    }
    assert_eq!(map.encode_deadline(None), infinity);
}

fn exercise_strict_boundaries<const H: u8>() {
    let (mut map, anchor) = fixture::<H>();
    map.insert_absent(1, 0, 11, Some(at(anchor, 10)));
    map.insert_absent(2, 0, 22, None);
    let (examined, due, retired) = map.sweep(at(anchor, 9));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));
    assert_eq!(map.next_expiry, Some(at(anchor, 10)));
    let (_, due, retired) = map.sweep(at(anchor, 10));
    assert_eq!(due, 1);
    assert_eq!(retired.len(), 1);
    assert_eq!((retired[0].key, retired[0].value), (1, 11));
    assert!(map.find(0, &1).is_none());
    assert!(map.find(0, &2).is_some());
    assert_eq!(map.next_expiry, None);
    let (examined, due, retired) = map.sweep(at(anchor, u64::MAX));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));
}

#[test]
fn strict_boundary_expires_at_equality_and_infinity_never_schedules_a_timer() {
    exercise_strict_boundaries::<1>();
    exercise_strict_boundaries::<2>();
    exercise_strict_boundaries::<3>();
    exercise_strict_boundaries::<4>();
}

fn exercise_clipped_native_authority<const H: u8>() {
    let (mut map, anchor) = fixture::<H>();
    let deadline = anchor - Duration::from_nanos(1);
    map.insert_absent(1, 0, 11, Some(deadline));
    let (_, due, retired) = map.sweep(anchor - Duration::from_nanos(2));
    assert_eq!(due, 1); // Equal zero encodings do not prove native expiry.
    assert!(retired.is_empty());
    assert_eq!(map.next_expiry, Some(deadline));
    let (_, _, retired) = map.sweep(deadline);
    assert_eq!(retired.len(), 1);

    let maximum = HORIZON_INFINITY;
    let far = at(anchor, maximum + 10);
    map.insert_absent(2, 0, 22, Some(far));
    let (_, due, retired) = map.sweep(at(anchor, maximum));
    assert_eq!(due, 1); // Saturation is also only permission to inspect.
    assert!(retired.is_empty());
    assert_eq!(map.next_expiry, Some(far));
    assert!(map.find(0, &2).is_some());
    let (_, _, retired) = map.sweep(far);
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].value, 22);
}

#[test]
fn pre_anchor_and_saturated_matches_consult_authoritative_native_deadlines() {
    exercise_clipped_native_authority::<1>();
    exercise_clipped_native_authority::<2>();
    exercise_clipped_native_authority::<3>();
    exercise_clipped_native_authority::<4>();
}

fn exercise_false_scan_charge<const H: u8>() {
    let (mut map, anchor) = fixture::<H>();
    for (key, deadline) in [(0, 10), (1, 20), (2, 30), (3, 40)] {
        map.insert_absent(key, 0, key, Some(at(anchor, deadline)));
    }
    let lazy = H == 2 || H == 4;
    let mut invalidations = 0;
    let mut false_scans = 0;

    map.renew(map.find(0, &0).unwrap(), Some(at(anchor, 50)));
    invalidations += 1;
    let (examined, due, retired) = map.sweep(at(anchor, 15));
    assert!(retired.is_empty());
    assert_eq!(due, usize::from(lazy));
    assert_eq!(examined, if lazy { 4 } else { 0 });
    false_scans += due;
    assert!(false_scans <= invalidations);
    assert_eq!(map.next_expiry, Some(at(anchor, 20)));
    let (examined, due, retired) = map.sweep(at(anchor, 16));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));

    drop(map.remove(map.find(0, &1).unwrap()));
    invalidations += 1;
    let (examined, due, retired) = map.sweep(at(anchor, 25));
    assert!(retired.is_empty());
    assert_eq!(due, usize::from(lazy));
    assert_eq!(examined, if lazy { 3 } else { 0 });
    false_scans += due;
    assert!(false_scans <= invalidations);
    assert_eq!(map.next_expiry, Some(at(anchor, 30)));
    let (examined, due, retired) = map.sweep(at(anchor, 26));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));

    // Lowering a future deadline must also lower the shard hint and cell gate.
    map.renew(map.find(0, &2).unwrap(), Some(at(anchor, 27)));
    assert_eq!(map.next_expiry, Some(at(anchor, 27)));
    let (_, _, retired) = map.sweep(at(anchor, 27));
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].key, 2);

    map.renew(map.find(0, &3).unwrap(), None);
    invalidations += 1;
    let (_, due, retired) = map.sweep(at(anchor, 45));
    assert!(retired.is_empty());
    assert_eq!(due, usize::from(lazy));
    false_scans += due;
    assert!(false_scans <= invalidations);
    assert_eq!(map.next_expiry, Some(at(anchor, 50)));

    map.replace(map.find(0, &0).unwrap(), 100, None);
    invalidations += 1;
    let (_, due, retired) = map.sweep(at(anchor, 60));
    assert!(retired.is_empty());
    assert_eq!(due, usize::from(lazy));
    false_scans += due;
    assert_eq!(false_scans, if lazy { invalidations } else { 0 });
    assert_eq!(map.next_expiry, None);
    let (examined, due, retired) = map.sweep(at(anchor, 61));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));
    map.validate();
}

#[test]
fn unclipped_false_scans_charge_distinct_invalidations_and_refresh_once() {
    exercise_false_scan_charge::<1>();
    exercise_false_scan_charge::<2>();
    exercise_false_scan_charge::<3>();
    exercise_false_scan_charge::<4>();
}

fn exercise_coalesced_mutations<const H: u8>() {
    let (mut map, anchor) = fixture::<H>();
    for (key, deadline) in [(0, 10), (1, 20), (2, 30), (3, 40)] {
        map.insert_absent(key, 0, key, Some(at(anchor, deadline)));
    }
    map.renew(map.find(0, &0).unwrap(), Some(at(anchor, 50)));
    drop(map.remove(map.find(0, &1).unwrap()));
    map.renew(map.find(0, &2).unwrap(), None);
    let (_, due, retired) = map.sweep(at(anchor, 35));
    assert!(retired.is_empty());
    assert_eq!(due, usize::from(H == 2 || H == 4));
    assert_eq!(map.next_expiry, Some(at(anchor, 40)));
    let (examined, due, retired) = map.sweep(at(anchor, 36));
    assert_eq!((examined, due, retired.len()), (0, 0, 0));
}

#[test]
fn multiple_invalidations_can_share_one_observation_repair() {
    exercise_coalesced_mutations::<1>();
    exercise_coalesced_mutations::<2>();
    exercise_coalesced_mutations::<3>();
    exercise_coalesced_mutations::<4>();
}
