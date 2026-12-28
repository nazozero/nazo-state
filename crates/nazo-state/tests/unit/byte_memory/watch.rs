use super::*;

#[test]
fn expired_observer_registration_releases_unused_tracking() {
    let mut watches = Watches::default();
    let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
    watches.observe(&observer);
    assert!(watches.0.is_some());
    drop(observer);
    watches.touch(b"key");
    assert!(watches.0.is_none());
}

#[test]
fn observer_retirement_preserves_live_watches() {
    let mut watches = Watches::default();
    let token = watches.register(b"watched", None).unwrap();
    let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
    watches.observe(&observer);
    drop(observer);
    watches.touch(b"other");
    assert!(token.unchanged_at(Instant::now()));
    watches.touch(b"watched");
    assert!(!token.unchanged_at(Instant::now()));
    assert!(watches.0.is_none());
}

#[test]
#[cfg(feature = "search")]
fn observer_retirement_preserves_the_search_epoch() {
    let mut watches = Watches::default();
    let epochs = Arc::from([AtomicU64::new(0)]);
    watches.track_index(&epochs, 0);
    let epoch = watches.index_epoch();
    let observer: Arc<KeyObserver> = Arc::new(|_, _| {});
    watches.observe(&observer);
    drop(observer);
    watches.touch(b"indexed");
    assert!(watches.0.is_some());
    assert_ne!(watches.index_epoch(), epoch);
}

#[test]
fn readiness_pulse_observes_late_attachment_and_is_one_shot() {
    use std::sync::atomic::AtomicUsize;
    let db = ByteStore::new(1);
    let n = Arc::new(AtomicUsize::new(0));
    let counter = n.clone();
    let pulse: Arc<Wake> = Arc::new(move || {
        counter.fetch_add(1, Ordering::Relaxed);
    });
    let [first] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
    db.set(b"k", b"published");
    first.wake_on_change(&pulse);
    assert_eq!(n.load(Ordering::Relaxed), 1);
    let [second] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
    second.wake_on_change(&pulse);
    drop(first);
    db.set(b"other", b"unrelated");
    assert_eq!(n.load(Ordering::Relaxed), 1);
    db.set(b"k", b"next");
    db.set(b"k", b"no longer watched");
    assert_eq!(n.load(Ordering::Relaxed), 2);
}

#[test]
fn independent_readiness_listeners_share_a_generation() {
    let db = ByteStore::new(1);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let first_calls = calls.clone();
    let first: Arc<Wake> = Arc::new(move || {
        first_calls.fetch_add(1, Ordering::Relaxed);
    });
    let second_calls = calls.clone();
    let second: Arc<Wake> = Arc::new(move || {
        second_calls.fetch_add(10, Ordering::Relaxed);
    });
    let watches = db.watch_keys(&[b"readiness"]).unwrap();
    watches[0].wake_on_change(&first);
    watches[0].wake_on_change(&first);
    watches[0].wake_on_change(&second);
    db.set(b"readiness", b"value");
    assert_eq!(calls.load(Ordering::Relaxed), 11);
    db.set(b"readiness", b"next value");
    assert_eq!(calls.load(Ordering::Relaxed), 11);
}

#[test]
fn watches_drop_keys_without_writes_and_do_not_confuse_generations() {
    let db = ByteStore::new(1);
    for i in 0..2048u32 {
        drop(db.watch_keys(&[&i.to_le_bytes()]).unwrap());
    }
    let [first] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
    let [second] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
    db.set(b"k", b"new");
    let [third] = db.watch_keys(&[b"k"]).unwrap().try_into().unwrap();
    assert!(!KeyWatch::unchanged_at(&first, Instant::now()));
    assert!(!KeyWatch::unchanged_at(&second, Instant::now()));
    drop((first, second));
    assert!(KeyWatch::unchanged_at(&third, Instant::now()));
    db.set(b"k", b"new");
    assert!(!KeyWatch::unchanged_at(&third, Instant::now()));
}

#[test]
fn expiry_does_not_require_sweeping_the_original_row() {
    let db = ByteStore::new(1);
    let deadline = Instant::now() + std::time::Duration::from_secs(60);
    db.put(b"expiry", b"value", Some(deadline)).unwrap();
    let [watch] = db.watch_keys(&[b"expiry"]).unwrap().try_into().unwrap();
    assert!(KeyWatch::unchanged_at(&watch, Instant::now()));
    assert!(!KeyWatch::unchanged_at(&watch, deadline));
    assert_eq!(db.resident_len(), 1);
}
