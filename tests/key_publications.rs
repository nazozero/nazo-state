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
    for method in 0..7 {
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
