#![cfg(feature = "key-watch")]

use nazo_state::{ByteStore, Change, KeyObserver, KeyPublication, TransactionEdit};
use std::{
    io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Events = Arc<Mutex<Vec<(Vec<u8>, KeyPublication)>>>;
fn listener() -> (Arc<KeyObserver>, Events) {
    let events = Events::default();
    let output = events.clone();
    let callback: Arc<KeyObserver> = Arc::new(move |key, kind| {
        output.lock().unwrap().push((key.to_vec(), kind));
    });
    (callback, events)
}

#[test]
fn each_insert_publishes_once_across_owners_and_expired_rows() -> io::Result<()> {
    use nazo_state::{AccessConfig, AccessMode};

    for key in [b"k".as_slice(), &[b'x'; 256]] {
        for value in [b"foo".as_slice(), &[b'v'; 4096]] {
            for owned in [false, true] {
                let db = ByteStore::new(1);
                db.configure_access(AccessConfig {
                    mode: AccessMode::Lfu,
                    lfu_log_factor: 0,
                    ..Default::default()
                })?;
                let (observer, events) = listener();
                db.observe_keys(&observer);
                let insert = || {
                    if owned {
                        db.insert_bytes(key, value.to_vec())
                    } else {
                        db.insert(key, value)
                    }
                };
                for step in 0..4 {
                    if step == 3 {
                        db.put(key, value, Some(Instant::now()))?;
                        events.lock().unwrap().clear();
                    }
                    let watch = db.watch_keys(&[key])?;
                    match step {
                        1 => assert_eq!(insert().as_deref(), Some(value)),
                        2 => db.set(key, value),
                        _ => assert!(insert().is_none()),
                    }
                    assert!(!watch[0].unchanged_at(Instant::now()));
                    assert_eq!(
                        std::mem::take(&mut *events.lock().unwrap()),
                        [(key.to_vec(), KeyPublication::Write)]
                    );
                    assert_eq!(db.key_memory(key).unwrap().frequency, [5, 6, 7, 5][step]);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_transaction_tombstone_preserves_a_private_create_then_delete() -> io::Result<()> {
    let db = ByteStore::new(1);
    let (observer, events) = listener();
    db.observe_keys(&observer);
    let watched = db.watch_keys(&[b"absent"])?;
    assert!(!db.delete(b"absent")?);
    assert!(events.lock().unwrap().is_empty());
    assert!(watched[0].unchanged_at(Instant::now()));
    db.transaction_edits(&[b"absent"], |rows| {
        assert!(rows[0].is_none());
        Ok((vec![Change::Delete.into()], ()))
    })?;
    assert!(!watched[0].unchanged_at(Instant::now()));
    assert_eq!(
        *events.lock().unwrap(),
        [(b"absent".to_vec(), KeyPublication::Write)]
    );
    assert_eq!(db.resident_len(), 0);
    Ok(())
}

#[test]
fn publications_preserve_semantic_writes_and_exclude_representation_changes() -> io::Result<()> {
    let db = ByteStore::new(4);
    let (first, events) = listener();
    let (second, second_events) = listener();
    db.observe_keys(&first);
    db.observe_keys(&first);
    db.observe_keys(&second);
    for _ in 0..2 {
        db.put(b"k", b"same", None).unwrap();
    }
    let expected = vec![(b"k".to_vec(), KeyPublication::Write); 2];
    assert_eq!(*events.lock().unwrap(), expected);
    assert_eq!(*second_events.lock().unwrap(), expected);
    events.lock().unwrap().clear();
    db.transaction_edits(&[b"k"], |rows| {
        Ok((
            vec![TransactionEdit::Representation {
                value: b"different physical bytes".to_vec(),
                expires_at: rows[0].unwrap().expires_at,
            }],
            (),
        ))
    })?;
    assert!(events.lock().unwrap().is_empty());
    let rejected = db.transaction_edits::<()>(&[b"k"], |_| Err(io::Error::other("discard")));
    assert!(rejected.is_err());
    assert!(events.lock().unwrap().is_empty());
    db.transaction_edits(&[b"k", b"absent"], |_| {
        Ok((vec![TransactionEdit::Touch, TransactionEdit::Touch], ()))
    })?;
    assert_eq!(
        *events.lock().unwrap(),
        [
            (b"k".to_vec(), KeyPublication::Invalidate),
            (b"absent".to_vec(), KeyPublication::Invalidate),
        ]
    );
    drop(first);
    db.put(b"k", b"later", None).unwrap();
    assert_eq!(events.lock().unwrap().len(), 2);
    assert_eq!(
        second_events.lock().unwrap().last().unwrap().1,
        KeyPublication::Write
    );
    Ok(())
}

#[test]
fn active_expiry_notifies_for_compact_heap_and_long_rows_without_scanning_permanent_rows() {
    let db = ByteStore::new(1);
    let at = Instant::now() - Duration::from_secs(1);
    db.put(b"short", b"s", Some(at)).unwrap();
    db.put(b"heap", &[1; 256], Some(at)).unwrap();
    db.put(b"a key larger than the inline key width", b"long", Some(at))
        .unwrap();
    for i in 0..100u32 {
        db.put(&i.to_le_bytes(), b"permanent", None).unwrap();
    }
    let (callback, events) = listener();
    db.observe_keys(&callback);
    let stats = db.sweep_budget(1);
    assert_eq!(stats.removed, 3);
    let mut keys: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .map(|(key, kind)| {
            assert_eq!(*kind, KeyPublication::Write);
            key.clone()
        })
        .collect();
    keys.sort();
    let mut expected = vec![
        b"short".to_vec(),
        b"heap".to_vec(),
        b"a key larger than the inline key width".to_vec(),
    ];
    expected.sort();
    assert_eq!(keys, expected);
    events.lock().unwrap().clear();
    for i in 0..64u32 {
        db.put(&i.to_be_bytes(), b"timed", Some(at)).unwrap();
    }
    events.lock().unwrap().clear();
    assert_eq!(db.sweep_budget(1).removed, 64);
    assert_eq!(events.lock().unwrap().len(), 64);
}

#[test]
fn independent_deadline_edits_publish_and_rejected_edits_do_not() -> io::Result<()> {
    let db = ByteStore::new(1);
    db.put(b"key", b"value", None).unwrap();
    let (callback, events) = listener();
    db.observe_keys(&callback);
    db.transaction_edits(&[b"key"], |_| {
        Ok((
            vec![TransactionEdit::Expiration(Some(
                Instant::now() + Duration::from_secs(5),
            ))],
            (),
        ))
    })?;
    db.transaction_edits(&[b"key"], |_| {
        Ok((vec![Change::<Vec<u8>>::Keep.into()], ()))
    })?;
    assert_eq!(
        *events.lock().unwrap(),
        [(b"key".to_vec(), KeyPublication::Write)]
    );
    Ok(())
}

#[test]
fn reads_publish_natural_expiration_once_and_routing_probes_do_not() {
    let db = ByteStore::new(4);
    let (callback, events) = listener();
    db.observe_keys(&callback);
    for method in 0..8 {
        let key = format!("expired-{method}");
        db.put(
            key.as_bytes(),
            &[1; 256],
            Some(Instant::now() - Duration::from_secs(1)),
        )
        .unwrap();
        events.lock().unwrap().clear();
        db.read_entry_no_expire_at(key.as_bytes(), Instant::now(), |value| {
            assert!(value.is_none())
        });
        assert_eq!(db.resident_len(), 1);
        assert!(events.lock().unwrap().is_empty());
        match method {
            0 => db.read(key.as_bytes(), |value| assert!(value.is_none())),
            1 => db
                .prepare_read(key.as_bytes())
                .read(|value| assert!(value.is_none())),
            2 => db.read_entry(key.as_bytes(), |value| assert!(value.is_none())),
            3 => assert!(!db.contains_key(key.as_bytes())),
            4 => assert!(db.ttl(key.as_bytes()).is_none()),
            5 => assert!(db.expiration(key.as_bytes()).is_none()),
            6 => assert!(db.get_owned(key.as_bytes()).is_none()),
            _ => db.read_entry_at(key.as_bytes(), Instant::now(), |value| {
                assert!(value.is_none())
            }),
        }
        assert_eq!(
            *events.lock().unwrap(),
            [(key.as_bytes().to_vec(), KeyPublication::Write)]
        );
        assert_eq!(db.resident_len(), 0);
        events.lock().unwrap().clear();
        assert_eq!(db.sweep_budget(db.shard_count()).removed, 0);
        assert!(db.get_owned(key.as_bytes()).is_none());
        assert!(events.lock().unwrap().is_empty());
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    db.put(b"future", b"live", Some(deadline)).unwrap();
    events.lock().unwrap().clear();
    db.read_entry_at(b"future", deadline + Duration::from_secs(1), |value| {
        assert!(value.is_none())
    });
    assert_eq!(db.get_owned(b"future").as_deref(), Some(b"live".as_slice()));
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn expiry_snapshots_preserve_duplicates_and_cross_shard_atomic_reads() {
    for count in [
        2,
        3,
        8,
        9,
        nazo_state::MAX_READ_KEYS,
        nazo_state::MAX_READ_KEYS + 1,
    ] {
        let db = ByteStore::new(8);
        let (callback, events) = listener();
        let keys: Vec<_> = (0..count)
            .map(|n| {
                format!("snapshot-expiry-{n}")
                    .repeat(if n % 2 == 0 { 1 } else { 3 })
                    .into_bytes()
            })
            .collect();
        for key in &keys {
            db.put(
                key,
                b"expired",
                Some(Instant::now() - Duration::from_secs(1)),
            )
            .unwrap();
        }
        db.put(b"live", b"kept", None).unwrap();
        db.observe_keys(&callback);
        if count == 2 {
            db.read_many_dyn(&[&keys[0], &keys[0]], |rows| assert_eq!(rows, [None, None]))
                .unwrap();
        }
        let mut query: Vec<_> = keys.iter().map(Vec::as_slice).collect();
        query.extend([keys[0].as_slice(), b"live", b"missing"]);
        db.read_many_all(&query, |values| {
            assert!(values[..count + 1].iter().all(Option::is_none));
            assert_eq!(values[count + 1], Some(b"kept".as_slice()));
            assert!(values[count + 2].is_none());
        })
        .unwrap();
        let mut observed: Vec<_> = events
            .lock()
            .unwrap()
            .iter()
            .map(|(key, kind)| {
                assert_eq!(*kind, KeyPublication::Write);
                key.clone()
            })
            .collect();
        observed.sort();
        let mut expected = keys;
        expected.sort();
        assert_eq!(observed, expected);
        assert_eq!(db.resident_len(), 1);
        assert_eq!(db.sweep_budget(db.shard_count()).removed, 0);
    }
}

#[test]
fn observed_expiry_distinguishes_physical_rows_without_publishing_on_admission() -> io::Result<()> {
    for count in [1, 2, 9, 64] {
        let db = ByteStore::new(8);
        let (observer, events) = listener();
        db.observe_keys(&observer);
        let keys: Vec<_> = (0..count)
            .map(|i| format!("observed:{i}").into_bytes())
            .collect();
        let refs: Vec<_> = keys.iter().map(Vec::as_slice).collect();
        let past = Instant::now() - Duration::from_millis(1);
        let mut expected = 0u64;
        for (i, key) in keys.iter().enumerate() {
            if i % 3 == 0 {
                db.put(key, b"expired", Some(past))?;
                expected |= 1 << i;
            } else if i % 3 == 2 {
                db.put(key, b"live", None)?;
            }
        }
        events.lock().unwrap().clear();
        let rejected: io::Result<()> = db.transaction_observed_with_publish(
            &refs,
            |rows, expired| {
                assert_eq!(expired, expected);
                for (i, row) in rows.iter().enumerate() {
                    assert_eq!(row.is_some(), i % 3 == 2);
                }
                assert!(events.lock().unwrap().is_empty());
                Err(io::Error::other("discard observation"))
            },
            || panic!("rejected observation published"),
        );
        assert!(rejected.is_err());
        assert!(events.lock().unwrap().is_empty());
        db.transaction_scope(|read| {
            for (i, key) in keys.iter().enumerate() {
                assert_eq!(read.expired(key), i % 3 == 0);
                assert_eq!(read.observed_entry(key).1, i % 3 == 0);
            }
            Ok((Vec::new(), ()))
        })?;
        assert!(events.lock().unwrap().is_empty());
        let notified = std::cell::Cell::new(false);
        db.transaction_observed_with_publish(
            &refs,
            |_, expired| {
                assert_eq!(expired, expected);
                let changes = (0..count)
                    .map(|i| {
                        if expired & (1 << i) != 0 {
                            Change::Delete.into()
                        } else {
                            Change::Keep.into()
                        }
                    })
                    .collect();
                Ok((changes, ()))
            },
            || notified.set(true),
        )?;
        assert!(notified.get());
        assert_eq!(events.lock().unwrap().len(), expected.count_ones() as usize);
        db.transaction_observed_with_publish(
            &refs,
            |_, expired| {
                assert_eq!(expired, 0);
                Ok(((0..count).map(|_| Change::Keep.into()).collect(), ()))
            },
            || {},
        )?;
    }
    Ok(())
}

fn native_expiry_lookups<B: nazo_state::native::NativeBackend>(backend: &B) -> io::Result<()> {
    use nazo_state::native::Native;
    let (observer, events) = listener();
    backend.native_observe_keys(&observer)?;
    let db = Native::new(backend);
    for case in 0..6 {
        backend.native_update(b"expired", |_| {
            (
                Change::until(b"old".to_vec(), Instant::now() - Duration::from_secs(1)),
                (),
            )
        })?;
        events.lock().unwrap().clear();
        match case {
            0 => backend.native_update(b"expired", |row| {
                assert!(row.is_none());
                (Change::Keep, ())
            })?,
            1 => {
                let rejected: io::Result<()> = backend.native_update(b"expired", |row| {
                    assert!(row.is_none());
                    (Change::Keep, Err(io::Error::other("business reply error")))
                })?;
                assert!(rejected.is_err());
            }
            2 => backend.native_transaction(&[b"expired"], |rows| {
                assert!(rows[0].is_none());
                Ok((vec![Change::Keep.into()], ()))
            })?,
            3 => assert!(!backend.native_expire_if(b"expired", None, |row| {
                assert!(row.is_none());
                Ok(false)
            })?),
            4 => assert_eq!(db.lpush_exists(b"expired", &[b"unused"], true)?, 0),
            _ => assert_eq!(db.srem(b"expired", &[b"unused"])?, 0),
        }
        assert_eq!(
            *events.lock().unwrap(),
            [(b"expired".to_vec(), KeyPublication::Write)],
            "case {case}"
        );
        events.lock().unwrap().clear();
        backend.native_entry(b"expired", |row| assert!(row.is_none()))?;
        assert!(events.lock().unwrap().is_empty());
    }
    #[cfg(feature = "replication")]
    {
        backend.native_update(b"expired", |_| {
            (
                Change::until(b"old".to_vec(), Instant::now() - Duration::from_secs(1)),
                (),
            )
        })?;
        events.lock().unwrap().clear();
        backend.native_set_replica_mode(true);
        assert_eq!(db.lpush_exists(b"expired", &[b"unused"], true)?, 0);
        assert!(events.lock().unwrap().is_empty());
        backend.native_set_replica_mode(false);
        backend.native_entry(b"expired", |row| assert!(row.is_none()))?;
        assert_eq!(events.lock().unwrap().len(), 1);
    }
    Ok(())
}

#[test]
fn native_mutator_misses_publish_expiry_under_the_existing_guard() -> io::Result<()> {
    native_expiry_lookups(&ByteStore::new(4))
}

#[test]
#[cfg(feature = "persistence")]
fn native_expiry_misses_preserve_each_durable_publication_contract() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let path =
            std::env::temp_dir().join(format!("nazo-native-expiry-{SYNC}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        native_expiry_lookups(&nazo_state::PersistentStore::<SYNC>::open_with_shards(
            &path, 4,
        )?)?;
        let reopened = nazo_state::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
        reopened.read(b"expired", |row| assert!(row.is_none()))?;
        drop(reopened);
        std::fs::remove_dir_all(path)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn conditional_replacement_reclaims_expired_physical_rows_without_replacing_them() -> io::Result<()>
{
    let db = ByteStore::new(4);
    let (observer, events) = listener();
    db.observe_keys(&observer);
    for (key, value) in [
        (b"compact".as_slice(), b"old".as_slice()),
        (b"heap".as_slice(), &[42; 256]),
        (
            b"long key exceeding the short key storage width".as_slice(),
            b"old".as_slice(),
        ),
    ] {
        let check = |replica: bool| -> io::Result<()> {
            db.put(key, value, Some(Instant::now() - Duration::from_secs(1)))?;
            events.lock().unwrap().clear();
            #[cfg(feature = "replication")]
            nazo_state::native::NativeBackend::native_set_replica_mode(&db, replica);
            assert!(!db.replace_if_present(key, b"unused"));
            assert_eq!(events.lock().unwrap().len(), usize::from(!replica));
            #[cfg(feature = "replication")]
            nazo_state::native::NativeBackend::native_set_replica_mode(&db, false);
            assert!(db.get_owned(key).is_none());
            assert_eq!(
                *events.lock().unwrap(),
                [(key.to_vec(), KeyPublication::Write)]
            );
            Ok(())
        };
        #[cfg(feature = "replication")]
        check(true)?;
        check(false)?;
    }
    Ok(())
}

#[test]
fn lfu_counts_the_visible_snapshot_once_per_requested_key() -> io::Result<()> {
    use nazo_state::{AccessConfig, AccessMode, AccessNoTouch};
    for shards in [1, 4] {
        let db = ByteStore::new(shards);
        db.configure_access(AccessConfig {
            mode: AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 0,
        })?;
        let (observer, _) = listener();
        db.observe_keys(&observer);
        for (key, value) in [
            (b"k".as_slice(), b"v".as_slice()),
            (b"heap", &[5; 512]),
            (b"packed-long-key-over-sixteen", b"v"),
        ] {
            db.set(key, value);
            let frequency = || db.key_memory(key).unwrap().frequency;
            let before = frequency();
            assert!(db.replace_if_present(key, value));
            assert_eq!(frequency(), before + 1);
            assert_eq!(db.get_owned(key).as_deref(), Some(value));
            assert_eq!(frequency(), before + 2);
            for n in [2, 4, 17, nazo_state::MAX_READ_KEYS + 1] {
                let mut keys = vec![b"miss".as_slice(); n];
                keys[0] = key;
                keys[1] = b"due";
                let count = if n > 2 {
                    keys[n - 1] = key;
                    2
                } else {
                    1
                };
                let before = frequency();
                db.put(b"due", b"x", Some(Instant::now()))?;
                db.read_many_all(&keys, |rows| {
                    assert_eq!(rows[0], Some(value));
                    assert!(rows[1].is_none());
                })?;
                assert_eq!(frequency(), before + count);
                db.put(b"due", b"x", Some(Instant::now()))?;
                assert_eq!(db.count_existing(&keys)?, usize::from(count));
                assert_eq!(frequency(), before + 2 * count);
                let _silent = AccessNoTouch::enter();
                db.read_many_all(&keys, |_| ())?;
                assert_eq!(frequency(), before + 2 * count);
            }
        }
    }
    Ok(())
}

#[test]
fn intersection_observes_compact_and_packed_operands_alike() -> io::Result<()> {
    use nazo_state::{
        AccessConfig, AccessMode,
        native::{Native, SetBackend},
    };
    let store = ByteStore::new(1);
    store.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let keys = [b"compact".as_slice(), b"packed-long-key-over-sixteen"];
    for key in keys {
        Native::new(&store).sadd(key, &[b"v"])?;
    }
    let before = keys.map(|k| store.key_memory(k).unwrap().frequency);
    assert_eq!(store.intersection(&keys, 0, None)?, Some(1));
    assert_eq!(
        keys.map(|k| store.key_memory(k).unwrap().frequency),
        before.map(|f| f + 1)
    );
    Ok(())
}

#[test]
fn paused_expiry_preserves_the_same_tombstone_for_all_delete_widths() -> io::Result<()> {
    use nazo_state::native::NativeBackend;
    let db = ByteStore::new(2);
    let (callback, events) = listener();
    db.observe_keys(&callback);
    db.put(b"due", b"value", Some(Instant::now()))?;
    db.native_set_expiry_pause(u64::MAX);
    events.lock().unwrap().clear();
    let keys: [&[u8]; 3] = [b"due", b"missing", b"another"];
    for n in 1..=3 {
        assert_eq!(db.remove_many_borrowed(&keys[..n])?, 0);
        assert_eq!(db.resident_len(), 1);
        assert!(events.lock().unwrap().is_empty());
    }
    db.native_set_expiry_pause(0);
    assert!(!db.delete(b"due")?);
    assert_eq!(db.resident_len(), 0);
    assert_eq!(events.lock().unwrap().len(), 1);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn vector_reads_observe_once_and_expose_the_actual_canonical_image() -> io::Result<()> {
    use nazo_state::{
        AccessConfig, AccessMode, AccessNoTouch,
        native::{Native, NativeBackend},
    };
    for key in [b"v".as_slice(), b"packed-long-key-over-sixteen"] {
        let db = ByteStore::new(1);
        let nv = Native::new(&db);
        db.configure_access(AccessConfig {
            mode: AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 0,
        })?;
        nv.vadd(key, b"m", &[1.; 256])?;
        let frequency = || db.key_memory(key).unwrap().frequency;
        let before = frequency();
        assert_eq!(nv.vcard(key)?, 1);
        assert_eq!(frequency(), before + 1);
        {
            let _silent = AccessNoTouch::enter();
            assert_eq!(nv.vcard(key)?, 1);
        }
        assert_eq!(frequency(), before + 1);
        let image = db.read(key, |row| row.unwrap().to_vec());
        assert!(!image.is_empty());
        let mut seen = 0;
        db.visit_live_rows(|k, v| {
            assert_eq!((k, v), (key, image.as_slice()));
            seen += 1;
            Ok(())
        })?;
        assert_eq!(seen, 1);
        #[cfg(feature = "search")]
        {
            let mut seen = 0;
            db.index_entries(&[], |_, row| {
                if let Some((k, v, _)) = row {
                    assert_eq!((k, v), (key, image.as_slice()));
                    seen += 1;
                }
                Ok(true)
            })?;
            assert_eq!(seen, 1);
        }
        let (callback, events) = listener();
        db.observe_keys(&callback);
        db.expire(key, Some(Instant::now()))?;
        events.lock().unwrap().clear();
        db.native_set_expiry_pause(u64::MAX);
        assert_eq!(nv.vcard(key)?, 0);
        assert_eq!(db.resident_len(), 1);
        db.native_set_expiry_pause(0);
        assert_eq!(nv.vcard(key)?, 0);
        assert_eq!(nv.vemb(key, b"m")?, None);
        assert_eq!(db.resident_len(), 0);
        assert_eq!(events.lock().unwrap().len(), 1);
    }
    Ok(())
}
