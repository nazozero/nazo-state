//! Observable contracts shared by the original and guard-held singleton route.
use super::*;
use crate::native::{HashExpireCondition, Native, NativeBackend};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::Duration,
};

fn exact_usage(store: &ByteStore, base: usize) {
    let mut allocated = base;
    let mut payload = 0;
    let mut keys = 0;
    for shard in &store.shards {
        let usage = shard.table.read().memory_usage();
        allocated += usage.allocated_bytes;
        payload += usage.payload_bytes;
        keys += usage.keys;
    }
    let current = store.memory_usage();
    assert_eq!(current.allocated_bytes, allocated);
    assert_eq!(current.payload_bytes, payload);
    assert_eq!(current.keys, keys);
    assert!(current.peak_bytes >= current.allocated_bytes);
}

fn physical(store: &ByteStore, key: &[u8]) -> (Vec<u8>, Option<Instant>, bool, u32) {
    let (hash, shard) = store.write_route(key);
    let table = store.shards[shard].table.read();
    let row = table.physical_entry(table.find(hash, key).unwrap());
    (
        row.value.to_vec(),
        row.expires_at,
        row.no_evict,
        row.access.map_or(row.access_word, |access| access.word()),
    )
}

#[test]
fn singleton_replacement_preserves_physical_metadata_and_global_usage() {
    for key in [b"short".as_slice(), b"long:singleton:replacement:metadata"] {
        for initial in [0, 32, 4096] {
            for native_api in [false, true] {
                let store = ByteStore::new(2);
                let base = store.memory_usage().allocated_bytes;
                let native = Native::new(&store);
                let deadline = Instant::now() + Duration::from_secs(3600);
                store
                    .put(key, &vec![b'x'; initial], Some(deadline))
                    .unwrap();
                native.set_no_evict(key, true).unwrap();
                for width in [32, 4096, 0, 17] {
                    let value = vec![b'y'; width];
                    if native_api {
                        native.set(key, &value).unwrap();
                    } else {
                        store.replace_many_slice(&[(key, &value)]).unwrap();
                    }
                    let row = physical(&store, key);
                    assert_eq!(row.0, value);
                    assert_eq!((row.1, row.2), (None, true));
                    exact_usage(&store, base);
                }
                store
                    .expire(key, Some(Instant::now() - Duration::from_secs(1)))
                    .unwrap();
                if native_api {
                    native.set(key, b"new").unwrap();
                } else {
                    store.replace_many_slice(&[(key, b"new")]).unwrap();
                }
                let row = physical(&store, key);
                assert_eq!(row.0, b"new");
                assert_eq!((row.1, row.2), (None, false));
                exact_usage(&store, base);
                native.set(key, b"\xffe\0ordinary string").unwrap();
                assert_eq!(
                    native.get(key).unwrap(),
                    Some(b"\xffe\0ordinary string".to_vec())
                );
                assert_eq!(native.key_type(key).unwrap(), "string");
                exact_usage(&store, base);
            }
        }
    }
}

#[test]
fn singleton_replacement_retains_access_watch_observer_and_index_epochs() {
    let store = ByteStore::new(1);
    store
        .configure_access(AccessConfig {
            mode: AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 0,
        })
        .unwrap();
    let native = Native::new(&store);
    native.set(b"key", b"before").unwrap();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = events.clone();
    let observer: Arc<crate::KeyObserver> = Arc::new(move |key, kind| {
        recorded.lock().unwrap().push((key.to_vec(), kind));
    });
    store.observe_keys(&observer);
    {
        let mut table = store.shards[0].table.write();
        table.watches.track_index();
    }
    let initial_epoch = store.shards[0].table.read().watches.index_epoch();
    for value in [b"after!", b"after!"] {
        let watches = store.watch_keys(&[b"key"]).unwrap();
        let before = physical(&store, b"key").3;
        native.set(b"key", value).unwrap();
        assert_eq!(physical(&store, b"key").3 as u8, before as u8 + 1);
        assert!(!watches[0].unchanged_at(Instant::now()));
    }
    let before = physical(&store, b"key").3;
    {
        let _quiet = AccessNoTouch::enter();
        native.set(b"key", b"quiet!").unwrap();
    }
    assert_eq!(physical(&store, b"key").3, before);
    assert_eq!(
        store.shards[0].table.read().watches.index_epoch(),
        initial_epoch + 3
    );
    assert_eq!(
        *events.lock().unwrap(),
        vec![(b"key".to_vec(), crate::KeyPublication::Write); 3]
    );
}

#[test]
fn singleton_publication_unwind_precedes_value_change_for_active_listeners() {
    for (key, width) in [
        (b"short".as_slice(), 32),
        (b"heap".as_slice(), 4096),
        (b"long:singleton:unwind:value".as_slice(), 257),
    ] {
        for listener in 0..3 {
            let store = ByteStore::new(1);
            let base = store.memory_usage().allocated_bytes;
            let old = vec![b'x'; width];
            let next = vec![b'y'; width + 193];
            let deadline = Instant::now() + Duration::from_secs(3600);
            store.put(key, &old, Some(deadline)).unwrap();
            Native::new(&store).set_no_evict(key, true).unwrap();
            let calls = Arc::new(AtomicUsize::new(0));
            let seen = calls.clone();
            let pulse: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                seen.fetch_add(1, Ordering::Relaxed);
                panic!("singleton publication fault");
            });
            let mut observer: Option<Arc<crate::KeyObserver>> = None;
            let mut signal = None;
            let mut watches = Vec::new();
            match listener {
                0 => {
                    let pulse = pulse.clone();
                    observer = Some(Arc::new(move |_, _| pulse()));
                    store.observe_keys(observer.as_ref().unwrap());
                }
                1 => {
                    signal = Some(store.change_signal(Arc::from(key)));
                    signal.as_ref().unwrap().attach(pulse.clone());
                }
                _ => {
                    watches = store.watch_keys(&[key]).unwrap();
                    watches[0].wake_on_change(&pulse);
                }
            }
            let before = store.memory_usage();
            let failed = catch_unwind(AssertUnwindSafe(|| {
                Native::new(&store).set(key, &next).unwrap()
            }));
            assert!(failed.is_err());
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert!(store.shards[0].table.try_read().is_some());
            let row = physical(&store, key);
            assert_eq!(row.0, old);
            assert_eq!((row.1, row.2), (Some(deadline), true));
            assert_eq!(store.memory_usage(), before);
            exact_usage(&store, base);
            drop(observer);
            drop(signal);
            drop(watches);
            drop(pulse);
            Native::new(&store).set(key, &next).unwrap();
            assert_eq!(physical(&store, key).0, next);
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            exact_usage(&store, base);
        }
    }
}

#[test]
fn singleton_timed_input_and_plain_replacement_keep_real_alarm_retirement() {
    for native_api in [false, true] {
        let source = ByteStore::new(1);
        let template = Native::new(&source);
        template.hset(b"template", b"field", b"value").unwrap();
        template
            .hfield_expire(
                b"template",
                &[b"field"],
                Some(source.native_time_millis() + 3_600_000),
                HashExpireCondition::Always,
            )
            .unwrap();
        let timed = source.get_owned(b"template").unwrap();
        let store = ByteStore::new(1);
        let native = Native::new(&store);
        store.replace_many_slice(&[(b"key", &timed)]).unwrap();
        // The first real sweep installs a future alarm and its ChangeSignal.
        // These return visit counts; no sleeps or fake scheduler state are used.
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
        if native_api {
            native.set(b"key", b"plain").unwrap();
        } else {
            store.replace_many_slice(&[(b"key", b"plain")]).unwrap();
        }
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
        assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
        assert_eq!(native.get(b"key").unwrap(), Some(b"plain".to_vec()));
    }
}
