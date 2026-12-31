use super::*;
use crate::{ByteStore, Change, MemoryIntrospection};

#[test]
fn peak_samples_usage_without_charging_unseen_spikes() {
    let db = ByteStore::new(4);
    let initial = db.memory_usage();
    db.set(b"k", &[9; 8192]);
    let transient = db.memory_allocated().unwrap();
    drop(db.take(b"k"));
    let now = db.memory_usage();
    assert_eq!(now.peak_bytes, initial.peak_bytes.max(now.allocated_bytes));
    assert!(now.peak_bytes < transient);
    db.set(b"k", &[8; 4096]);
    let observed = db.memory_usage();
    drop(db.take(b"k"));
    assert_eq!(db.memory_usage().peak_bytes, observed.allocated_bytes);
}

#[test]
fn writers_spill_during_observation_and_never_wrap_stamps() {
    let db = ByteStore::new(1);
    let a = &db.shards[0].table.totals;
    db.set(b"k", &[0; 64]);
    let stamp = a.stamp.load(Ordering::Relaxed);
    db.totals.collecting.store(1, Ordering::SeqCst);
    assert_eq!(db.take(b"k").unwrap(), [0; 64]);
    assert_eq!(db.memory_usage().payload_bytes, 0);
    assert_eq!(a.stamp.load(Ordering::Relaxed), stamp);
    db.totals.collecting.store(0, Ordering::SeqCst);
    a.stamp.store(usize::MAX - 3, Ordering::Relaxed);
    for n in [4096, 64, 8192, 2] {
        db.set(b"k", &vec![0; n]);
        let view = db.memory_usage();
        assert_eq!((view.keys, view.payload_bytes), (1, n + 1));
        assert_eq!(a.stamp.load(Ordering::Relaxed), usize::MAX - 1);
    }
    drop(db.take(b"k"));
    assert_eq!(db.memory_usage().keys, 0);
}

#[test]
fn payload_counts_both_directions_and_allows_queries_inside_a_writer() {
    let db = ByteStore::new(2);
    db.set(b"k", &[1; 64]);
    db.update_borrowed(b"k", |_| {
        let view = db.memory_usage();
        assert_eq!(view.payload_bytes, 65);
        assert_eq!(db.memory_allocated().unwrap(), view.allocated_bytes);
        (Change::Keep, ())
    })
    .unwrap();
    assert_eq!(db.take(b"k").unwrap(), [1; 64]);
    assert_eq!(db.memory_usage().payload_bytes, 0);
}

#[test]
fn mixed_owners_charge_only_committed_removals() {
    let db = ByteStore::new(1);
    db.set(b"wide", &[5; 64]);
    db.set(b"heap", &[8; 4096]);
    let before = db.memory_usage();
    let rejected = db.try_take(b"heap", |_| Err(()));
    assert_eq!(rejected, Err(()));
    assert_eq!(db.memory_usage(), before);
    let taken = db
        .try_take(b"heap", |v| {
            assert_eq!(v, &[8; 4096]);
            Ok::<_, ()>(())
        })
        .unwrap()
        .unwrap();
    let after = db.memory_usage();
    assert_eq!(
        before.allocated_bytes - after.allocated_bytes,
        taken.capacity()
    );
    assert_eq!(after.payload_bytes, 68);
    assert_eq!(after.keys, 1);
    assert_eq!(after.peak_bytes, before.peak_bytes);
    db.set(b"heap", &[9; 4096]);
    assert_eq!(
        db.try_take(b"wide", |_| Ok::<_, ()>(())).unwrap().unwrap(),
        [5; 64]
    );
    assert_eq!(db.memory_usage().payload_bytes, 4100);
    db.put(b"heap", &[9; 4096], Some(std::time::Instant::now()))
        .unwrap();
    assert_eq!(db.try_take(b"heap", |_| Err(())).unwrap(), None);
}

#[test]
fn admission_switch_balances_concurrent_owners_and_callbacks() {
    let db = ByteStore::new(32);
    db.set(b"seed", &[4; 1024]);
    std::thread::scope(|scope| {
        let gate = std::sync::Arc::new(std::sync::Barrier::new(5));
        for worker in 0..4u8 {
            let (db, gate) = (&db, gate.clone());
            scope.spawn(move || {
                gate.wait();
                for i in 0..1024 {
                    db.set(&[worker], &[9; 4096]);
                    if i % 8 == 0 {
                        db.update_borrowed(&[worker], |_| {
                            assert!(db.memory_allocated().unwrap() >= 4096);
                            (Change::Keep, ())
                        })
                        .unwrap();
                    }
                    drop(db.take(&[worker]));
                }
            });
        }
        gate.wait();
        for i in 0..128 {
            db.track_memory_limit(i % 2 == 0);
            assert!(db.memory_usage().allocated_bytes >= 1024);
        }
    });
    for enabled in [true, false, true] {
        db.track_memory_limit(enabled);
        for n in [64, 4096, 16, 8192, 1] {
            db.set(b"seed", &vec![9; n]);
            assert_eq!(
                db.memory_allocated().unwrap(),
                db.memory_usage().allocated_bytes
            );
        }
    }
}

#[test]
fn unused_validators_are_dropped_after_releasing_the_writer() {
    struct Check<'a>(&'a ByteStore);
    impl Drop for Check<'_> {
        fn drop(&mut self) {
            assert!(self.0.shards[0].table.inner.try_write().is_some());
        }
    }
    let store = ByteStore::new(1);
    for key in [b"absent".as_slice(), b"expired"] {
        store
            .put(b"expired", b"v", Some(crate::time::Instant::now()))
            .unwrap();
        let accept = Check(&store);
        assert!(
            !store
                .expire_if(key, None, move |_| {
                    drop(accept);
                    unreachable!()
                })
                .unwrap()
        );
        let validate = Check(&store);
        assert_eq!(
            store.try_take::<()>(key, move |_| {
                drop(validate);
                unreachable!()
            }),
            Ok(None)
        );
    }
}

#[test]
fn resident_metadata_skips_encoding_and_drop_releases_the_cached_image() -> std::io::Result<()> {
    use crate::native::Native;
    for (kind, encoding) in [
        ("list", "native-list"),
        ("stream", "native-stream"),
        ("zset", "native-zset"),
    ] {
        for key in [b"s".as_slice(), b"packed-long-key-over-sixteen"] {
            let db = ByteStore::new(1);
            let native = Native::new(&db);
            let baseline = db.memory_usage().allocated_bytes;
            match kind {
                "list" => {
                    native.rpush(key, &[&[7; 512][..]; 128])?;
                }
                "stream" => {
                    for id in 1..=128 {
                        native.xadd(key, format!("{id}-0").as_bytes(), &[(b"field", &[7; 512])])?;
                    }
                }
                _ => {
                    for i in 0_u32..180 {
                        native.zadd(key, &i.to_le_bytes(), f64::from(i))?;
                    }
                }
            }
            let before = db.memory_usage().allocated_bytes;
            let meta = db.key_memory(key).unwrap();
            assert_eq!((meta.value_type, meta.encoding), (kind, encoding));
            db.eviction_candidates(0, 100)?;
            let mut seen = 0;
            db.visit_live_keys(&mut |k| {
                assert_eq!(k, key);
                seen += 1;
                Ok(())
            })?;
            assert_eq!(seen, 1);
            let mut cursor = 0;
            loop {
                cursor = db.scan_keys_only(cursor, 10, |k| {
                    assert_eq!(k, key);
                    seen += 1;
                    Ok(true)
                })?;
                if cursor == 0 {
                    break;
                }
            }
            assert_eq!(seen, 2);
            assert_eq!(db.memory_usage().allocated_bytes, before);
            db.read(key, |v| assert!(!v.unwrap().is_empty()));
            let cached = db.memory_usage().allocated_bytes - before;
            assert!(cached > 0);
            assert_eq!(
                db.key_memory(key).unwrap().allocated_bytes,
                meta.allocated_bytes + cached
            );
            assert!(db.delete(key)?);
            db.shrink_to_fit();
            assert_eq!(db.memory_usage().allocated_bytes, baseline);
        }
    }
    Ok(())
}
