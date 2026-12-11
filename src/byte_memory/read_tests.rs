use super::{AccessConfig, AccessMode, ByteStore, HashBytes, MAX_READ_KEYS, table::Bucket};
use std::time::{Duration, Instant};

#[test]
fn live_deadline_before_missing_keeps_a_shared_snapshot() {
    let store = ByteStore::new(1);
    let until = Instant::now() + Duration::from_secs(3600);
    store.put(b"live", b"value", Some(until)).unwrap();
    store.set(b"empty", b"");

    for count in [2, 3, 9, MAX_READ_KEYS + 1] {
        let mut keys = vec![b"missing".as_slice(); count];
        keys[0] = b"live";
        if count > 2 {
            keys[count - 1] = b"empty";
        }
        let mut calls = 0;
        store
            .read_many_all(&keys, |values| {
                calls += 1;
                assert_eq!(values[0], Some(b"value".as_slice()));
                for (key, value) in keys.iter().zip(values).skip(1) {
                    assert_eq!(*value, (*key == b"empty").then_some(b"".as_slice()));
                }
                // A live dated key must not turn a later missing key into a
                // reason to retry the entire snapshot with exclusive guards.
                assert!(store.shards[0].table.try_read().is_some());
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(store.memory_usage().keys, 2);
        assert_eq!(store.expiration(b"live"), Some(Some(until)));
    }
}

#[test]
fn empty_values_and_expired_reads_preserve_all_physical_layouts() {
    for layout in 0..3 {
        for access in [AccessMode::Disabled, AccessMode::Lfu] {
            let store = ByteStore::new(1);
            let key = if layout == 2 {
                b"long-key-exceeding-sixteen-bytes".as_slice()
            } else {
                b"short".as_slice()
            };
            if layout == 1 {
                // An existing heap row can be overwritten with an empty value
                // without introducing a compact bank in this public sequence.
                store.set(key, &[7; 512]);
            }
            store.set(key, b"");
            store
                .configure_access(AccessConfig {
                    mode: access,
                    ..Default::default()
                })
                .unwrap();
            let hash = store.hash.hash_bytes(key);
            {
                let table = store.shards[0].table.read();
                assert!(matches!(
                    (layout, table.find(hash, key)),
                    (0, Some(Bucket::Short(_)))
                        | (1, Some(Bucket::Heap(_)))
                        | (2, Some(Bucket::Long(_)))
                ));
            }
            let until = Instant::now() + Duration::from_secs(3600);
            store.put(key, b"", Some(until)).unwrap();
            let prepared = store.prepare_read(key);
            let mut calls = 0;
            prepared.read(|value| {
                calls += 1;
                assert_eq!(value, Some(b"".as_slice()));
                assert!(store.shards[0].table.try_read().is_some());
            });
            assert_eq!(calls, 1);
            assert_eq!(store.memory_usage().keys, 1);

            store
                .put(key, b"", Some(Instant::now() - Duration::from_secs(1)))
                .unwrap();
            assert_eq!(store.memory_usage().keys, 1);
            prepared.read(|value| {
                calls += 1;
                assert_eq!(value, None);
            });
            assert_eq!(calls, 2);
            assert_eq!(store.memory_usage().keys, 0);

            // Repeated misses retain the stale shard deadline hint, but have
            // no physical row left to reclaim or exclusive guard to acquire.
            let usage = store.memory_usage();
            for _ in 0..3 {
                prepared.read(|value| {
                    calls += 1;
                    assert_eq!(value, None);
                    assert!(store.shards[0].table.try_read().is_some());
                });
            }
            assert_eq!(calls, 5);
            assert_eq!(store.memory_usage(), usage);
        }
    }
}

#[test]
fn mixed_compact_and_heap_reads_reclaim_only_the_observed_key() {
    let store = ByteStore::new(1);
    let past = Some(Instant::now() - Duration::from_secs(1));
    store.put(b"compact", b"", past).unwrap();
    store.put(b"heap", &[9; 512], past).unwrap();
    store.set(b"live", b"kept");
    assert_eq!(store.memory_usage().keys, 3);

    let mut calls = 0;
    store.read(b"missing", |value| {
        calls += 1;
        assert_eq!(value, None);
        assert!(store.shards[0].table.try_read().is_some());
    });
    assert_eq!(store.memory_usage().keys, 3);
    store.read(b"compact", |value| {
        calls += 1;
        assert_eq!(value, None);
    });
    assert_eq!(store.memory_usage().keys, 2);
    store
        .read_many_all(&[b"live", b"heap", b"heap", b"missing"], |values| {
            calls += 1;
            assert_eq!(values, [Some(b"kept".as_slice()), None, None, None]);
        })
        .unwrap();
    assert_eq!(calls, 3);
    assert_eq!(store.memory_usage().keys, 1);
    assert_eq!(
        store.get_owned(b"live").as_deref(),
        Some(b"kept".as_slice())
    );
}
