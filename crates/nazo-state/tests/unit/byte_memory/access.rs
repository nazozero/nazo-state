use super::*;

#[test]
fn idle_and_decay_use_the_same_24_bit_clock() {
    let initial = ((0x00ff_ffff - 59) << 8) | 5;
    assert_eq!(summary_at(initial, 0x00ff_ffff, 1), (59, 5));
    assert_eq!(summary_at(initial, 0, 1), (60, 4));
    assert_eq!(summary_at(initial, 0, 2), (60, 5));
    assert_eq!(summary_at(initial, 0, 0), (60, 5));
    assert_eq!(summary_at(initial, 240, 1), (300, 0));
}

#[test]
fn saturated_lfu_resumes_counting_after_decay_even_with_a_stale_clock() {
    let settings = Settings::default();
    settings.set(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 1,
    });
    let now = live_seconds();
    let slot = AtomicU32::new((now << 8) | 254);
    settings.touch(&slot, false);
    settings.touch(&slot, false);
    assert_eq!(slot.load(Ordering::Relaxed) as u8, u8::MAX);

    // The caller's sample can still match the row after a long idle period.
    let aged = (now.wrapping_sub(180) << 8) | 255;
    slot.store(aged, Ordering::Relaxed);
    let _clock = ClockGuard::enter(aged >> 8);
    {
        let _peek = AccessNoTouch::enter();
        settings.touch(&slot, false);
        assert_eq!(slot.load(Ordering::Relaxed), aged);
    }
    settings.touch(&slot, false);
    let updated = slot.load(Ordering::Relaxed);
    assert_eq!(updated as u8, 253);
    assert_ne!(updated >> 8, aged >> 8);
}

#[test]
fn shrink_preserves_clean_buckets_but_reclaims_tombstones_and_slack() {
    let mut rows = HashTable::with_capacity(28);
    let mut access = Some(Box::new(Access::new(
        Default::default(),
        rows.num_buckets(),
    )));
    for key in 0..28u32 {
        let index = insert(&mut rows, &mut access, 0, key, |_| 0);
        access.as_ref().unwrap().set(index, key + 100);
    }
    let capacity = rows.capacity();
    let buckets = rows.num_buckets();
    shrink(&mut rows, &mut access, |_| {
        panic!("unchanged table must not be hashed")
    });
    rows.find_entry(0, |k| *k == 0).unwrap().remove();
    assert!(rows.capacity() < capacity);
    shrink(&mut rows, &mut access, |_| 0);
    assert_eq!(rows.num_buckets(), buckets);
    assert_eq!(rows.capacity(), capacity);
    for key in 1..15 {
        rows.find_entry(0, |k| *k == key).unwrap().remove();
    }
    shrink(&mut rows, &mut access, |_| 0);
    assert_eq!(rows.num_buckets(), buckets / 2);
    for key in 15..28 {
        let i = rows.find_entry(0, |k| *k == key).unwrap().bucket_index();
        assert_eq!(access.as_ref().unwrap().word(i), key + 100);
    }
}

#[test]
fn shrink_does_not_rebuild_minimum_table() {
    let mut rows = HashTable::with_capacity(1);
    let mut access = Some(Box::new(Access::new(
        Default::default(),
        rows.num_buckets(),
    )));
    insert(&mut rows, &mut access, 0, 1u64, |_| 0);
    shrink(&mut rows, &mut access, |_| panic!("minimum table"));
    rows.clear();
    shrink(&mut rows, &mut access, |_| 0);
    assert_eq!(rows.capacity(), 0);
}
