use super::*;
#[test]
fn inline_overwrite_preserves_metadata_and_defers_structural_changes() {
    let hash = RandomState::new();
    for cap in [20, 36, INLINE_CAPACITY] {
        for len in 0..=super::super::SHORT_KEY {
            let key = &[0xff; 16][..len];
            let h = hash.hash_bytes(key);
            let mut bank = Compact::default();
            bank.configure_access(Some(Default::default()));
            let len = cap - key.len();
            let old = vec![1; len];
            let new = vec![2; len];
            assert!(bank.admit(&hash, key, &old, true));
            bank.put(&hash, h, None, key, &old, None);
            let i = bank.find(h, key).unwrap();
            bank.set_no_evict(i, true);
            bank.set_access_word(i, 0);
            assert_eq!(
                bank.overwrite::<true>(h, key, &new, None, true),
                Ok((len, false))
            );
            let row = bank.physical_entry(i);
            assert!(row.no_evict);
            assert_eq!(row.value, new);
            assert_eq!(row.expires_at, None);
            assert_eq!(
                bank.overwrite::<true>(h, key, &vec![3; len + 64], None, true),
                Err(Some(i))
            );
            assert_eq!(bank.physical_entry(i).value, new);
            let at = Instant::now();
            bank.set_deadline(i, Some(at));
            assert_eq!(
                bank.overwrite::<true>(h, key, &old, None, true),
                Ok((len, true))
            );
            let row = bank.physical_entry(i);
            assert!(!row.no_evict);
            assert_eq!(row.expires_at, None);
            assert_eq!(row.value, old);
            bank.assert_accounting();
        }
    }
}

#[test]
fn small_first_insert_preserves_probe_metadata_and_growth() {
    let hash = RandomState::new();
    let at = Instant::now() + std::time::Duration::from_secs(60);
    for home in 0..4 {
        let key = (0..u64::MAX)
            .map(u64::to_be_bytes)
            .find(|k| hash.hash_bytes(k) & 3 == home)
            .unwrap();
        let h = hash.hash_bytes(&key);
        let mut t = Compact::default();
        t.configure_access(Some(Default::default()));
        let before = t.memory_usage().allocated_bytes;
        let delta = t.insert_resident(&hash, h, &key, b"v").unwrap();
        assert_eq!(t.memory_usage().allocated_bytes, before + delta);
        let i = t.find(h, &key).unwrap();
        assert!(i < 2);
        t.set_deadline(i, Some(at));
        assert_eq!(t.len(), 1);
        assert_eq!(t.deadline(h, &key), Some(Some(at)));
        if let Width::B24(bank) = &t.width {
            assert_eq!(bank.deadline_bucket, i);
        } else {
            unreachable!()
        }
        t.set_access_word(i, 0xabcdef05);
        t.set_no_evict(i, true);
        for j in 0..128u8 {
            let k = [j];
            t.put(&hash, hash.hash_bytes(&k), None, &k, b"x", None);
        }
        let i = t.find(h, &key).unwrap();
        assert_eq!(t.len(), 129);
        assert_eq!(t.access_word(i), 0xabcdef05);
        let row = t.physical_entry(i);
        assert!(row.no_evict);
        assert_eq!(row.value, b"v");
        assert_eq!(t.deadline(h, &key), Some(Some(at)));
        t.remove(i);
        assert!(t.find(h, &key).is_none());
        t.assert_accounting();
    }
}

#[test]
fn mixed_growth_preserves_owners_deadlines_and_access() {
    let hash = RandomState::new();
    let mut t = Compact::default();
    t.configure_access(Some(Default::default()));
    let at = Instant::now() + std::time::Duration::from_secs(120);
    let key = b"first";
    let h = hash.hash_bytes(key);
    assert!(t.admit(&hash, key, &[7; 100], true));
    t.put(&hash, h, None, key, &[7; 100], Some(at));
    let i = t.find(h, key).unwrap();
    t.set_access_word(i, 0xabcdef05);
    t.set_no_evict(i, true);
    for j in 0..512u64 {
        let k = j.to_be_bytes();
        t.put(&hash, hash.hash_bytes(&k), None, &k, b"ab", None);
    }
    assert!(matches!(t.width, Width::Mixed(_)));
    let i = t.find(h, key).unwrap();
    let row = t.physical_entry(i);
    assert_eq!(
        (row.value, row.expires_at, row.no_evict, row.access_word),
        (&[7; 100][..], Some(at), true, 0xabcdef05)
    );
    for j in 0..512u64 {
        let k = j.to_be_bytes();
        let h = hash.hash_bytes(&k);
        let i = t.find(h, &k).unwrap();
        assert_eq!(t.physical_entry(i).value, b"ab");
        t.put(&hash, h, Some(i), &k, &[1; 106], None);
        assert_eq!(t.physical_entry(i).value, &[1; 106]);
    }
}

#[test]
fn wide_key_tail_keeps_exact_boundaries_and_owners_across_exchange() {
    use std::time::Duration;

    #[cfg(target_pointer_width = "64")]
    assert_eq!(size_of::<Wide<Box<[u8; 122]>>>(), 16);
    #[cfg(target_pointer_width = "64")]
    assert_eq!(size_of::<Wide<Mixed>>(), 32);
    let now = Instant::now();
    let deadline = now + Duration::from_secs(3600);
    for key_len in 0..=16 {
        let key = &b"\0one\0twostring!!"[..key_len];
        let inline = 16 - key_len;
        let mut row = Item {
            body: Wide::<Box<[u8; 122]>>::new(key, &[19; 16][..inline]),
        };
        let mut time = Deadlines::default();
        row.assign(&mut time, Some(deadline));
        assert_eq!(row.body.key(), key);
        assert_eq!(row.body.value(), &[19; 16][..inline]);
        row.body.value_mut().fill(71);
        assert_eq!(row.body.key(), key);
        assert_eq!(row.body.value(), &[71; 16][..inline]);

        row.body.overwrite(&[31; 17][..inline + 1]);
        let owner = row.body.value().as_ptr();
        for _ in 0..8 {
            row.body.overwrite(&[41; 16][..inline]);
            row.body.overwrite(&[31; 17][..inline + 1]);
            assert_eq!(row.body.key(), key);
            assert_eq!(row.body.value().as_ptr(), owner);
            assert_eq!(row.expiry(&time), Some(deadline));
        }
        row.assign(&mut time, None);
        let previous = row.body.swap(key, &[83; 16][..inline]);
        assert_eq!(previous.as_ptr(), owner);
        assert_eq!(previous.as_slice(), &[31; 17][..inline + 1]);
        assert_eq!(row.body.key(), key);
        assert_eq!(row.body.into_value(), &[83; 16][..inline]);
    }
}

#[test]
fn short_lengths_and_all_deadline_encodings_are_independent() {
    assert_eq!(std::mem::size_of::<Item<Short<20>>>(), 24);
    assert_eq!(std::mem::size_of::<Item<Short<36>>>(), 40);
    assert_eq!(std::mem::size_of::<Item<Short<52>>>(), 56);
    for k in 0..=16 {
        let key = &b"0123456789abcdef"[..k];
        let mut row = Short::<52>::new(key, &[0x71; 52][..52 - k]);
        for id in [0, 1, Short::<52>::DEADLINE_LIMIT - 1, BY_KEY, PERMANENT] {
            row.set_stored_deadline(id);
            for protected in [false, true] {
                row.set_no_evict(protected);
                for size in [0, 1, 52 - k] {
                    row.overwrite(&[0xb4; 52][..size]);
                    assert_eq!(row.key(), key);
                    assert_eq!(row.value(), &[0xb4; 52][..size]);
                    assert_eq!(row.stored_deadline(), id);
                    assert_eq!(row.no_evict(), protected);
                }
            }
        }
    }
}

#[test]
fn high_free_deadline_slot_is_not_truncated_into_a_smaller_handle() {
    let now = Instant::now();
    let mut d = Deadlines::default();
    assert_eq!(d.claim(b"a", now, BY_KEY), 0);
    let mut high = d.claim(b"b", now, BY_KEY);
    assert_eq!(high, 1);
    d.assign(&mut high, b"b", None, BY_KEY);
    let mut escaped = d.claim(b"c", now, 1);
    assert_eq!(escaped, BY_KEY);
    assert_eq!(d.get(escaped, b"c"), Some(now));
    d.assign(&mut escaped, b"c", None, 1);
    assert_eq!(d.claim(b"d", now, BY_KEY), 1);
}

#[test]
fn sparse_sweep_checks_the_owner_before_removing_a_row() {
    let hash = RandomState::new();
    let mut compact = Compact::default();
    let now = Instant::now();
    let later = now + std::time::Duration::from_secs(60);
    for key in 0..256u32 {
        let key = key.to_le_bytes();
        compact.put(&hash, hash.hash_bytes(&key), None, &key, b"v", None);
    }
    let index = |compact: &Compact, key: u32| {
        let key = key.to_le_bytes();
        compact.find(hash.hash_bytes(&key), &key).unwrap()
    };
    let first = index(&compact, 1);
    let second = index(&compact, 2);
    compact.set_deadline(first, Some(now));
    compact.set_deadline(second, Some(later));
    // Force a stale hint as may occur after a grow or shrink.
    visit!(&mut compact.width, bank => bank.deadline_bucket = second);
    let mut next = None;
    compact.sweep(now, &mut |at| next = Some(at));
    assert_eq!(next, Some(later));
    let expired = 1u32.to_le_bytes();
    assert!(compact.find(hash.hash_bytes(&expired), &expired).is_none());
    let second = index(&compact, 2);
    assert_eq!(
        compact.entry(second, || now).unwrap().expires_at,
        Some(later)
    );
    let third = index(&compact, 3);
    compact.set_deadline(third, Some(now));
    assert_eq!(compact.sweep(now, &mut |at| assert_eq!(at, later)), 1);
    assert_eq!(compact.len(), 254);
}

#[test]
fn full_deadline_directory_uses_the_key_and_recycles_freed_indices() {
    let mut deadlines = Deadlines::default();
    let now = Instant::now();
    let mut first = deadlines.claim(b"first", now, 1);
    let mut second = deadlines.claim(b"second", now, 1);
    assert_eq!(first, 0);
    assert_eq!(second, BY_KEY);
    assert_eq!(deadlines.get(second, b"second"), Some(now));
    let next = now + std::time::Duration::from_secs(7);
    deadlines.assign(&mut second, b"second", Some(next), 1);
    assert_eq!(deadlines.get(second, b"second"), Some(next));
    deadlines.assign(&mut first, b"first", None, 1);
    assert_eq!(deadlines.claim(b"replacement", next, 1), 0);
    deadlines.assign(&mut second, b"second", None, 1);
    assert!(!deadlines.has_excess());
}
#[test]
fn compact_sweep_rebinds_exact_deadlines_and_preserves_keyed_escapes() {
    use std::time::Duration;

    let hash = RandomState::new();
    let mut compact = Compact::default();
    let now = Instant::now();
    let keys: Vec<_> = (0..1024u32).map(u32::to_be_bytes).collect();
    for (i, key) in keys.iter().enumerate() {
        let at = now + Duration::from_secs(i as u64 + 1);
        compact.put(&hash, hash.hash_bytes(key), None, key, b"v", Some(at));
    }
    for key in &keys[..1020] {
        assert!(
            compact
                .expire_if(hash.hash_bytes(key), key, None, |_| true)
                .is_ok()
        );
    }
    // Create the same escaped handle as when a bank's address space is exhausted.
    let key = &keys[1020];
    let at = now + Duration::from_secs(1021);
    let i = compact.find(hash.hash_bytes(key), key).unwrap();
    compact.set_deadline(i, None);
    visit!(&mut compact.width, bank => bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
    assert_eq!(compact.time.claim(key, at, 0), BY_KEY);

    #[cfg(feature = "persistence")]
    let check_snapshot_deadlines = |rows: &Compact| {
        let mut observed = Vec::new();
        rows.visit_deadlines(&mut |at| observed.push(at));
        observed.sort_unstable();
        let expected: Vec<_> = (1021..=1024)
            .map(|s| now + Duration::from_secs(s))
            .collect();
        assert_eq!(observed, expected);
    };
    #[cfg(feature = "persistence")]
    check_snapshot_deadlines(&compact);

    // Internal notification observes the completed transition. Even an
    // unwinding notification cannot leave partially rebound handles.
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        compact.sweep(now, &mut |_| panic!("interrupt notification"));
    }));
    assert!(unwind.is_err());
    let mut earliest = None;
    compact.sweep(now, &mut |at| earliest = Some(at));
    assert_eq!(earliest, Some(at));
    #[cfg(feature = "persistence")]
    check_snapshot_deadlines(&compact);
    assert_eq!(compact.time.slots.len(), 3);
    assert!(compact.time.slots.capacity() < WARM_DEADLINES);
    for (i, key) in keys.iter().enumerate() {
        let (_, entry) = compact.locate(hash.hash_bytes(key), key, || now).unwrap();
        let entry = entry.unwrap();
        assert_eq!(entry.value, b"v");
        assert_eq!(
            entry.expires_at,
            (i >= 1020).then(|| now + Duration::from_secs(i as u64 + 1))
        );
    }
    compact.sweep(now + Duration::from_secs(1023), &mut |_| {});
    assert_eq!(compact.time.live, 1);
    assert!(!compact.time.has_excess());
    assert_eq!(
        compact
            .take_key::<true>(hash.hash_bytes(&keys[1023]), &keys[1023])
            .map(|r| r.0),
        Some(Some(b"v".to_vec()))
    );
    assert_eq!(compact.time.live, 0);
    assert!(compact.time.slots.is_empty());
    assert_eq!(compact.time.claim(b"again", at, 1), 0);
}

#[test]
fn exchange_releases_only_the_owned_deadline_key_and_filters_expired_values() {
    let hash = RandomState::new();
    let key = b"owner";
    let h = hash.hash_bytes(key);
    for overflow in [false, true] {
        for live in [false, true] {
            let mut compact = Compact::default();
            let at = Instant::now() + std::time::Duration::from_secs(if live { 60 } else { 0 });
            compact.put(&hash, h, None, key, b"old", (!overflow).then_some(at));
            if overflow {
                assert_eq!(compact.time.claim(key, at, 0), BY_KEY);
                let i = compact.find(h, key).unwrap();
                visit!(&mut compact.width,bank=>bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
            }
            let before = compact.memory_usage();
            let mut released = None;
            let old = compact.exchange_resident::<true>(h, key, b"new", |a, b| {
                assert_eq!(a.payload, b.payload);
                released = Some(a.allocated - b.allocated);
            });
            assert_eq!(old, Some(live.then(|| b"old".to_vec())));
            let after = compact.memory_usage();
            assert_eq!(released, overflow.then_some(key.len()));
            assert_eq!(
                before.allocated_bytes - after.allocated_bytes,
                released.unwrap_or_default()
            );
            let row = compact
                .entry(compact.find(h, key).unwrap(), Instant::now)
                .unwrap();
            assert_eq!(row.value, b"new");
            assert!(row.expires_at.is_none());
            compact.assert_accounting();
        }
    }
}

#[test]
fn sparse_keyed_overflow_returns_its_high_water_storage() {
    let mut compact = Compact::default();
    let hash = RandomState::new();
    let now = Instant::now();
    let later = now + std::time::Duration::from_secs(60);
    let keys: Vec<_> = (0..1024u32).map(u32::to_be_bytes).collect();
    for k in &keys {
        compact.put(&hash, hash.hash_bytes(k), None, k, b"v", None);
        assert_eq!(compact.time.claim(k, later, 0), BY_KEY);
        let i = compact.find(hash.hash_bytes(k), k).unwrap();
        visit!(&mut compact.width, bank => bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
    }
    for k in &keys[1..] {
        let i = compact.find(hash.hash_bytes(k), k).unwrap();
        compact.set_deadline(i, None);
    }
    assert!(compact.reclaim_idle());
    compact.sweep(now, &mut |_| {});
    assert_eq!(compact.time.get(BY_KEY, &keys[0]), Some(later));
    assert!(
        compact
            .time
            .excess
            .as_ref()
            .is_none_or(|x| x.rows.capacity() <= WARM_DEADLINES)
    );
}

#[test]
fn equal_width_overwrites_preserve_the_key_and_update_each_part_independently() {
    let hash = RandomState::new();
    let key = b"\0shared\xff";
    let h = hash.hash_bytes(key);
    for len in 0..=98 {
        let mut bank = Compact::default();
        let mut value = vec![0; len];
        assert!(bank.admit(&hash, key, &value, true));
        bank.put(&hash, h, None, key, &value, None);
        let index = bank.find(h, key).unwrap();
        bank.set_no_evict(index, true);
        for change in [0..0, 0..len.min(1), len.saturating_sub(1)..len, 0..len] {
            value[change].fill(0xff);
            assert_eq!(
                bank.overwrite::<true>(h, key, &value, None, true),
                Ok((len, false))
            );
            assert_eq!(bank.find(h, key), Some(index));
            let entry = bank.physical_entry(index);
            assert_eq!(entry.value, value);
            assert!(entry.no_evict);
        }
        bank.assert_accounting();
    }
}

#[test]
fn overwrite_detects_a_single_change_after_an_identical_prefix() {
    for len in [7, 8, 9, 63, 64, 65, 96] {
        let mut dest = vec![0; len];
        let mut expected = dest.clone();
        for offset in 0..len {
            expected[offset] = 1;
            overwrite_payload(&mut dest, &expected);
            assert_eq!(dest, expected);
        }
    }
}
