use super::*;
use crate::ByteStore;
use std::time::Duration;

fn set_lfu(db: &ByteStore) {
    db.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 1,
    })
    .unwrap();
}

fn set_lru(db: &ByteStore) {
    db.configure_access(AccessConfig {
        mode: AccessMode::Lru,
        lfu_log_factor: 10,
        lfu_decay_minutes: 1,
    })
    .unwrap();
}

#[test]
fn wide_access_follows_the_key_through_growth_shrink_and_reenable() {
    let db = ByteStore::new(1);
    set_lfu(&db);
    let key = &0u128.to_be_bytes();
    db.put(key, &[7; 64], None).unwrap();
    for _ in 0..8 {
        db.read(key, |v| assert!(v.is_some()));
    }
    let freq = db.key_memory(key).unwrap().frequency;
    for i in 1u128..2048 {
        db.put(&i.to_be_bytes(), &[9; 64], None).unwrap();
    }
    assert_eq!(db.key_memory(key).unwrap().frequency, freq);
    for i in 1u128..2048 {
        assert!(db.delete(&i.to_be_bytes()).unwrap());
    }
    db.shrink_to_fit();
    assert_eq!(db.key_memory(key).unwrap().frequency, freq);
    db.configure_access(AccessConfig::default()).unwrap();
    set_lfu(&db);
    assert_eq!(db.key_memory(key).unwrap().frequency, 5);
}

#[test]
fn stale_scope_cannot_rewind_a_newer_access_word() {
    let settings = Settings::default();
    let now = live_seconds();
    let stale = now.wrapping_sub(1) & 0x00ff_ffff;
    let _scope = ClockGuard::enter(stale);
    let old = (now << 8) | 6;
    assert_ne!(AccessConfig::modified_word(old) >> 8, stale);
    for mode in [AccessMode::Lru, AccessMode::Lrm, AccessMode::Lfu] {
        settings.set(AccessConfig {
            mode,
            lfu_log_factor: 0,
            lfu_decay_minutes: 1,
        });
        let slot = AtomicU32::new(old);
        settings.touch(&slot, mode == AccessMode::Lrm);
        let word = slot.load(Ordering::Relaxed);
        assert_ne!(word >> 8, stale);
        assert_eq!(word as u8, if mode == AccessMode::Lfu { 7 } else { 6 });
    }
}

#[test]
fn clock_guard_restores_on_nested_drop_and_panic() {
    assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
    {
        let _outer = AccessConfig::enter_clock(123);
        assert_eq!(seconds(), 123);
        let panicked = std::panic::catch_unwind(|| {
            let _inner = AccessConfig::enter_clock(456);
            assert_eq!(seconds(), 456);
            panic!("unwind");
        });
        assert!(panicked.is_err());
        assert_eq!(seconds(), 123);
    }
    assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
}

#[test]
fn in_place_overwrite_preserves_lfu_on_live_and_resets_on_expired() {
    let db = ByteStore::new(4);
    set_lfu(&db);
    // Test short (compact), heap (> compact), and long key (> SHORT_KEY)
    let long_key = vec![b'k'; 200];
    let cases: &[(&[u8], Vec<u8>, Vec<u8>)] = &[
        (b"short", vec![b'a'; 32], vec![b'b'; 32]),
        (b"short_resize", vec![b'a'; 16], vec![b'b'; 48]),
        (b"short_to_heap", vec![b'a'; 16], vec![b'b'; 4096]),
        (b"heap", vec![b'c'; 4096], vec![b'd'; 4096]),
        (b"heap_resize", vec![b'c'; 4096], vec![b'd'; 2048]),
        (&long_key, vec![b'e'; 64], vec![b'f'; 64]),
    ];
    for (key, v1, v2) in cases {
        db.put(key, v1, None).unwrap();
        // Bump LFU frequency well above initial 5 (factor = 0 => every read increments)
        for _ in 0..8 {
            assert!(db.read(key, |v| v == Some(v1.as_slice())));
        }
        let before = db.key_memory(key).unwrap();
        assert!(
            before.frequency >= 12,
            "key={key:?} freq={}",
            before.frequency
        );

        // Live overwrite must observe LFU (incrementing frequency unless NO_TOUCH)
        // and never reset frequency back to 5.
        db.put(key, v2, None).unwrap();
        let after = db.key_memory(key).unwrap();
        assert_eq!(
            after.frequency,
            before.frequency.saturating_add(1),
            "live overwrite must observe LFU freq for {key:?}"
        );
        {
            let _nt = AccessNoTouch::enter();
            db.put(key, v2, None).unwrap();
        }
        let after_nt = db.key_memory(key).unwrap();
        assert_eq!(
            after_nt.frequency, after.frequency,
            "NO_TOUCH live overwrite must preserve LFU freq for {key:?}"
        );
        assert!(db.read(key, |v| v == Some(v2.as_slice())));
    }

    // Expired key overwrite must reset LFU frequency back to 5 (across short, heap, long)
    let past = Instant::now() - Duration::from_secs(1);
    for (key, v1, v2) in [
        (b"exp_short".as_slice(), vec![b'a'; 32], vec![b'b'; 32]),
        (b"exp_heap".as_slice(), vec![b'c'; 4096], vec![b'd'; 4096]),
        (&long_key[..], vec![b'e'; 64], vec![b'f'; 64]),
    ] {
        db.put(key, &v1, Some(Instant::now() + Duration::from_secs(60)))
            .unwrap();
        for _ in 0..8 {
            assert!(db.read(key, |v| v.is_some()));
        }
        let boosted = db.key_memory(key).unwrap().frequency;
        assert!(boosted >= 12);
        // Force expiry via update_expiration
        let _ = db.try_update_expiration(key, |_| Ok::<_, ()>((Some(past), ())));
        db.put(key, &v2, None).unwrap();
        let reset = db.key_memory(key).unwrap();
        assert_eq!(
            reset.frequency, 5,
            "expired overwrite must reset LFU freq to 5 for {key:?}"
        );
    }
}

#[test]
fn no_touch_and_cached_clock_respect_introspection_and_policy_switch() {
    let db = ByteStore::new(4);
    set_lru(&db);
    // Simulate a key written 10 seconds in the past using scoped clock
    let live_now = AccessConfig::sample_clock();
    let ten_ago = live_now.wrapping_sub(10) & 0x00ff_ffff;
    {
        let _g = AccessConfig::enter_clock(ten_ago);
        db.put(b"k1", b"val1", None).unwrap();
        db.put(b"k2", &[b'h'; 4096], None).unwrap();
        // Even while cached clock is active, key_memory uses live_seconds()
        let km = db.key_memory(b"k1").unwrap();
        assert!(km.idle_seconds >= 10 && km.idle_seconds <= 12);
    }

    // NO_TOUCH suppresses read observation (both global enter and client scope)
    {
        let _nt = AccessNoTouch::enter();
        assert!(db.read(b"k1", |v| v == Some(b"val1".as_slice())));
    }
    assert!(db.key_memory(b"k1").unwrap().idle_seconds >= 10);
    {
        let _cnt = AccessNoTouch::client(true);
        assert!(db.read(b"k2", |v| v.is_some()));
    }
    assert!(db.key_memory(b"k2").unwrap().idle_seconds >= 10);

    // Normal read updates LRU timestamp to live_now
    assert!(db.read(b"k1", |v| v == Some(b"val1".as_slice())));
    assert!(db.key_memory(b"k1").unwrap().idle_seconds <= 1);

    // Live in-place overwrite updates LRU timestamp even with cached live clock
    {
        let _g = AccessConfig::enter_live_clock();
        db.put(b"k2", &[b'z'; 4096], None).unwrap();
    }
    assert!(db.key_memory(b"k2").unwrap().idle_seconds <= 1);

    // Dynamic policy switch to LRM: read does NOT update timestamp, write DOES
    db.configure_access(AccessConfig {
        mode: AccessMode::Lrm,
        lfu_log_factor: 10,
        lfu_decay_minutes: 1,
    })
    .unwrap();
    {
        let _g = AccessConfig::enter_clock(ten_ago);
        db.put(b"lrm", b"old", None).unwrap();
    }
    assert!(db.read(b"lrm", |v| v == Some(b"old".as_slice())));
    assert!(db.key_memory(b"lrm").unwrap().idle_seconds >= 10);
    db.put(b"lrm", b"new", None).unwrap();
    assert!(db.key_memory(b"lrm").unwrap().idle_seconds <= 1);

    // Dynamic switch to Disabled and back to LRU
    db.configure_access(AccessConfig::default()).unwrap();
    assert_eq!(db.key_memory(b"lrm").unwrap().idle_seconds, 0);
    set_lru(&db);
    assert!(db.key_memory(b"lrm").unwrap().idle_seconds <= 1);

    // DELETE & re-insert via update_borrowed (SET NX pattern) initializes fresh access word
    assert!(db.delete(b"k1").unwrap());
    assert!(db.key_memory(b"k1").is_none());
    db.update_borrowed(b"k1", |_| (crate::Change::set(b"nxval".as_slice()), ()))
        .unwrap();
    let km_nx = db.key_memory(b"k1").unwrap();
    assert_eq!(km_nx.frequency, 5);
    assert!(km_nx.idle_seconds <= 1);
}

#[test]
fn read_many_all_touches_all_keys_with_single_clock() {
    let db = ByteStore::new(4);
    set_lru(&db);
    let live_now = AccessConfig::sample_clock();
    let ten_ago = live_now.wrapping_sub(10) & 0x00ff_ffff;
    {
        let _g = AccessConfig::enter_clock(ten_ago);
        db.put(b"m1", b"v1", None).unwrap();
        db.put(b"m2", b"v2", None).unwrap();
        db.put(b"m3", b"v3", None).unwrap();
        db.put(b"m4", b"v4", None).unwrap();
    }
    let keys: [&[u8]; 4] = [b"m1", b"m2", b"m3", b"m4"];
    let hits = db
        .read_many_all(&keys, |rows| rows.iter().filter(|r| r.is_some()).count())
        .unwrap();
    assert_eq!(hits, 4);
    for k in keys {
        assert!(db.key_memory(k).unwrap().idle_seconds <= 1);
    }
    // Standalone read_many_all must leave thread clock uncached
    assert_eq!(CACHED_SECOND.get(), UNCACHED_SECOND);
}
