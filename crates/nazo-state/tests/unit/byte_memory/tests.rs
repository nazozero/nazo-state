use super::*;
use std::sync::Barrier;
use std::thread;

#[test]
fn multiple_keys_are_visible_as_one_revision_including_duplicates() {
    let m = ByteStore::new(8);
    let first = b"a".to_vec();
    let second = (0u64..)
        .map(|x| x.to_le_bytes().to_vec())
        .find(|k| {
            m.shard_id(m.hash.hash_bytes(k.as_slice()))
                != m.shard_id(m.hash.hash_bytes(first.as_slice()))
        })
        .unwrap();
    let write = |i: u64| {
        let v = i.to_be_bytes();
        m.replace_many([(first.as_slice(), &[9][..]), (&second, &v), (&first, &v)].into_iter())
            .unwrap()
    };
    write(0);
    let gate = Barrier::new(3);
    thread::scope(|s| {
        s.spawn(|| {
            gate.wait();
            for i in 1..5000 {
                write(i);
            }
        });
        for _ in 0..2 {
            s.spawn(|| {
                gate.wait();
                for _ in 0..5000 {
                    m.read_many_dyn(&[&second, &first, &second], |v| {
                        assert!(v[0].is_some());
                        assert_eq!(v[0], v[1]);
                        assert_eq!(v[1], v[2]);
                    })
                    .unwrap();
                }
            });
        }
    });
    assert!(
        m.replace_many(std::iter::repeat_n(
            (first.as_slice(), &[][..]),
            MAX_WRITE_KEYS + 1
        ))
        .is_err()
    );
    assert!(
        m.read_many_dyn(&[first.as_slice(); MAX_READ_KEYS + 1], |_| ())
            .is_err()
    );
    assert_eq!(
        m.remove_many(vec![first.clone(), first, second]).unwrap(),
        2
    );
}

#[test]
fn owned_take_preserves_heap_allocation_and_key_boundaries() {
    let db = ByteStore::default();
    for n in [0, 16, 17, 254, 255, 256, 1024] {
        let key = vec![0xff; n];
        let value = vec![0xa6; 16384];
        db.set(&key, &value);
        let ptr = db.get(&key, |v| v.unwrap().as_ptr()).unwrap();
        let out = db.take(&key).unwrap();
        assert_eq!(out.as_ptr(), ptr);
        assert_eq!(out, value);
        assert!(db.take(&key).is_none());
        db.put(&key, &value, Some(Instant::now())).unwrap();
        assert!(db.take(&key).is_none());
        db.set(&key, b"");
        assert_eq!(db.get_owned(&key), Some(Vec::new()));
    }
}

#[test]
fn delete_and_take_publish_once_for_live_owners_and_settle_usage() {
    use std::sync::Arc;
    let db = ByteStore::new(1);
    for (key_len, value_len) in [(8, 8), (16, 64), (16, 4096), (17, 64)] {
        let key = vec![42; key_len];
        let v = vec![3; value_len];
        for take in [false, true] {
            for observe in [false, true] {
                db.set(&key, &v);
                let calls = Arc::new(AtomicUsize::new(0));
                let signal = observe.then(|| {
                    let signal = db.change_signal(Arc::from(key.as_slice()));
                    let n = calls.clone();
                    signal.attach(Arc::new(move || {
                        n.fetch_add(1, Ordering::Relaxed);
                    }));
                    signal
                });
                if take {
                    assert_eq!(db.take(&key).as_deref(), Some(v.as_slice()));
                } else {
                    assert!(db.delete(&key).unwrap());
                }
                assert!(!db.delete(&key).unwrap());
                assert_eq!(calls.load(Ordering::Relaxed), usize::from(observe));
                let usage = db.memory_usage();
                assert_eq!((usage.keys, usage.payload_bytes), (0, 0));
                drop(signal);
            }
        }
        db.put(&key, &v, Some(Instant::now())).unwrap();
        assert!(!db.delete(&key).unwrap());
        assert_eq!(db.memory_usage().keys, 0);
    }
}

#[test]
fn widening_and_sweeping_preserve_each_deadline() {
    let db = ByteStore::new(1);
    let now = Instant::now();
    let later = now + std::time::Duration::from_secs(60);
    db.put(b"a", b"a", Some(later)).unwrap();
    db.put(b"b", &[2; 75], Some(later)).unwrap();
    db.put(b"c", &[3; 90], Some(now)).unwrap();
    assert!(!db.expire_if(b"c", None, |_| panic!("expired key")).unwrap());
    assert!(
        !db.expire_if(b"missing", None, |_| panic!("absent key"))
            .unwrap()
    );
    assert!(
        !db.expire_if(b"a", None, |old| {
            assert_eq!(old, Some(later));
            false
        })
        .unwrap()
    );
    assert!(db.expire_if(b"b", None, |old| old == Some(later)).unwrap());
    db.sweep().unwrap();
    assert_eq!(db.get_owned(b"b").unwrap(), [2; 75]);
    assert!(db.take(b"c").is_none());
    let h = db.hash.hash_bytes(b"c".as_slice());
    assert!(db.shards[0].table.read().find(h, b"c").is_none());
    assert_eq!(db.take(b"a").unwrap(), b"a");
}

#[test]
fn typed_pair_inherits_only_live_eviction_protection_in_caller_order() {
    for shards in [1, 8] {
        let db = std::sync::Arc::new(ByteStore::new(shards));
        let first = 0u64;
        let route = |k: u64| db.write_route(&k.to_le_bytes()).1;
        let second = (1u64..)
            .find(|&k| shards == 1 || route(k) != route(first))
            .unwrap();
        let typed = crate::TypedStore::<u64, u64>::from_bytes(db.clone());
        for k in [first, second] {
            let key = k.to_le_bytes();
            db.set(&key, &k.to_le_bytes());
            let (h, shard) = db.write_route(&key);
            let mut table = db.shards[shard].table.write();
            let bucket = table.find(h, &key).unwrap();
            table.set_no_evict(bucket, true);
        }
        db.expire(&first.to_le_bytes(), Some(Instant::now()))
            .unwrap();
        typed
            .transaction([&second, &first], |[live, due]| {
                assert_eq!(live.unwrap().value, second);
                assert!(due.is_none());
                Ok(([Change::set(11), Change::set(22)], ()))
            })
            .unwrap();
        for (k, expected, protected) in [(first, 22u64, false), (second, 11u64, true)] {
            db.read_entry(&k.to_le_bytes(), |entry| {
                let row = entry.unwrap();
                assert_eq!(row.value, expected.to_le_bytes());
                assert_eq!(row.no_evict, protected);
                assert_eq!(row.expires_at, None);
            });
        }
    }
}

#[test]
fn heap_exchange_preserves_live_protection_and_settles_before_return() {
    for expired in [false, true] {
        let db = ByteStore::new(1);
        let key = b"resident";
        let at = Instant::now() + std::time::Duration::from_secs(60);
        db.put(key, &[1; 64], Some(at)).unwrap();
        let h = db.hash.hash_bytes(key.as_slice());
        {
            let mut table = db.shards[0].table.write();
            let bucket = table.find(h, key).unwrap();
            assert!(matches!(bucket, table::Bucket::Heap(_)));
            table.set_no_evict(bucket, true);
        }
        if expired {
            assert!(db.expire(key, Some(Instant::now())).unwrap());
        }
        let before = db.memory_usage();
        let old = db.insert(key, &[2; 48]);
        assert_eq!(old, (!expired).then(|| vec![1; 64]));
        let after = db.memory_usage();
        assert_eq!(after.keys, 1);
        assert_eq!(after.payload_bytes, key.len() + 48);
        assert_eq!(after.allocated_bytes + 16, before.allocated_bytes);
        assert_eq!(after.peak_bytes, before.peak_bytes);
        db.read_entry(key, |entry| {
            let row = entry.unwrap();
            assert_eq!(row.value, &[2; 48]);
            assert_eq!(row.expires_at, None);
            assert_eq!(row.no_evict, !expired);
        });
        assert!(db.insert(b"new", b"").is_none());
        assert_eq!(db.memory_usage().keys, 2);
        assert_eq!(db.take(b"new"), Some(Vec::new()));
    }
}

#[test]
fn heap_exchange_counts_capacity_and_length_independently() {
    let db = ByteStore::new(1);
    let key = b"owned";
    let mut first = Vec::with_capacity(288);
    first.resize(256, 1);
    let ptr = first.as_ptr();
    assert!(db.insert_bytes(key, first).is_none());
    let before = db.memory_usage();
    let old = db.insert_bytes(key, vec![2; 256]).unwrap();
    assert_eq!(old.as_ptr(), ptr);
    let smaller = db.memory_usage();
    assert_eq!(smaller.payload_bytes, before.payload_bytes);
    assert_eq!(smaller.allocated_bytes + 32, before.allocated_bytes);
    let mut shorter = Vec::with_capacity(256);
    shorter.resize(224, 3);
    assert_eq!(db.insert_bytes(key, shorter), Some(vec![2; 256]));
    let after = db.memory_usage();
    assert_eq!(after.allocated_bytes, smaller.allocated_bytes);
    assert_eq!(after.payload_bytes + 32, smaller.payload_bytes);
    assert_eq!(after.peak_bytes, before.peak_bytes);
    assert_eq!(db.take(key), Some(vec![3; 224]));
}

#[test]
fn exchange_transfers_live_64b_and_updates_atomically() {
    let db = ByteStore::new(1);
    let k = b"0123456789abcdef";
    let a = vec![1; 64];
    db.put(
        k,
        &a,
        Some(Instant::now() + std::time::Duration::from_secs(5)),
    )
    .unwrap();
    let ptr = db.read(k, |v| v.unwrap().as_ptr());
    let old = db.insert(k, &[2; 64]).unwrap();
    assert_eq!(old.as_ptr(), ptr);
    assert_eq!(old, a);
    assert!(!db.expire_if(k, None, |at| at.is_some()).unwrap());
    assert!(db.contains_key(k));
    assert!(db.replace_if_present(k, &[3; 16_384]));
    let ptr = db.read(k, |v| v.unwrap().as_ptr());
    let large = db.insert(k, b"").unwrap();
    assert_eq!(large.as_ptr(), ptr);
    assert_eq!(large, vec![3; 16_384]);
    db.put(k, b"a", Some(Instant::now())).unwrap();
    assert!(!db.contains_key(k));
    assert!(!db.replace_if_present(k, b"invalid"));
    assert!(db.insert(k, b"renewed").is_none());
    assert_eq!(db.remove(k).unwrap(), b"renewed");
    assert!(!db.replace_if_present(k, b"absent"));
}

#[test]
fn wide_growth_handles_mixed_key_lengths_and_deadlines() {
    for initially_finite in [false, true] {
        let db = ByteStore::new(1);
        let mut rows = std::collections::BTreeMap::new();
        let until = Instant::now() + std::time::Duration::from_secs(11);
        for (i, (klen, vlen)) in [
            (0, 49),
            (1, 48),
            (16, 47),
            (8, 65),
            (2, 79),
            (4, 81),
            (9, 97),
            (15, 106),
            (16, 300),
        ]
        .into_iter()
        .enumerate()
        {
            let mut k = vec![0; klen];
            if klen > 0 {
                k[0] = (i % 2) as u8;
            }
            let v = vec![3 + i as u8; vlen];
            db.put(&k, &v, initially_finite.then_some(until)).unwrap();
            if !initially_finite {
                assert!(db.expire(&k, Some(until)).unwrap());
            }
            rows.insert(k, v);
            for (k, v) in &rows {
                assert!(db.contains_key(k));
                assert_eq!(db.get_owned(k).as_ref(), Some(v));
                db.update(k, |e| {
                    assert_eq!(e.unwrap().expires_at, Some(until));
                    (Change::Keep, ())
                })
                .unwrap();
            }
        }
        for (k, v) in rows {
            assert_eq!(db.remove(&k), Some(v));
        }
    }
}

#[test]
fn owned_heap_values_transfer_through_update_and_map() {
    let db = ByteStore::new(1);
    let key = b"alpha".to_vec();
    db.set(&key, b"compact");
    let a = vec![1; 16_384];
    let pa = a.as_ptr();
    assert_eq!(db.insert_bytes(&key, a).unwrap(), b"compact");
    db.read(&key, |v| assert_eq!(v.unwrap().as_ptr(), pa));
    let b = vec![2; 16_385];
    let pb = b.as_ptr();
    let at = Instant::now() + std::time::Duration::from_secs(10);
    db.update(&key, |old| {
        assert_eq!(old.unwrap().value.as_ptr(), pa);
        (Change::until(b, at), ())
    })
    .unwrap();
    db.update(&key, |old| {
        let old = old.unwrap();
        assert_eq!(old.expires_at, Some(at));
        assert_eq!(old.value.as_ptr(), pb);
        (Change::Keep, ())
    })
    .unwrap();
    let old = db.insert(&key, &[3; 128]).unwrap();
    assert_eq!(old.as_ptr(), pb);
    db.expire(&key, Some(Instant::now())).unwrap();
    assert!(db.insert_bytes(&key, vec![4; 128]).is_none());
    assert_eq!(db.take(&key).unwrap(), vec![4; 128]);
}

#[test]
fn packed_exchange_reuses_exact_tail_room_and_checks_the_predecessor() {
    let store = ByteStore::new(1);
    let a = b"long-key-with-flag-a";
    let b = b"long-key-with-flag-b";
    let mut value = Vec::with_capacity(4096 + a.len());
    value.resize(4096, 3);
    let original = value.as_ptr();
    assert!(store.insert_bytes(a, value).is_none());
    let mut value = store.take(a).unwrap();
    assert_eq!(value.as_ptr(), original);
    value[0] = 7;

    store
        .put(
            b,
            b"old",
            Some(Instant::now() + std::time::Duration::from_secs(60)),
        )
        .unwrap();
    assert_eq!(store.insert_bytes(b, value).unwrap(), b"old");
    assert_eq!(store.expiration(b), Some(None));
    let recovered = store.take(b).unwrap();
    assert_eq!(recovered.as_ptr(), original);
    assert_eq!(recovered[0], 7);
    assert!(recovered[1..].iter().all(|&v| v == 3));

    store.put(a, b"expired", Some(Instant::now())).unwrap();
    assert!(store.insert_bytes(a, recovered).is_none());
    let final_value = store.take(a).unwrap();
    assert_eq!(final_value.as_ptr(), original);
    assert!(!store.contains_key(b));
}

#[test]
fn owned_growth_slack_and_borrowed_update_preserve_exact_state() {
    let db = ByteStore::new(1);
    let k = b"cap";
    let mut v = Vec::with_capacity(16384 + 128);
    v.resize(16384, 1);
    let ptr = v.as_ptr();
    db.insert_bytes(k, v);
    db.update_borrowed(k, |old| {
        assert_eq!(old.unwrap().value.as_ptr(), ptr);
        (Change::set(&[9; 16400][..]), ())
    })
    .unwrap();
    let old = db.take(k).unwrap();
    assert_eq!(old.as_ptr(), ptr);
    assert_eq!(old, vec![9; 16400]);
    let mut excess = Vec::with_capacity(1024 * 1024);
    excess.resize(128, 4);
    db.insert_bytes(k, excess);
    let old = db.take(k).unwrap();
    assert_eq!(old, vec![4; 128]);
    assert!(old.capacity() < 1024 * 1024);
}

#[test]
fn conditional_byte_changes_keep_expiry_and_publish_only_after_callback() {
    let db = ByteStore::new(1);
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    let key = b"a";
    let get_deadline = || db.expiration(key);
    assert_eq!(get_deadline(), None);
    db.update_borrowed(key, |old| {
        assert!(old.is_none());
        (Change::until(b"x".as_slice(), deadline), ())
    })
    .unwrap();
    assert_eq!(get_deadline(), Some(Some(deadline)));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _: std::io::Result<()> = db.update_borrowed(key, |old| {
            assert_eq!(old.unwrap().value, b"x");
            panic!("no change")
        });
    }));
    assert!(failed.is_err());
    assert_eq!(get_deadline(), Some(Some(deadline)));
    let large = vec![3; 50_000];
    db.update_borrowed(key, |old| {
        assert_eq!(old.unwrap().value, b"x");
        (Change::set(large.as_slice()), ())
    })
    .unwrap();
    assert_eq!(get_deadline(), Some(None));
    db.expire(key, Some(Instant::now())).unwrap();
    assert_eq!(get_deadline(), None);
    db.update_borrowed(key, |old| {
        assert!(old.is_none());
        (Change::set(b"new".as_slice()), ())
    })
    .unwrap();
    assert_eq!(db.take(key).as_deref(), Some(b"new".as_slice()));
}

#[test]
fn byte_snapshot_keeps_input_positions_at_the_limit() {
    for shards in [1, 8] {
        let db = ByteStore::new(shards);
        let keys: Vec<_> = (0..MAX_READ_KEYS).map(|i| i.to_le_bytes()).collect();
        for (i, k) in keys.iter().enumerate() {
            if !i.is_multiple_of(3) {
                db.set(k, &[i as u8]);
            }
        }
        let reversed: Vec<_> = keys.iter().rev().map(|k| k.as_slice()).collect();
        db.read_many_dyn(&reversed, |values| {
            for (pos, entry) in values.iter().enumerate() {
                let i = MAX_READ_KEYS - 1 - pos;
                assert_eq!(
                    *entry,
                    (!i.is_multiple_of(3)).then_some([i as u8].as_slice())
                );
            }
        })
        .unwrap();
        db.read_many_dyn(&[], |values| assert!(values.is_empty()))
            .unwrap();
    }
}

#[test]
fn reading_and_changing_expiration_never_reconstructs_the_value() {
    let db = ByteStore::new(1);
    let future = Instant::now() + std::time::Duration::from_secs(20);
    for (key, len) in [
        (b"a".as_slice(), 1),
        (b"b", 64),
        (b"c", 16384),
        (b"a longer than inline key", 128),
    ] {
        db.set(key, &vec![7; len]);
        let ptr = db.read(key, |v| v.unwrap().as_ptr());
        let usage = db.memory_usage();
        let table_bytes = || db.shards[0].table.read().memory_usage().allocated_bytes;
        let initial = table_bytes();
        let check = || {
            let now = db.memory_usage();
            assert_eq!(now.keys, usage.keys);
            assert_eq!(now.payload_bytes, usage.payload_bytes);
            assert_eq!(
                now.allocated_bytes + initial,
                usage.allocated_bytes + table_bytes()
            );
        };
        let reply = db
            .try_update_expiration(key, |entry| {
                let e = entry.unwrap();
                assert_eq!(e.value.as_ptr(), ptr);
                Ok::<_, ()>((Some(future), e.value.to_vec()))
            })
            .unwrap();
        assert_eq!(reply, vec![7; len]);
        assert_eq!(db.expiration(key), Some(Some(future)));
        check();
        db.try_update_expiration(key, |_| Ok::<_, ()>((None, ())))
            .unwrap();
        check();
        db.try_update_expiration(key, |_| Ok::<_, ()>((Some(future), ())))
            .unwrap();
        check();
        let rejected = db.try_update_expiration(key, |_| Err::<(Option<Instant>, ()), _>(3));
        assert_eq!(rejected, Err(3));
        assert_eq!(db.expiration(key), Some(Some(future)));
        db.try_update_expiration(key, |e| {
            assert_eq!(e.unwrap().value.as_ptr(), ptr);
            Ok::<_, ()>((Some(Instant::now()), ()))
        })
        .unwrap();
        db.try_update_expiration(key, |e| {
            assert!(e.is_none());
            Ok::<_, ()>((Some(future), ()))
        })
        .unwrap();
        assert!(!db.contains_key(key));
    }
}

#[test]
fn owned_update_of_heap_resident_expiring_bytes_transfers_the_buffer() {
    let db = ByteStore::new(1);
    let key = b"session";
    let deadline = Instant::now() + std::time::Duration::from_secs(120);
    db.put(key, &[7; 64], Some(deadline)).unwrap();
    let value = vec![9; 64];
    let pointer = value.as_ptr();
    db.update(key, |old| {
        let old = old.unwrap();
        assert_eq!(old.expires_at, Some(deadline));
        assert_eq!(old.value, &[7; 64]);
        (Change::until(value, deadline), ())
    })
    .unwrap();
    assert_eq!(db.expiration(key), Some(Some(deadline)));
    let returned = db.take(key).unwrap();
    assert_eq!(returned.as_ptr(), pointer);
    assert_eq!(returned, [9; 64]);
}

#[test]
fn validated_take_rejects_before_removal_and_moves_live_bytes() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    for (key, size) in [
        (b"short".as_slice(), 1),
        (b"short", 64),
        (b"short", 16384),
        (b"longer-than-sixteen-bytes", 8192),
    ] {
        let db = ByteStore::new(1);
        let value = vec![23; size];
        db.set(key, &value);
        let at = Instant::now() + std::time::Duration::from_secs(60);
        db.expire(key, Some(at)).unwrap();
        assert_eq!(db.try_take(key, |_| Err("limit")), Err("limit"));
        assert!(
            catch_unwind(AssertUnwindSafe(
                || db.try_take::<()>(key, |_| panic!("callback"))
            ))
            .is_err()
        );
        assert_eq!(db.expiration(key), Some(Some(at)));
        let ptr = db.read(key, |v| v.unwrap().as_ptr());
        let bytes = db
            .try_take(key, |v| {
                assert_eq!(v, value.as_slice());
                Ok::<_, ()>(())
            })
            .unwrap()
            .unwrap();
        assert_eq!(bytes, value);
        if size >= 64 {
            assert_eq!(bytes.as_ptr(), ptr);
        }
        assert!(
            db.try_take::<()>(key, |_| panic!("missing"))
                .unwrap()
                .is_none()
        );
        db.put(key, &value, Some(Instant::now())).unwrap();
        assert!(
            db.try_take::<()>(key, |_| panic!("expired"))
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn borrowed_overwrites_reuse_capacity_at_both_ends_of_a_size_cycle() {
    for (low, high) in [
        (128, 129),
        (128, 128 + size_of::<usize>()),
        (4096, 4097),
        (16384, 16385),
        (16384, 16384 + size_of::<usize>()),
    ] {
        let db = ByteStore::new(1);
        let key = b"jitter";
        let small = vec![1; low];
        let large = vec![2; high];
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        db.set(key, &small);
        db.put(key, &large, Some(deadline)).unwrap();
        db.set(key, &small);
        db.put(key, &large, Some(deadline)).unwrap();
        let ptr = db.read(key, |v| v.unwrap().as_ptr());
        for _ in 0..8 {
            db.update_borrowed(key, |old| {
                let old = old.unwrap();
                assert_eq!(old.expires_at, Some(deadline));
                assert_eq!(old.value, &large);
                (Change::set(small.as_slice()), ())
            })
            .unwrap();
            db.read(key, |v| {
                assert_eq!(v.unwrap(), &small);
                assert_eq!(v.unwrap().as_ptr(), ptr);
            });
            db.put(key, &large, Some(deadline)).unwrap();
        }
        let owned = db.take(key).unwrap();
        assert_eq!(owned, large);
        assert_eq!(owned.as_ptr(), ptr);
        assert!(owned.capacity() - low <= (low / 4).min(4096));
    }
}

#[test]
fn a_wide_rebound_does_not_pin_the_old_length() {
    let db = ByteStore::new(1);
    let low = vec![1; 16384];
    let high = vec![2; 20480];
    for v in [&low, &high, &low] {
        db.set(b"limit", v);
    }
    let output = db.take(b"limit").unwrap();
    assert_eq!(output, low);
    assert_eq!(output.capacity(), low.len());
}
#[test]
fn two_upward_steps_can_share_one_rebound_buffer() {
    let db = ByteStore::new(1);
    let key = b"three";
    for len in [128, 129, 130, 128] {
        db.set(key, &[2; 130][..len]);
    }
    let ptr = db.read(key, |v| v.unwrap().as_ptr());
    for len in [129, 130, 128, 129, 130] {
        db.set(key, &[3; 130][..len]);
        db.read(key, |v| {
            let v = v.unwrap();
            assert_eq!(v.len(), len);
            assert_eq!(v.as_ptr(), ptr);
        });
    }
}

#[test]
fn borrowed_delete_checks_the_whole_batch_before_mutating() {
    let db = ByteStore::new(8);
    db.set(b"present", b"ok");
    db.put(b"due", b"old", Some(Instant::now())).unwrap();
    let invalid = [b"present".as_slice(); MAX_WRITE_KEYS + 1];
    assert!(db.remove_many_borrowed(&invalid).is_err());
    assert_eq!(db.get_owned(b"present").unwrap(), b"ok");
    assert_eq!(
        db.remove_many_borrowed(&[b"due", b"present", b"present", b"missing"])
            .unwrap(),
        1
    );
    assert_eq!(db.remove_many_borrowed(&[]).unwrap(), 0);
    let keys: Vec<_> = (0..MAX_WRITE_KEYS).map(|i| i.to_le_bytes()).collect();
    for key in &keys {
        db.set(key, b"v");
    }
    let views: Vec<_> = keys.iter().map(|k| k.as_slice()).collect();
    assert_eq!(db.remove_many_borrowed(&views).unwrap(), MAX_WRITE_KEYS);
}

#[test]
fn fixed_pair_and_bounded_batches_keep_last_input_and_clear_expiration() {
    for shards in [1, 128] {
        let db = ByteStore::new(shards);
        db.replace_many_slice(&[(b"dup", b"first"), (b"dup", b"last")])
            .unwrap();
        assert_eq!(db.take(b"dup").as_deref(), Some(b"last".as_slice()));

        let keys: Vec<_> = (0..17u8).map(|k| [k; 8]).collect();
        let values: Vec<_> = (0..64u8).map(|v| [v; 192]).collect();
        for count in [3, 8, 16, 17, 64] {
            for key in &keys {
                db.put(
                    key,
                    b"old",
                    Some(Instant::now() + std::time::Duration::from_secs(600)),
                )
                .unwrap();
            }
            db.replace_many(
                (0..count).map(|i| (keys[i % keys.len()].as_slice(), values[i].as_slice())),
            )
            .unwrap();
            for (idx, key) in keys.iter().enumerate().take(count) {
                let last = (idx..count).step_by(keys.len()).next_back().unwrap();
                assert_eq!(db.get_owned(key).as_deref(), Some(values[last].as_slice()));
                assert_eq!(db.expiration(key), Some(None));
            }
        }
        let snapshot: Vec<_> = keys.iter().map(|key| db.get_owned(key)).collect();
        let invalid = (0..65).map(|i| (keys[i % keys.len()].as_slice(), b"bad".as_slice()));
        assert_eq!(
            db.replace_many(invalid).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            keys.iter().map(|key| db.get_owned(key)).collect::<Vec<_>>(),
            snapshot
        );
    }
}

#[test]
fn sparse_future_deadlines_release_borrowers_before_maintenance() {
    use std::sync::mpsc;
    use std::time::Duration;

    let db = ByteStore::new(1);
    let future = Instant::now() + Duration::from_secs(86400);
    for i in 0..1024u32 {
        db.put(&i.to_be_bytes(), b"v", Some(future)).unwrap();
    }
    for i in 0..1023u32 {
        assert!(db.expire(&i.to_be_bytes(), None).unwrap());
    }
    let survivor = 1023u32.to_be_bytes();
    thread::scope(|scope| {
        let (ready, start) = mpsc::channel();
        let (done, receipt) = mpsc::channel();
        let store = &db;
        scope.spawn(move || {
            start.recv().unwrap();
            store.sweep().unwrap();
            done.send(()).unwrap();
        });
        db.read(&survivor, |borrow| {
            ready.send(()).unwrap();
            receipt.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(borrow, Some(&b"v"[..]));
        });
    });
    // The busy shard is retried on the next rotation. The published wake-up
    // is consumed by the following normal sweep, which restores the exact TTL.
    assert_eq!(
        db.shards[0].short_deadline.load(Ordering::Relaxed),
        db.tick(future)
    );
    db.sweep().unwrap();
    assert!(db.shards[0].short_deadline.load(Ordering::Relaxed) < db.tick(future));
    db.sweep().unwrap();
    assert_eq!(
        db.shards[0].short_deadline.load(Ordering::Relaxed),
        db.tick(future)
    );
    assert_eq!(db.expiration(&survivor), Some(Some(future)));
}

#[test]
fn recurring_long_key_expiry_cannot_starve_short_deadline_reclamation() {
    let db = ByteStore::new(1);
    let future = Instant::now() + std::time::Duration::from_secs(86400);
    for i in 0..1024u32 {
        db.put(&i.to_be_bytes(), b"x", Some(future)).unwrap();
    }
    for i in 1..1024u32 {
        assert!(db.expire(&i.to_be_bytes(), None).unwrap());
    }
    assert!(db.shards[0].table.write().reclaim_idle_deadlines());
    for _ in 0..2 {
        db.put(&[42; 17], b"long", Some(Instant::now())).unwrap();
        assert_eq!(db.sweep_budget(1).removed, 1);
    }
    assert!(!db.shards[0].table.write().reclaim_idle_deadlines());
    assert_eq!(db.expiration(&0u32.to_be_bytes()), Some(Some(future)));
}

#[test]
fn mass_expiry_schedules_reclamation_for_a_distant_survivor() {
    let db = ByteStore::new(1);
    let due = Instant::now();
    let future = due + std::time::Duration::from_secs(86400);
    for i in 0..1024u32 {
        db.put(&i.to_be_bytes(), b"x", Some(due)).unwrap();
    }
    let survivor = 1024u32.to_be_bytes();
    db.put(&survivor, b"x", Some(future)).unwrap();
    db.sweep().unwrap();
    assert!(db.shards[0].short_deadline.load(Ordering::Relaxed) < db.tick(future));
    assert_eq!(db.expiration(&survivor), Some(Some(future)));
    db.sweep().unwrap();
    assert_eq!(
        db.shards[0].short_deadline.load(Ordering::Relaxed),
        db.tick(future)
    );
    for i in 0..1024u32 {
        assert!(!db.contains_key(&i.to_be_bytes()));
    }
}

#[test]
fn shrinking_sparse_tables_preserves_heap_owners_and_deadlines() {
    let store = ByteStore::new(1);
    let at = Instant::now() + std::time::Duration::from_secs(3600);
    let keys: Vec<_> = (0..2048u32)
        .map(|i| {
            let mut key = i.to_be_bytes().to_vec();
            if i % 3 == 2 {
                key.resize(35, 0);
            }
            key
        })
        .collect();
    let payloads = [vec![1; 64], vec![2; 1024], vec![3; 100]];
    let survivors = &keys[..6];
    for (i, key) in keys.iter().enumerate() {
        store
            .put(key, &payloads[i % 3], (i % 2 == 1).then_some(at))
            .unwrap();
    }
    for key in &keys[6..] {
        assert!(store.delete(key).unwrap());
    }
    let addresses: Vec<_> = survivors
        .iter()
        .map(|key| store.read(key, |v| v.unwrap().as_ptr() as usize))
        .collect();
    store.shrink_to_fit();
    store.shrink_to_fit();
    for (i, key) in survivors.iter().enumerate() {
        assert_eq!(store.expiration(key), Some((i % 2 == 1).then_some(at)));
        store.read(key, |v| {
            let v = v.unwrap();
            assert_eq!(v, payloads[i % 3]);
            assert_eq!(v.as_ptr() as usize, addresses[i]);
        });
        assert_eq!(store.take(key).unwrap(), payloads[i % 3]);
    }
    store.shrink_to_fit();
    for (i, key) in keys.iter().enumerate() {
        assert!(!store.contains_key(key));
        store.set(key, &payloads[i % 3]);
    }
    for (i, key) in keys.iter().enumerate() {
        assert_eq!(store.get_owned(key).unwrap(), payloads[i % 3]);
    }
}

#[test]
fn remaining_ttl_preserves_expiration_across_key_and_value_representations() {
    use std::time::Duration;
    let db = ByteStore::new(1);
    for (k, v) in [
        (vec![], vec![]),
        (vec![1; 16], vec![2; 64]),
        (vec![3; 8], vec![4; 16384]),
        (vec![5; 32], vec![6; 257]),
    ] {
        assert_eq!(db.ttl(&k), None);
        db.set(&k, &v);
        assert_eq!(db.ttl(&k), Some(None));
        let end = Instant::now() + Duration::from_secs(60);
        db.put(&k, &v, Some(end)).unwrap();
        let before = Instant::now();
        let left = db.ttl(&k).unwrap().unwrap();
        let after = Instant::now();
        assert!(left <= end - before && left >= end - after);
        assert_eq!(db.expiration(&k), Some(Some(end)));
        db.put(&k, &v, Some(Instant::now())).unwrap();
        assert_eq!(db.ttl(&k), None);
        assert_eq!(db.take(&k), None);
    }
}

#[test]
fn equal_hashes_still_compare_the_whole_key() {
    let hash = ahash::RandomState::new();
    for (a, b) in [
        (b"12345678".as_slice(), b"12345679".as_slice()),
        (b"12345678".as_slice(), b"12345678\0".as_slice()),
        (
            b"a common long key ending-1".as_slice(),
            b"a common long key ending-2".as_slice(),
        ),
    ] {
        let mut t = Table::default();
        let h = 5;
        t.upsert(&hash, h, a, b"a", None);
        t.upsert(&hash, h, b, b"b", None);
        assert_eq!(t.read_at(h, a, Instant::now), Some(b"a".as_slice()));
        assert_eq!(t.read_at(h, b, Instant::now), Some(b"b".as_slice()));
        assert_eq!(
            t.take::<true>(h, a, |_| {})
                .0
                .map(|v| v.detached(a.len()))
                .as_deref(),
            Some(b"a".as_slice())
        );
        assert_eq!(t.read_at(h, b, Instant::now), Some(b"b".as_slice()));
    }
}

#[cfg(feature = "persistence")]
#[test]
fn journaled_exchange_keeps_the_precommit_predecessor_and_its_deadline_handle_is_recycled() {
    use std::time::Duration;
    for size in [2, 64, 4096] {
        let store = ByteStore::new(1);
        let val = vec![13; size];
        let until = Instant::now() + Duration::from_millis(15);
        store.put(b"k", &val, Some(until)).unwrap();
        let actual = store
            .exchange_committed(b"k", Change::set(vec![17; size]), |_, _| {
                std::thread::sleep(
                    until.saturating_duration_since(Instant::now()) + Duration::from_millis(1),
                );
                Ok(())
            })
            .unwrap();
        assert_eq!(actual, Some(val));
        store.sweep().unwrap();
        assert_eq!(store.ttl(b"k"), Some(None));
        assert_eq!(store.get_owned(b"k"), Some(vec![17; size]));
    }
}

#[test]
fn failed_field_commit_restores_all_bytes_and_the_original_deadline() {
    for (key, len) in [
        (&b"k"[..], 8),
        (b"k", 80),
        (b"k", 512),
        (b"0123456789abcdefghij", 512),
    ] {
        let db = ByteStore::new(1);
        let initial = vec![9; len];
        let at = Instant::now() + std::time::Duration::from_secs(60);
        db.put(key, &initial, Some(at)).unwrap();
        let address = db.read(key, |v| v.unwrap().as_ptr());
        for panic_in_commit in [false, true] {
            let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                db.edit_field(
                    key,
                    3,
                    |s: &mut [u8; 2]| {
                        *s = [23, 42];
                        Ok(())
                    },
                    |value, deadline, _| {
                        assert_eq!(&value[3..5], &[23, 42]);
                        assert_eq!(deadline, Some(at));
                        if panic_in_commit {
                            panic!("injected unwind")
                        }
                        Err(io::Error::other("injected failure"))
                    },
                )
            }));
            if panic_in_commit {
                assert!(attempt.is_err());
            } else {
                assert!(attempt.unwrap().is_err());
            }
            db.read(key, |v| {
                let v = v.unwrap();
                assert_eq!(v, initial);
                assert_eq!(v.as_ptr(), address);
            });
            assert_eq!(db.expiration(key), Some(Some(at)));
        }
    }
}

#[cfg(feature = "persistence")]
#[test]
fn checkpoint_guard_allows_readers_and_excludes_writers_and_other_checkpoints() {
    let db = ByteStore::new(4);
    db.with_locked_tables(|tables| {
        assert_eq!(tables.len(), 4);
        for shard in &db.shards {
            assert!(shard.table.try_read().is_some());
            assert!(shard.table.try_write().is_none());
            assert!(shard.table.try_upgradable_read().is_none());
        }
    });
    assert!(db.shards.iter().all(|s| s.table.try_write().is_some()));
}

#[test]
fn detached_small_values_release_large_packed_keys() {
    let db = ByteStore::new(1);
    let key = vec![0x9f; 131_071];
    let expected = [0x80, 0xff];
    db.set(&key, &expected);
    assert_eq!(db.try_take(&key, |_| Err(())), Err(()));
    let got = db.try_take(&key, |_| Ok::<_, ()>(())).unwrap().unwrap();
    assert_eq!(got, expected);
    assert!(got.capacity() < key.len());

    db.set(&key, &[]);
    let empty = db.insert(&key, &expected).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.capacity(), 0);

    let mut replacement = Vec::with_capacity(expected.len() + key.len());
    replacement.extend_from_slice(&expected);
    let old = db.insert_bytes(&key, replacement).unwrap();
    assert_eq!(old, expected);
    assert!(old.capacity() < key.len());
    let old = db.remove(&key).unwrap();
    assert_eq!(old, expected);
    assert!(old.capacity() < key.len());
    assert!(db.remove(&key).is_none());

    // Exactly one eighth qualifies. Larger payloads retain their whole allocation.
    for (width, n, detached) in [(4096, 1, false), (4097, 512, true), (4097, 513, false)] {
        let key = vec![0xa3; width];
        let value = vec![0xbc; n];
        db.set(&key, &value);
        let got = db.take(&key).unwrap();
        assert_eq!(got, value);
        assert_eq!(got.capacity() == n, detached);
    }
}

#[test]
fn snapshot_routes_across_bitmap_words_preserve_values_and_guards() {
    let db = ByteStore::new(256);
    let shards = [0, 63, 64, 127, 128, 191, 192, 255];
    let mut keys = [None; 8];
    for n in 0u64.. {
        let key = n.to_le_bytes();
        if let Some(i) = shards.iter().position(|&id| id == db.write_route(&key).1) {
            keys[i] = Some(key);
            if keys.iter().all(Option::is_some) {
                break;
            }
        }
    }
    let keys = keys.map(Option::unwrap);
    let order = [7, 0, 4, 2, 2, 6, 5, 1, 3];
    let query = order.map(|i| keys[i].as_slice());
    for (i, key) in keys.iter().enumerate() {
        match i {
            0 => db.set(key, &[]),
            1 => db.put(key, b"expired", Some(Instant::now())).unwrap(),
            2 => (),
            _ => db.set(key, key),
        }
    }
    db.read_many_dyn(&query, |values| {
        for (&i, value) in order.iter().zip(values) {
            let expected = match i {
                0 => Some([].as_slice()),
                1 | 2 => None,
                _ => Some(keys[i].as_slice()),
            };
            assert_eq!(*value, expected);
        }
        for id in shards {
            assert!(db.shards[id].table.try_write().is_none());
        }
        assert!(db.shards[42].table.try_write().is_some());
    })
    .unwrap();
    assert!(db.shards.iter().all(|s| s.table.try_write().is_some()));
}

#[test]
fn permanent_only_sweeps_preserve_the_position_for_the_first_deadline() {
    let store = ByteStore::new(4);
    assert_eq!(store.sweep_budget(3).shards, 3);
    assert_eq!(store.sweep_budget(0).shards, 0);
    let key = (0u64..)
        .map(u64::to_le_bytes)
        .find(|key| store.write_route(key).1 == 3)
        .unwrap();
    store.put(&key, b"first", Some(Instant::now())).unwrap();
    let stats = store.sweep_budget(1);
    assert_eq!((stats.shards, stats.removed), (1, 1));
    assert_eq!(store.resident_len(), 0);
}

thread_local! {
    static BEFORE_ENTRY_LOCK: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(all(feature = "persistence", target_os = "linux"))]
impl ByteStore {
    pub(crate) fn on_next_entry_lock(action: impl FnOnce() + 'static) {
        BEFORE_ENTRY_LOCK.set(Some(Box::new(action)));
    }
}

pub(super) fn before_entry_lock() {
    if let Some(publish) = BEFORE_ENTRY_LOCK.take() {
        publish();
    }
}

// Model a writer completing while a reader waits for its guard. Advance one
// clock tick so even a coarse clock distinguishes the two observation times.
fn publish_due_before_lock(write: impl FnOnce(Instant) + 'static) {
    BEFORE_ENTRY_LOCK.set(Some(Box::new(move || {
        let before = Instant::now();
        while Instant::now() == before {
            thread::yield_now();
        }
        write(Instant::now());
    })));
}

#[test]
fn ordinary_entry_and_deadline_reads_sample_under_the_guard() {
    let store = std::rc::Rc::new(ByteStore::new(1));
    let schedule = || {
        let writer = store.clone();
        publish_due_before_lock(move |at| writer.put(b"k", b"due", Some(at)).unwrap());
    };
    schedule();
    store.read_entry(b"k", |row| assert!(row.is_none()));
    schedule();
    assert_eq!(store.ttl(b"k"), None);
    schedule();
    assert_eq!(store.expiration(b"k"), None);
    assert_eq!(store.resident_len(), 0);

    let fixed = Instant::now();
    schedule();
    let deadline = store.read_entry_at(b"k", fixed, |row| row.unwrap().expires_at);
    assert_eq!(store.peek_expiration_at(b"k", fixed), Some(deadline));
    assert_eq!(store.resident_len(), 1);
    assert_eq!(store.ttl(b"k"), None);
}

#[cfg(feature = "persistence")]
#[test]
fn durable_entry_read_does_not_fix_time_before_the_inner_guard() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-entry-clock-{}", std::process::id()));
    let store = std::rc::Rc::new(crate::WriteStore::open_with_shards(&dir, 1)?);
    let writer = store.clone();
    publish_due_before_lock(move |at| writer.put(b"k", b"due", Some(at)).unwrap());
    store.read_entry(b"k", |row| assert!(row.is_none()))?;
    assert!(BEFORE_ENTRY_LOCK.take().is_none());
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[cfg(feature = "vector")]
#[test]
fn vector_reads_and_member_edits_recheck_expiry_under_the_guard() -> io::Result<()> {
    let store = std::rc::Rc::new(ByteStore::new(1));
    let db = crate::native::Native::new(store.as_ref());
    let schedule = || -> io::Result<()> {
        assert!(db.vadd(b"v", b"member", &[1., 0.])?);
        let writer = store.clone();
        publish_due_before_lock(move |at| assert!(writer.expire(b"v", Some(at)).unwrap()));
        Ok(())
    };
    schedule()?;
    assert_eq!(db.vcard(b"v")?, 0);
    schedule()?;
    assert_eq!(
        store.vec_vrem_with_wal(
            b"v",
            b"member",
            |_, _| panic!("expired member delta"),
            || panic!("expired key deletion"),
            |_| unreachable!(),
        )?,
        Some(false)
    );
    schedule()?;
    assert_eq!(
        store.vec_vsetattr_with_wal(
            b"v",
            b"member",
            b"{}",
            |_, _| panic!("expired attribute delta"),
            |_| unreachable!(),
        )?,
        Some(false)
    );
    assert_eq!(store.resident_len(), 0);
    Ok(())
}

#[test]
fn deadline_peek_tracks_expiry_across_storage_widths() {
    let store = ByteStore::new(4);
    let now = Instant::now();
    let at = now + std::time::Duration::from_secs(60);
    for (n, len) in [(3, 5), (8, 64), (12, 4096), (24, 128)] {
        let key = vec![42; n];
        assert_eq!(store.peek_expiration_at(&key, now), None);
        store.set(&key, b"permanent");
        assert_eq!(store.peek_expiration_at(&key, now), Some(None));
        #[cfg(feature = "key-watch")]
        let watches = store.watch_keys(&[&key]).unwrap();
        assert!(store.try_native_put(&key, &vec![1; len], Some(at)));
        #[cfg(feature = "key-watch")]
        assert!(!watches[0].unchanged_at(now));
        assert_eq!(store.peek_expiration_at(&key, now), Some(Some(at)));
        assert_eq!(store.peek_expiration_at(&key, at), None);
        // A future observation filters the row but must not retire it before real time.
        assert_eq!(store.expiration(&key), Some(Some(at)));
        assert!(store.try_native_put(&key, b"expired", Some(now)));
        assert_eq!(store.peek_expiration_at(&key, now), None);
        assert_eq!(store.expiration(&key), None);
    }
}

#[cfg(feature = "search")]
#[test]
fn single_native_removal_honors_watch_and_expiry_pause() {
    let store = ByteStore::new(4);
    for n in [3, 12, 24] {
        let k = vec![b'k'; n];
        let keys = [k.as_slice()];
        store.set(&k, &[5; 4096]);
        assert_eq!(store.remove_many_borrowed(&keys).unwrap(), 1);
        assert_eq!(store.remove_many_borrowed(&keys).unwrap(), 0);
        store.set(&k, b"live");
        let watches = store.watch_keys(&keys).unwrap();
        assert_eq!(store.remove_many_borrowed(&keys).unwrap(), 1);
        assert!(!watches[0].unchanged_at(Instant::now()));
        drop(watches);
        let at = Instant::now();
        store.put(&k, b"due", Some(at)).unwrap();
        store.set_expiry_pause(u64::MAX);
        assert_eq!(store.remove_many_borrowed(&keys).unwrap(), 0);
        assert_eq!(
            store.peek_expiration_at(&k, at - std::time::Duration::from_secs(1)),
            Some(Some(at))
        );
        store.set_expiry_pause(0);
        assert_eq!(store.remove_many_borrowed(&keys).unwrap(), 0);
        assert_eq!(
            store.peek_expiration_at(&k, at - std::time::Duration::from_secs(1)),
            None
        );
    }
}

#[test]
fn maintenance_reclaims_one_sparse_short_bank_per_tick_without_expiry() {
    let store = ByteStore::new(2);
    let mut keys = [Vec::new(), Vec::new()];
    for i in 0u64..2048 {
        let key = i.to_le_bytes();
        keys[store.write_route(&key).1].push(key);
        store.put(&key, b"x", None).unwrap();
    }
    let full = store.memory_usage();
    store.sweep_budget(2);
    assert_eq!(store.memory_usage().allocated_bytes, full.allocated_bytes);
    for key in keys[0].iter().chain(&keys[1][1..]) {
        store.delete(key).unwrap();
    }
    let before = store.memory_usage().allocated_bytes;
    store.sweep_budget(2);
    let first = store.memory_usage().allocated_bytes;
    store.sweep_budget(2);
    let second = store.memory_usage().allocated_bytes;
    assert!(before > first && first > second);
    assert_eq!(store.resident_len(), 1);
    store.read(&keys[1][0], |v| assert_eq!(v.unwrap(), b"x"));
    store.sweep_budget(2);
    assert_eq!(store.memory_usage().allocated_bytes, second);
}
