use nazo_state::{ByteStore, Change, MAX_WRITE_KEYS};
use std::{
    sync::Barrier,
    time::{Duration, Instant},
};

#[test]
fn arbitrary_bytes_and_ttl_survive_every_representation_transition() {
    let store = ByteStore::new(8);
    let future = Instant::now() + Duration::from_secs(600);
    for k in [0, 1, 9, 15, 16, 17, 31, 96, 129] {
        let key: Vec<_> = (0..k).map(|i| (i * 47) as u8).collect();
        let mut prior = None;
        for n in [
            0, 1, 31, 32, 33, 47, 48, 49, 63, 64, 79, 80, 81, 95, 96, 97, 111, 112, 113, 31, 128,
            32, 1023, 4096, 65537, 4,
        ] {
            let value: Vec<_> = (0..n).map(|i| ((i * 59 + n) ^ k) as u8).collect();
            store
                .update(&key, |old| {
                    assert_eq!(old.map(|e| e.value), prior.as_deref());
                    (Change::until(value.clone(), future), ())
                })
                .unwrap();
            let owned = store.get(&key, |v| v.unwrap().to_vec()).unwrap();
            assert_eq!(owned, value);
            assert!(
                store
                    .expire_if(&key, None, |at| at == Some(future))
                    .unwrap()
            );
            assert!(store.expire(&key, Some(future)).unwrap());
            prior = Some(value);
        }
        let saved = store.get(&key, |v| v.unwrap().to_vec()).unwrap();
        assert!(store.expire(&key, Some(Instant::now())).unwrap());
        assert!(store.get(&key, |v| v.is_none()).unwrap());
        store.sweep().unwrap();
        assert!(!store.delete(&key).unwrap());
        assert_eq!(saved, prior.unwrap());
    }
}

#[test]
fn duplicates_cross_layout_atomicity_and_callback_unwind() {
    let store = ByteStore::new(8);
    let a = &b"a"[..];
    let b = &b"unrelated longer binary key"[..];
    let publish = |i: u64| {
        let v = i.to_ne_bytes();
        store
            .replace_many([(a, &b"old"[..]), (b, &v), (a, &v)].into_iter())
            .unwrap();
    };
    publish(0);
    let gate = Barrier::new(3);
    std::thread::scope(|s| {
        s.spawn(|| {
            gate.wait();
            for i in 1..5000 {
                publish(i)
            }
        });
        for _ in 0..2 {
            s.spawn(|| {
                gate.wait();
                for _ in 0..5000 {
                    store
                        .read_many_dyn(&[b, a, b], |r| {
                            assert!(r[0].is_some());
                            assert_eq!(r[0], r[1]);
                            assert_eq!(r[1], r[2]);
                        })
                        .unwrap()
                }
            });
        }
    });
    let before = store.get(a, |v| v.unwrap().to_vec()).unwrap();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        store.update::<()>(a, |_| panic!("abort callback")).unwrap();
    }));
    assert!(failure.is_err());
    assert!(store.replace_many(std::iter::repeat((a, b))).is_err());
    assert!(
        store
            .replace_many(std::iter::repeat_n((a, b), MAX_WRITE_KEYS + 1))
            .is_err()
    );
    assert_eq!(store.get(a, |v| v.unwrap().to_vec()).unwrap(), before);
    assert_eq!(
        store
            .remove_many(vec![a.into(), b.into(), a.into()])
            .unwrap(),
        2
    );
}

#[test]
fn size_classes_and_recycled_deadlines_keep_distinct_binary_keys_independent() {
    let store = ByteStore::new(1);
    let widths = [
        0, 1, 6, 7, 22, 30, 31, 32, 47, 62, 63, 79, 80, 81, 97, 128, 229, 230, 231, 238, 239, 254,
        255, 4096,
    ];
    let future = Instant::now() + Duration::from_secs(3600);
    let mut state = vec![None; 513];
    for round in 0..9 {
        for (i, expected) in state.iter_mut().enumerate() {
            let key = ((i * 4079) as u128).to_le_bytes();
            let width = widths[(i + 7 * round) % widths.len()];
            let value = vec![(31 * i + round) as u8; width];
            let expiry = ((i + round) % 3 == 0).then_some(future);
            store.put(&key, &value, expiry).unwrap();
            if (i + round) % 5 == 0 {
                assert!(store.delete(&key).unwrap());
                *expected = None;
            } else if (i + round) % 7 == 0 {
                assert!(store.expire(&key, Some(Instant::now())).unwrap());
                *expected = None;
            } else {
                *expected = Some((value, expiry));
            }
        }
        store.sweep().unwrap();
        for (i, expected) in state.iter().enumerate() {
            let key = ((i * 4079) as u128).to_le_bytes();
            store
                .update(&key, |entry| {
                    assert_eq!(
                        entry.map(|e| (e.value, e.expires_at)),
                        expected.as_ref().map(|(v, at)| (v.as_slice(), *at))
                    );
                    (Change::Keep, ())
                })
                .unwrap();
        }
    }
}

#[test]
fn heap_replacement_exposes_only_initialized_value_and_preserves_the_new_deadline() {
    let bytes = ByteStore::new(1);
    let deadline = Instant::now() + Duration::from_secs(60);
    for size in [
        200_usize, 208, 207, 209, 32, 0, 231, 238, 16_384, 16_385, 12,
    ] {
        let expected: Vec<u8> = (0..size).map(|i| (size ^ i) as u8).collect();
        bytes.put(b"binary", &expected, Some(deadline)).unwrap();
        bytes
            .update(b"binary", |entry| {
                let entry = entry.unwrap();
                assert_eq!(entry.value, expected);
                assert_eq!(entry.expires_at, Some(deadline));
                (Change::Keep, ())
            })
            .unwrap();
        assert_eq!(
            bytes.get(b"binary", |v| v.unwrap().to_vec()).unwrap(),
            expected
        );
        assert!(
            bytes
                .expire_if(b"binary", None, |at| at == Some(deadline))
                .unwrap()
        );
    }
}

#[test]
fn runtime_key_transaction_checks_shape_and_preserves_caller_order() -> std::io::Result<()> {
    let db = nazo_state::ByteStore::new(4);
    let keys: [&[u8]; 3] = [b"c", b"a", b"b"];
    db.transaction_dyn(&keys, |before| {
        assert!(before.iter().all(Option::is_none));
        Ok((
            keys.iter()
                .map(|key| nazo_state::Change::set(key.to_vec()))
                .collect(),
            (),
        ))
    })?;
    let bad_count = db.transaction_dyn(&keys, |_| Ok((vec![nazo_state::Change::Delete], ())));
    assert_eq!(
        bad_count.unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    let no_commit = db.transaction_dyn::<()>(&keys, |before| {
        assert_eq!(
            before
                .iter()
                .map(|entry| entry.unwrap().value)
                .collect::<Vec<_>>(),
            keys
        );
        Err(std::io::Error::other("reject"))
    });
    assert!(no_commit.is_err());
    for key in keys {
        db.read(key, |row| assert_eq!(row, Some(key)));
    }
    Ok(())
}
