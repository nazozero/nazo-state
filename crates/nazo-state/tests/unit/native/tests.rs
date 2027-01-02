use super::*;
use std::time::{Duration, Instant};

#[test]
fn mget_preserves_mixed_rows_and_independent_owners() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    db.set(b"a", b"\xff\0")?;
    db.set(b"b", b"")?;
    db.hset(b"h", b"field", b"value")?;
    let keys: &[&[u8]] = &[b"a", b"h", b"b", b"x", b"a", b"h", b"b", b"x", b"a"];
    let mut owned = db.mget(keys)?;
    let rows = [Some(&b"\xff\0"[..]), None, Some(&b""[..]), None];
    db.mread(keys, |borrowed| {
        for (i, value) in borrowed.iter().enumerate() {
            assert_eq!(*value, rows[i % 4]);
            assert_eq!(owned[i].as_deref(), *value);
        }
    })?;
    assert_eq!(owned.len(), keys.len());
    owned[0].as_mut().unwrap().clear();
    assert_eq!(owned[8].as_deref(), rows[0]);
    assert_eq!(db.get(b"a")?.as_deref(), rows[0]);
    assert!(db.mget(&[])?.is_empty());
    Ok(())
}

#[test]
fn prepared_hash_import_replaces_values_and_deadlines() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    let fieldset = HashFieldset::prepare(&[b"z", b"", b"longer-name", b"\0"])?;
    assert!(HashFieldset::prepare(&[b"x", b"x"]).is_err());
    db.hset(b"h", b"old", b"v")?;
    db.backend()
        .native_expire(b"h", Some(Instant::now() + Duration::from_secs(60)))?;
    db.hfield_expire(
        b"h",
        &[b"old"],
        Some(db.backend().native_time_millis() + 60_000),
        HashExpireCondition::Always,
    )?;
    db.himport(b"h", Some(&fieldset), &[b"1", b"2", b"3", b"4"])?;
    assert_eq!(db.hlen(b"h")?, 4);
    assert_eq!(db.pttl(b"h")?, -1);
    assert_eq!(db.hget(b"h", b"old")?, None);
    assert_eq!(db.hget(b"h", b"\0")?.as_deref(), Some(b"4".as_slice()));
    assert_eq!(db.hget(b"h", b"")?.as_deref(), Some(b"2".as_slice()));
    assert!(db.himport(b"h", Some(&fieldset), &[b"short"]).is_err());
    assert_eq!(db.hlen(b"h")?, 4);
    db.set(b"wrong", b"string")?;
    assert!(
        db.himport(b"wrong", None, &[b"1"])
            .unwrap_err()
            .to_string()
            .starts_with("WRONGTYPE")
    );
    assert_eq!(
        db.himport(b"missing", None, &[b"1"])
            .unwrap_err()
            .to_string(),
        "no such fieldset"
    );
    let names: Vec<_> = (0..100)
        .map(|n| format!("field-{n}").into_bytes())
        .collect();
    let fields: Vec<_> = names.iter().map(Vec::as_slice).collect();
    let fieldset = HashFieldset::prepare(&fields)?;
    db.himport(b"indexed", Some(&fieldset), &fields)?;
    for field in fields {
        assert_eq!(db.hget(b"indexed", field)?.as_deref(), Some(field));
    }
    Ok(())
}

#[test]
fn hash_field_deadlines_preserve_other_fields_and_clear_on_overwrite() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    let deadline = db.backend().native_time_millis() + 60_000;
    db.hset_multiple(b"h", &[(b"a", b"1"), (b"b", b"2")])?;
    assert_eq!(
        db.hfield_expire(
            b"h",
            &[b"a", b"absent"],
            Some(deadline),
            HashExpireCondition::Nx
        )?,
        [1, -2]
    );
    assert_eq!(
        db.hfield_ttls(b"h", &[b"a", b"b"], true, false)?,
        [deadline as i64, -1]
    );
    assert_eq!(
        db.hfield_expire(
            b"h",
            &[b"a", b"b"],
            Some(deadline - 1),
            HashExpireCondition::Gt
        )?,
        [0, 0]
    );
    assert_eq!(
        db.hfield_expire(
            b"h",
            &[b"a", b"b"],
            Some(deadline - 1),
            HashExpireCondition::Lt
        )?,
        [1, 1]
    );
    db.htransform(b"h", b"a", |_| Ok((b"3".to_vec(), ())))?;
    assert_eq!(
        db.hfield_ttls(b"h", &[b"a"], true, false)?,
        [deadline as i64 - 1]
    );
    assert_eq!(db.hset(b"h", b"a", b"4")?, 0);
    assert_eq!(
        db.hfield_ttls(b"h", &[b"a", b"b"], true, false)?,
        [-1, deadline as i64 - 1]
    );
    assert!(!db.hset_ex(
        b"h",
        &[(b"a", b"5"), (b"missing", b"6")],
        HashCondition::AllExist,
        HashDeadline::Persist
    )?);
    assert_eq!(db.hget(b"h", b"a")?.as_deref(), Some(b"4".as_slice()));
    assert_eq!(
        db.hget_edit(b"h", &[b"a", b"a", b"b"], HashDeadline::At(0), false)?,
        [Some(b"4".to_vec()), None, Some(b"2".to_vec())]
    );
    assert!(!db.exists(b"h")?);
    Ok(())
}

#[test]
fn hash_passive_expiration_follows_lookup_and_overwrite_semantics() -> io::Result<()> {
    let raw = ByteStore::new(2);
    let past = 1u64.to_le_bytes();
    let encoded = ordered::write(b'e', 1, [[b"field".as_slice(), b"value", &past]])?;
    let value = match encoded {
        Change::Put { value, .. } => value,
        _ => unreachable!(),
    };
    raw.put(
        b"gone",
        &value,
        Some(Instant::now() + Duration::from_secs(60)),
    )?;
    assert!(raw.contains_key(b"gone"));
    let db = Native::new(&raw);
    assert!(db.exists(b"gone")?);
    assert_eq!(db.key_type(b"gone")?, "hash");
    assert!(db.get(b"gone").is_err());
    assert_eq!(db.hlen(b"gone")?, 1);
    assert!(db.hgetall(b"gone")?.is_empty());
    assert!(raw.contains_key(b"gone"));
    assert_eq!(db.hset(b"gone", b"field", b"new")?, 0);
    assert!(db.pttl(b"gone")? > 0);
    raw.put(
        b"gone",
        &value,
        Some(Instant::now() + Duration::from_secs(60)),
    )?;
    assert_eq!(db.hget(b"gone", b"field")?, None);
    assert_eq!(db.key_type(b"gone")?, "none");
    assert_eq!(db.pttl(b"gone")?, -2);
    assert!(!raw.contains_key(b"gone"));
    raw.put(
        b"gone",
        &value,
        Some(Instant::now() + Duration::from_secs(60)),
    )?;
    assert!(db.hset_nx(b"gone", b"field", b"new")?);
    assert_eq!(db.pttl(b"gone")?, -1);
    raw.put(
        b"gone",
        &value,
        Some(Instant::now() + Duration::from_secs(60)),
    )?;
    db.hpurge_expired(b"gone")?;
    assert_eq!(db.rpush(b"gone", &[b"list"])?, 1);
    assert_eq!(db.pttl(b"gone")?, -1);
    assert_eq!(db.lpop(b"gone")?.as_deref(), Some(b"list".as_slice()));
    Ok(())
}

#[test]
fn hash_active_expiration_rechecks_signals_and_respects_controls() -> io::Result<()> {
    let raw = ByteStore::new(2);
    let db = Native::new(&raw);
    let past = 1u64.to_le_bytes();
    let permanent = 0u64.to_le_bytes();
    let encode = || {
        ordered::write(
            b'e',
            2,
            [
                [b"a".as_slice(), b"1", &past],
                [b"b".as_slice(), b"2", &permanent],
            ],
        )
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    raw.native_update(b"h", |_| {
        let mut change = encode().unwrap();
        if let Change::Put { expires_at, .. } = &mut change {
            *expires_at = Some(deadline);
        }
        (change, ())
    })?;
    assert_eq!(db.hlen(b"h")?, 2);
    raw.native_set_active_expiry(false);
    assert_eq!(db.sweep_expired_fields(8)?, 0);
    assert_eq!(db.hlen(b"h")?, 2);
    raw.native_set_active_expiry(true);
    assert_eq!(db.sweep_expired_fields(8)?, 1);
    assert_eq!(db.hlen(b"h")?, 1);
    assert_eq!(raw.expiration(b"h"), Some(Some(deadline)));
    db.hfield_expire(
        b"h",
        &[b"b"],
        Some(raw.native_time_millis() + 60_000),
        HashExpireCondition::Always,
    )?;
    db.sweep_expired_fields(8)?;
    // Renew the compact timestamp after the original wakeup has been queued.
    let earlier = raw.native_time_millis() + 30_000;
    assert_eq!(
        db.hfield_expire(b"h", &[b"b"], Some(earlier), HashExpireCondition::Lt)?,
        [1]
    );
    assert_eq!(
        db.hfield_ttls(b"h", &[b"b"], true, false)?,
        [earlier as i64]
    );
    assert_eq!(raw.expiration(b"h"), Some(Some(deadline)));
    db.sweep_expired_fields(8)?;
    raw.set(b"h", b"ordinary replacement");
    assert_eq!(db.sweep_expired_fields(8)?, 1);
    assert_eq!(
        db.get(b"h")?.as_deref(),
        Some(b"ordinary replacement".as_slice())
    );
    #[cfg(feature = "replication")]
    {
        raw.native_update(b"replica", |_| (encode().unwrap(), ()))?;
        raw.native_set_replica_mode(true);
        assert_eq!(db.hget(b"replica", b"a")?, None);
        assert_eq!(db.hlen(b"replica")?, 2);
        assert_eq!(db.sweep_expired_fields(8)?, 0);
        raw.native_set_replica_mode(false);
        db.sweep_expired_fields(8)?;
        assert_eq!(db.hlen(b"replica")?, 1);
    }
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn hash_active_expiration_rebuilds_and_reopens_sync_cleanup() -> io::Result<()> {
    let directory = std::env::temp_dir().join(format!(
        "nazo-hfe-recovery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    drop(crate::WriteStore::open_with_shards(&directory, 2)?);
    {
        let store = crate::PersistentStore::<true>::open_with_shards(&directory, 2)?;
        let db = Native::new(&store);
        db.hset_multiple(b"h", &[(b"short", b"1"), (b"long", b"2")])?;
        let expired = 1u64.to_le_bytes();
        let permanent = 0u64.to_le_bytes();
        let change = ordered::write(
            b'e',
            2,
            [
                [b"long".as_slice(), b"2", &permanent],
                [b"short".as_slice(), b"1", &expired],
            ],
        )?;
        store.native_update(b"h", |_| (change, ()))?;
    }
    {
        let store = crate::PersistentStore::<true>::open_with_shards(&directory, 2)?;
        let db = Native::new(&store);
        assert_eq!(db.hlen(b"h")?, 2);
        db.sweep_expired_fields(8)?;
        assert_eq!(db.hlen(b"h")?, 1);
    }
    {
        let store = crate::PersistentStore::<true>::open_with_shards(&directory, 2)?;
        let db = Native::new(&store);
        assert_eq!(db.hlen(b"h")?, 1);
        assert_eq!(db.hget(b"h", b"long")?.as_deref(), Some(b"2".as_slice()));
    }
    std::fs::remove_dir_all(directory)
}

#[test]
fn client_pause_preserves_expired_fields_until_resume_without_changing_controls() -> io::Result<()>
{
    let raw = ByteStore::new(2);
    let db = Native::new(&raw);
    let expired = 1u64.to_le_bytes();
    let permanent = 0u64.to_le_bytes();
    let value = ordered::write(
        b'e',
        2,
        [
            [b"a".as_slice(), b"expired", &expired],
            [b"b".as_slice(), b"retained", &permanent],
        ],
    )?;
    raw.native_update(b"h", |_| (value, ()))?;
    raw.native_set_expiry_pause(raw.native_time_millis() + 60_000);
    assert!(!raw.native_active_expiry_enabled());
    assert!(!raw.native_lazy_expiry_enabled());
    assert_eq!(db.hget(b"h", b"a")?, None);
    assert_eq!(db.hlen(b"h")?, 2);
    assert_eq!(db.sweep_expired_fields(8)?, 0);
    raw.native_set_expiry_pause(0);
    assert!(raw.native_active_expiry_enabled());
    assert!(raw.native_lazy_expiry_enabled());
    assert_eq!(db.sweep_expired_fields(8)?, 1);
    assert_eq!(db.hlen(b"h")?, 1);
    raw.native_set_active_expiry(false);
    raw.native_set_expiry_pause(raw.native_time_millis() + 60_000);
    raw.native_set_expiry_pause(0);
    assert!(!raw.native_active_expiry_enabled());
    #[cfg(feature = "replication")]
    {
        raw.native_set_replica_mode(true);
        raw.native_set_expiry_pause(raw.native_time_millis() + 60_000);
        raw.native_set_expiry_pause(0);
        assert!(!raw.native_lazy_expiry_enabled());
    }
    Ok(())
}

#[test]
fn byte_strings_are_disjoint_from_every_collection_tag() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    for second in 0..=255u8 {
        for raw in [&[ESC, second, 0, 9][..], &[second], &[]] {
            assert_eq!(decode_string(&encode_string(raw))?, raw);
            db.set(b"key", raw)?;
            assert_eq!(db.key_type(b"key")?, "string");
            assert_eq!(db.get(b"key")?.as_deref(), Some(raw));
            assert!(
                db.sadd(b"key", &[b"x"])
                    .unwrap_err()
                    .to_string()
                    .starts_with("WRONGTYPE")
            );
        }
    }
    for i in 0..8 {
        db.setbit(b"bits", i, true)?;
    }
    assert_eq!(db.get(b"bits")?, Some(vec![ESC]));
    assert_eq!(db.bitcount(b"bits")?, 8);
    assert!(db.setbit(b"bits", 0, false)?);
    assert_eq!(db.get(b"bits")?, Some(vec![0x7f]));
    assert!(!db.setbit(b"bits", 16, false)?);
    assert_eq!(db.get(b"bits")?, Some(vec![0x7f, 0, 0]));
    assert!(db.setbit(b"bits", u64::MAX, false).is_err());
    Ok(())
}

#[test]
fn collection_mutations_preserve_deadlines_and_delete_empty_aggregates() -> io::Result<()> {
    let raw = ByteStore::new(1);
    let db = Native::new(&raw);
    assert_eq!(
        db.hset_multiple(b"h", &[(b"a", b"1"), (b"a", b"2"), (b"b", b"3")])?,
        2
    );
    let due = Instant::now() + Duration::from_secs(60);
    raw.expire(b"h", Some(due))?;
    assert_eq!(db.hset(b"h", b"a", b"second")?, 0);
    assert_eq!(raw.expiration(b"h"), Some(Some(due)));
    assert_eq!(db.hget(b"h", b"a")?, Some(b"second".to_vec()));
    assert_eq!(db.hlen(b"h")?, 2);
    assert!(db.hexists(b"h", b"b")?);
    assert!(db.get(b"h").is_err());
    assert!(db.getbit(b"h", 8).is_err());
    assert!(db.zadd(b"h", b"x", 1.).is_err());
    assert_eq!(db.hdel(b"h", &[b"a", b"a", b"missing", b"b"])?, 2);
    assert!(!db.exists(b"h")?);
    assert_eq!(db.sadd(b"s", &[b"z", b"a", b"z"])?, 2);
    assert!(db.sismember(b"s", b"a")?);
    assert_eq!(db.srem(b"s", &[b"z", b"z", b"a"])?, 2);
    assert!(!db.exists(b"s")?);
    db.rpush(b"l", &[b"tail"])?;
    db.lpush(b"l", &[b"second", b"first"])?;
    assert_eq!(
        db.lrange(b"l", -2, -1)?,
        [b"second".to_vec(), b"tail".to_vec()]
    );
    assert!(db.lrange(b"l", 0, -10)?.is_empty());
    assert_eq!(db.lpop(b"l")?, Some(b"first".to_vec()));
    assert_eq!(db.rpop(b"l")?, Some(b"tail".to_vec()));
    assert_eq!(db.rpop(b"l")?, Some(b"second".to_vec()));
    assert!(!db.exists(b"l")?);
    Ok(())
}

#[test]
fn scores_use_numeric_then_binary_order_and_reject_nan_atomically() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    let key = b"z";
    assert_eq!(
        db.zadd_multiple(
            key,
            &[
                (0., b"b"),
                (-0., b"a"),
                (f64::NEG_INFINITY, b"-"),
                (f64::INFINITY, b"+")
            ]
        )?,
        4
    );
    assert_eq!(
        db.zrange(key, 0, -1)?,
        [b"-".to_vec(), b"a".to_vec(), b"b".to_vec(), b"+".to_vec()]
    );
    assert!(
        db.zadd_multiple(key, &[(3., b"a"), (f64::NAN, b"bad")])
            .is_err()
    );
    assert_eq!(db.zscore(key, b"a")?, Some(0.));
    assert_eq!(
        db.zadd_multiple(key, &[(1., b"x"), (2., b"x"), (2., b"b")])?,
        1
    );
    assert_eq!(
        db.zrange_withscores(key, -3, -2)?,
        [(b"b".to_vec(), 2.), (b"x".to_vec(), 2.)]
    );
    assert_eq!(db.zrem(key, &[b"x", b"+", b"-", b"a", b"b"])?, 5);
    assert!(!db.exists(key)?);
    Ok(())
}

#[test]
fn hash_pages_match_live_ranks_across_encodings_and_leaf_boundaries() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let names: Vec<_> = (0..640u32).map(u32::to_be_bytes).collect();
    let large = vec![0x7f; 70_000];
    for (count, timed, mixed) in [
        (8, false, false),
        (64, true, false),
        (640, false, false),
        (640, false, true),
        (640, true, true),
    ] {
        let fields = names[..count].iter().enumerate().map(|(i, name)| {
            let value = if mixed && i == 129 {
                large.as_slice()
            } else {
                name.as_slice()
            };
            (name.as_slice(), value, (timed && i % 3 == 2).then_some(1))
        });
        let hash = encode_hash_expirations(fields)?;
        store.native_update(b"h", |_| (hash, ()))?;
        db.hset(b"h", &names[0], &names[0])?;
        assert_eq!(
            store.native_set_read(b"h", |v| Ok(matches!(v, SetView::Hash(_))))?,
            count == 640
        );
        let all = db.hgetall(b"h")?;
        assert_eq!(all.len(), count - if timed { count / 3 } else { 0 });
        for page in [
            0..0,
            0..10,
            121..133,
            250..520,
            639..usize::MAX,
            usize::MAX..usize::MAX,
            0..usize::MAX,
        ] {
            let mut next = page.start.min(all.len());
            let total = db.visit_hash_page(b"h", page.clone(), |k, v| {
                assert_eq!((k, v), (all[next].0.as_slice(), all[next].1.as_slice()));
                next += 1;
                Ok(())
            })?;
            assert_eq!(next, page.end.min(all.len()));
            assert_eq!(total, all.len());
        }
        let failed = db.visit_hash_page(b"h", 2..3, |_, _| Err(io::ErrorKind::Interrupted.into()));
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
    let fields = [(b"a".as_slice(), b"v".as_slice(), None), (b"b", b"w", None)];
    let Change::Put { mut value, .. } = encode_hash_expirations(fields)? else {
        panic!()
    };
    value.pop();
    store.set(b"h", &value);
    let mut seen = 0;
    let result = db.visit_hash_page(b"h", 0..1, |_, _| {
        seen += 1;
        Ok(())
    });
    assert_eq!(seen, 1);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(db.visit_hash_page(b"h", 0..0, |_, _| Ok(())).is_err());
    Ok(())
}

#[test]
fn array_deletes_count_unique_positions_and_keep_misses_unchanged() -> io::Result<()> {
    let raw = ByteStore::new(1);
    let db = Native::new(&raw);
    db.arset(b"a", 10, &[b"a", b"b", b"c", b"d", b"e"])?;
    #[cfg(feature = "key-watch")]
    let watch = raw.watch_keys(&[b"a"])?;
    assert_eq!(db.ardel(b"a", &[0, 1, 1])?, 0);
    assert_eq!(db.ardelrange(b"a", &[(2, 7), (8, 9)])?, 0);
    #[cfg(feature = "key-watch")]
    assert!(watch[0].unchanged_at(Instant::now()));
    assert_eq!(db.ardel(b"a", &[10, 10, u64::MAX])?, 1);
    assert_eq!(db.ardelrange(b"a", &[(12, 11), (12, 13)])?, 3);
    assert!(raw.contains_key(b"a"));
    assert_eq!(db.ardelrange(b"a", &[(13, 14)])?, 1);
    assert!(!raw.contains_key(b"a"));
    Ok(())
}

#[test]
fn stream_id_order_ranges_and_empty_stream_high_water_mark() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    let fields: &[(&[u8], &[u8])] = &[(b"f", b"one"), (b"f", b"two")];
    assert!(db.xadd(b"x", b"0-0", fields).is_err());
    assert!(!db.exists(b"x")?);
    assert_eq!(db.xadd(b"x", b"0-*", fields)?, b"0-1");
    assert_eq!(db.xadd(b"x", b"1", fields)?, b"1-0");
    assert_eq!(db.xadd(b"x", b"1-*", fields)?, b"1-1");
    assert_eq!(db.xrange(b"x", b"1", b"1", None)?.len(), 2);
    let range = db.xrange(b"x", b"(1-0", b"+", Some(1))?;
    assert_eq!(range[0].0, b"1-1");
    assert_eq!(
        range[0].1,
        [
            (b"f".to_vec(), b"one".to_vec()),
            (b"f".to_vec(), b"two".to_vec())
        ]
    );
    assert_eq!(db.xrange(b"x", b"+1", b"+1", None)?.len(), 2);
    assert!(
        db.xrange(
            b"x",
            b"(18446744073709551615-18446744073709551615",
            b"+",
            None
        )
        .is_err()
    );
    assert!(db.xrange(b"x", b"-", b"(0-0", None).is_err());
    assert!(db.xsetid(b"x", b"1-0", None, None).is_err());
    assert_eq!(db.xdel(b"x", &[b"0-1", b"1", b"1", b"1-1"])?, 3);
    assert_eq!(db.key_type(b"x")?, "stream");
    assert_eq!(db.xlen(b"x")?, 0);
    assert!(db.xadd(b"x", b"1-0", fields).is_err());
    assert_eq!(db.xadd(b"x", b"1-*", fields)?, b"1-2");
    db.xadd(b"x", b"18446744073709551615-18446744073709551615", fields)?;
    db.xsetid(
        b"x",
        b"18446744073709551615-18446744073709551615",
        None,
        None,
    )?;
    assert!(db.xadd(b"x", b"*", fields).is_err());
    assert_eq!(db.xlen(b"x")?, 2);
    Ok(())
}

#[test]
fn concurrent_collection_updates_linearize_under_the_existing_guard() {
    let db = Native::new(ByteStore::new(4));
    std::thread::scope(|scope| {
        for id in 0..4 {
            let db = &db;
            scope.spawn(move || {
                for i in 0..100u8 {
                    db.sadd(b"shared", &[&[id, i]]).unwrap();
                }
            });
        }
    });
    assert_eq!(db.scard(b"shared").unwrap(), 400);
}

#[cfg(feature = "persistence")]
#[test]
fn packed_types_and_string_escapes_survive_wal_and_checkpoint() -> io::Result<()> {
    use crate::DurableStore;
    let temp = std::env::temp_dir().join(format!("nazo-native-families-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    let open = || DurableStore::open_with_shards(&temp, 4).map(Native::new);
    let indexed: Vec<_> = (0..96u8).map(|i| [i, 0]).collect();
    let fields: Vec<_> = indexed
        .iter()
        .map(|key| (&key[..], &b"value"[..]))
        .collect();
    let members: Vec<_> = indexed.iter().map(|key| &key[..]).collect();
    {
        let db = open()?;
        db.set(b"str", &[ESC, b'h'])?;
        db.hset(b"h", b"\0", b"\0v")?;
        db.rpush(b"l", &[b"a", b"b"])?;
        db.sadd(b"s", &[b"s"])?;
        db.zadd(b"z", b"z", -42.25)?;
        db.xadd(b"x", b"24-2", &[(b"f", b"v")])?;
        db.setbit(b"b", 8, true)?;
        assert_eq!(db.hset_multiple(b"indexed-h", &fields)?, fields.len());
        assert_eq!(db.hset(b"indexed-h", &indexed[31], b"changed")?, 0);
        assert_eq!(db.sadd(b"indexed-s", &members)?, members.len());
        assert_eq!(db.srem(b"indexed-s", &[&indexed[16]])?, 1);
    }
    for i in 0..2 {
        let db = open()?;
        assert_eq!(db.get(b"str")?, Some(vec![ESC, b'h']));
        assert_eq!(db.hget(b"h", b"\0")?, Some(b"\0v".to_vec()));
        assert_eq!(db.llen(b"l")?, 2);
        assert!(db.sismember(b"s", b"s")?);
        assert_eq!(db.zscore(b"z", b"z")?, Some(-42.25));
        assert_eq!(db.xrange(b"x", b"-", b"+", None)?[0].0, b"24-2");
        assert!(db.getbit(b"b", 8)?);
        assert_eq!(
            db.hget(b"indexed-h", &indexed[31])?.as_deref(),
            Some(b"changed".as_slice())
        );
        assert!(db.sismember(b"indexed-s", &indexed[95])?);
        assert!(!db.sismember(b"indexed-s", &indexed[16])?);
        if i == 0 {
            db.backend().checkpoint()?;
        }
    }
    std::fs::remove_dir_all(temp)
}

#[test]
fn bounded_replies_abort_before_mutation_and_visitors_stop_early() -> io::Result<()> {
    let db = Native::new(ByteStore::new(2));
    db.rpush(b"l", &[b"large", b"other"])?;
    assert!(db.lpop_bounded(b"l", 2).is_err());
    assert!(db.rpop_bounded(b"l", 2).is_err());
    assert_eq!(db.llen(b"l")?, 2);
    let mut reads = 0;
    assert!(
        db.visit_lrange(b"l", 0, -1, |_| {
            reads += 1;
            Err(io::Error::other("stop"))
        })
        .is_err()
    );
    assert_eq!(reads, 1);
    db.set(b"large", &[ESC; 64])?;
    assert!(db.setbit_bounded(b"large", 0, true, 8)?);
    assert!(db.setbit_bounded(b"large", 0, false, 8).is_err());
    assert!(db.setbit_bounded(b"unseen", 64, false, 8).is_err());
    assert!(!db.exists(b"unseen")?);
    assert_eq!(db.get(b"large")?, Some(vec![ESC; 64]));
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn write_store_reopens_with_the_same_native_schema_in_sync_mode() -> io::Result<()> {
    let temp = std::env::temp_dir().join(format!("nazo-native-cross-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    {
        let store = crate::WriteStore::open_with_shards(&temp, 4)?;
        let db = crate::Keyspace::select(&store, 9999);
        db.mset(&[(b"b", b"old"), (b"a", b"one"), (b"b", b"\xffnew")])?;
        assert_eq!(
            db.mget(&[b"b", b"b", b"a"])?,
            [
                Some(b"\xffnew".to_vec()),
                Some(b"\xffnew".to_vec()),
                Some(b"one".to_vec())
            ]
        );
        db.hset(b"h", b"f", b"v")?;
        assert!(
            db.backend()
                .native_expire(b"h", Some(Instant::now() + Duration::from_secs(180)))?
        );
        assert!(db.backend().native_expire(b"h", None)?);
        assert!(!db.backend().native_expire(b"h", None)?);
    }
    let store = crate::DurableStore::open_with_shards(&temp, 4)?;
    let db = crate::Keyspace::select(store, 9999);
    assert_eq!(db.hget(b"h", b"f")?, Some(b"v".to_vec()));
    assert_eq!(db.get(b"b")?, Some(b"\xffnew".to_vec()));
    drop(db);
    std::fs::remove_dir_all(temp)
}

#[test]
fn nonblocking_xread_snapshots_streams_in_request_order() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    for key in [b"a", b"b"] {
        for id in [b"5-0", b"5-1"] {
            db.xadd(key, id, &[(b"f", key), (b"f", b"\xff")])?;
        }
    }
    let keys: &[&[u8]] = &[b"b", b"absent", b"a", b"a"];
    let rows = db.xread_options(keys, &[b"5", b"0", b"$", b"0"], Some(1))?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        (b"b".to_vec(), db.xrange(b"b", b"5-1", b"+", None)?)
    );
    assert_eq!(
        rows[1],
        (b"a".to_vec(), db.xrange(b"a", b"-", b"+", Some(1))?)
    );
    assert!(db.xread(&[b"a", b"missing"], &[b"5-1", b"$"])?.is_empty());
    assert_eq!(db.xread(&[b"a"], &[b"+"])?[0].1[0].0, b"5-1");
    db.xdel(b"a", &[b"5-1"])?;
    assert_eq!(
        db.xread_options(&[b"a", b"b"], &[b"+", b"0"], Some(1))?,
        vec![
            (b"a".to_vec(), db.xrange(b"a", b"5-0", b"5-0", None)?),
            (b"b".to_vec(), db.xrange(b"b", b"5-0", b"5-0", None)?),
        ],
    );
    assert!(db.xadd(b"a", b"5-1", &[(b"f", b"old")]).is_err());
    db.xdel(b"a", &[b"5-0"])?;
    assert!(db.xread(&[b"a"], &[b"+"])?.is_empty());
    db.set(b"bad", b"string")?;
    assert!(
        db.visit_xread(&[b"a", b"bad"], &[b"0", b"$"], None, |_, _| panic!(
            "partial result before WRONGTYPE"
        ))
        .unwrap_err()
        .to_string()
        .starts_with("WRONGTYPE")
    );
    assert!(db.xread(&[b"a"], &[b"0", b"1"]).is_err());
    Ok(())
}

#[test]
fn ordered_collections_cross_index_boundary_with_binary_items_and_repeated_writes() -> io::Result<()>
{
    let db = Native::new(ByteStore::new(4));
    let names: Vec<[u8; 2]> = (0..70).map(|i| [i * 3, 0xff]).collect();
    let fields: Vec<_> = names.iter().map(|key| (&key[..], &b"old"[..])).collect();
    let members: Vec<_> = names.iter().map(|key| &key[..]).collect();

    assert_eq!(db.hset_multiple(b"h", &fields[..63])?, 63);
    assert_eq!(db.hset(b"h", &names[63], b"old")?, 1);
    assert_eq!(db.hset_multiple(b"h", &fields[64..])?, 6);
    assert_eq!(db.sadd(b"s", &members[..63])?, 63);
    assert_eq!(db.sadd(b"s", &[&names[63]])?, 1);
    assert_eq!(db.sadd(b"s", &members[64..])?, 6);
    assert_eq!(db.key_type(b"h")?, "hash");
    assert_eq!(db.key_type(b"s")?, "set");

    for name in &names {
        assert_eq!(db.hget(b"h", name)?.as_deref(), Some(b"old".as_slice()));
        assert!(db.sismember(b"s", name)?);
    }
    for name in [&[0][..], &[2][..], &[0xff][..]] {
        assert_eq!(db.hget(b"h", name)?, None);
        assert!(!db.sismember(b"s", name)?);
        assert_eq!(db.hset(b"h", name, b"new")?, 1);
        assert_eq!(db.sadd(b"s", &[name])?, 1);
        assert_eq!(db.hget(b"h", name)?.as_deref(), Some(b"new".as_slice()));
        assert!(db.sismember(b"s", name)?);
        assert_eq!(db.hdel(b"h", &[name])?, 1);
        assert_eq!(db.srem(b"s", &[name])?, 1);
    }
    assert_eq!(db.hset(b"h", &names[16], b"longer")?, 0);
    assert_eq!(db.hset(b"h", &names[16], b"longer")?, 0);
    assert_eq!(db.sadd(b"s", &[&names[16]])?, 0);
    assert_eq!(db.hdel(b"h", &members[63..])?, 7);
    assert_eq!(db.srem(b"s", &members[63..])?, 7);
    assert_eq!(db.hlen(b"h")?, 63);
    assert_eq!(db.scard(b"s")?, 63);
    assert_eq!(
        db.hget(b"h", &names[16])?.as_deref(),
        Some(b"longer".as_slice())
    );
    assert!(!db.sismember(b"s", &names[63])?);
    Ok(())
}

#[test]
fn stream_delete_keeps_disjoint_runs_in_order() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    let ids: Vec<_> = (1..=24).map(|i| format!("{i}-0").into_bytes()).collect();
    for id in &ids {
        db.xadd(b"x", id, &[(b"f", id)])?;
    }
    let removed = [0, 2, 5, 8, 11, 14, 17, 20, 23];
    let mut requests: Vec<_> = removed
        .iter()
        .rev()
        .map(|&i: &usize| ids[i].as_slice())
        .collect();
    requests.extend([b"3-0".as_slice(), b"100-0"]);
    assert_eq!(db.xdel(b"x", &requests)?, removed.len());
    assert_eq!(db.xdel(b"x", &requests)?, 0);
    let expected: Vec<_> = ids
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !removed.contains(i))
        .map(|(_, id)| (id.clone(), vec![(b"f".to_vec(), id)]))
        .collect();
    assert_eq!(db.xrange(b"x", b"-", b"+", None)?, expected);
    assert!(db.xadd(b"x", b"24-0", &[(b"f", b"v")]).is_err());
    Ok(())
}

#[test]
fn list_batch_pop_preserves_state_on_reply_rejection() {
    let db = Native::new(ByteStore::new(2));
    db.rpush(b"k", &[b"one", b"two", b"three"]).unwrap();
    // First item fits, but the second item would exceed the total budget.
    assert!(db.lmpop_bounded(b"k", false, 2, 5, 70).is_err());
    assert_eq!(db.llen(b"k").unwrap(), 3);
    assert_eq!(
        db.lindex(b"k", -1).unwrap().as_deref(),
        Some(b"three".as_slice())
    );
    assert_eq!(
        db.lmpop_bounded(b"k", false, 2, 5, 72).unwrap(),
        [b"three".to_vec(), b"two".to_vec()]
    );
    assert_eq!(
        db.lmpop_bounded(b"k", true, 2, 5, 72).unwrap(),
        [b"one".to_vec()]
    );
    assert_eq!(db.llen(b"k").unwrap(), 0);
}

#[test]
fn getdel_transfers_strings_after_validation() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    for key in [b"k".as_slice(), &[7; 16], &[9; 120]] {
        for value in [b"".as_slice(), b"\xff\0x", &[4; 64], &[5; 16384]] {
            db.set(key, value)?;
            assert_eq!(db.getdel(key)?.as_deref(), Some(value));
            assert_eq!(db.getdel(key)?, None);
            assert_eq!(store.memory_usage().keys, 0);
            assert_eq!(store.memory_usage().payload_bytes, 0);
        }
    }
    let key = b"owned";
    db.set(key, &[42; 16384])?;
    let owner = store.read(key, |v| v.unwrap().as_ptr());
    let value = db.getdel(key)?.unwrap();
    assert_eq!(owner, value.as_ptr());
    assert_eq!(value, [42; 16384]);
    db.hset(b"h", b"f", b"v")?;
    assert!(db.getdel(b"h").is_err());
    assert_eq!(db.hget(b"h", b"f")?.as_deref(), Some(b"v".as_slice()));
    db.set(b"ttl", b"old")?;
    db.backend().native_expire(b"ttl", Some(Instant::now()))?;
    assert_eq!(db.getdel(b"ttl")?, None);
    assert_eq!(store.memory_usage().keys, 1);
    Ok(())
}

#[test]
fn getdel_respects_panic_expiry_and_observation() -> io::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    db.set(b"x", &[1; 64])?;
    let before = store.memory_usage();
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.try_take(b"x", |_| -> Result<(), ()> { panic!("validator") });
    }));
    assert!(failed.is_err());
    assert_eq!(before, store.memory_usage());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let signal = store.change_signal(Arc::from(b"x".as_slice()));
    signal.attach(Arc::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    }));
    assert_eq!(db.getdel(b"x")?.unwrap(), [1; 64]);
    assert_eq!(count.load(Ordering::Relaxed), 1);
    db.set(b"live", &[8; 64])?;
    db.backend()
        .native_expire(b"live", Some(Instant::now() + Duration::from_secs(30)))?;
    assert_eq!(db.getdel(b"live")?.unwrap(), [8; 64]);
    assert_eq!(store.memory_usage().keys, 0);
    Ok(())
}

#[test]
fn competing_getdel_calls_transfer_exactly_one_owner() -> io::Result<()> {
    use std::sync::Barrier;

    for value in [Vec::new(), vec![3; 64], vec![0xff; 65], vec![9; 16384]] {
        let store = ByteStore::new(4);
        Native::new(&store).set(b"owner", &value)?;
        let gate = Barrier::new(8);
        std::thread::scope(|scope| {
            let calls = (0..8)
                .map(|_| {
                    let (store, gate) = (&store, &gate);
                    scope.spawn(move || {
                        gate.wait();
                        Native::new(store).getdel(b"owner").unwrap()
                    })
                })
                .collect::<Vec<_>>();
            let owners = calls
                .into_iter()
                .filter_map(|call| call.join().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(owners, vec![value]);
        });
        assert_eq!(store.memory_usage().keys, 0);
        assert_eq!(store.memory_usage().payload_bytes, 0);
    }
    Ok(())
}

#[cfg(feature = "key-watch")]
#[test]
fn equal_length_hash_writes_publish_even_empty_or_unchanged_fields() -> io::Result<()> {
    for key in [b"h".as_slice(), &[b'k'; 256]] {
        for len in [0, 1, 48, 49, 64, 4096] {
            let store = ByteStore::new(1);
            let db = Native::new(&store);
            let deadline = Instant::now() + Duration::from_secs(60);
            db.hset(key, b"a", b"before")?;
            db.hset(key, b"b", &vec![1; len])?;
            db.hset(key, b"c", b"after")?;
            store.expire(key, Some(deadline))?;
            let before = store.memory_usage();
            for byte in [1, 2] {
                let watch = store.watch_keys(&[key])?;
                let mut value = vec![byte; len];
                assert_eq!(db.hset(key, b"b", &value)?, 0);
                value.fill(0);
                assert!(!watch[0].unchanged_at(Instant::now()));
                assert_eq!(db.hget(key, b"b")?, Some(vec![byte; len]));
                assert_eq!(db.hget(key, b"a")?.as_deref(), Some(b"before".as_slice()));
                assert_eq!(db.hget(key, b"c")?.as_deref(), Some(b"after".as_slice()));
                assert_eq!(store.expiration(key), Some(Some(deadline)));
                assert_eq!(store.memory_usage().payload_bytes, before.payload_bytes);
            }
        }
    }
    Ok(())
}

#[test]
fn hash_overwrite_preserves_sparse_offsets_and_key_deadline() -> std::io::Result<()> {
    let store = crate::ByteStore::new(4);
    let db = super::Native::new(&store);
    let key = b"indexed";
    let mut expected = std::collections::BTreeMap::new();
    for i in 0..=128u8 {
        let field = vec![0, i, 255];
        db.hset(key, &field, b"")?;
        expected.insert(field, Vec::new());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    assert!(store.expire(key, Some(deadline))?);
    for len in [0, 1, 33, 33, 0, 3] {
        for i in [0, 15, 16, 17, 31, 63, 64, 127, 128] {
            let field = vec![0, i, 255];
            let value = vec![i; len];
            assert_eq!(db.hset(key, &field, &value)?, 0);
            expected.insert(field, value);
            for (name, want) in &expected {
                assert_eq!(db.hget(key, name)?.as_ref(), Some(want));
            }
            assert_eq!(store.expiration(key), Some(Some(deadline)));
        }
    }
    Ok(())
}

#[test]
fn stream_tail_edits_preserve_records_through_growth_and_deletion() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    let mut reused = 0;
    let mut size = 0;
    for i in 1..=1024u32 {
        let id = format!("{i}-0");
        assert_eq!(
            db.xadd(b"log", id.as_bytes(), &[(b"f", &i.to_le_bytes())])?,
            id.as_bytes()
        );
        let current = store.get(b"log", |row| row.unwrap().len())?;
        reused += usize::from(current == size);
        size = current;
    }
    assert!(reused > 512);
    assert_eq!(db.xdel(b"log", &[b"1-0", b"511-0", b"1024-0"])?, 3);
    db.xadd(b"log", b"1025-0", &[(b"f", &1025u32.to_le_bytes())])?;
    let rows = db.xrange(b"log", b"-", b"+", None)?;
    assert_eq!(rows.len(), 1022);
    for ((id, fields), i) in rows
        .iter()
        .zip((2..=1025u32).filter(|i| ![511, 1024].contains(i)))
    {
        assert_eq!(id, format!("{i}-0").as_bytes());
        assert_eq!(fields[0].1, i.to_le_bytes());
    }
    Ok(())
}

#[test]
fn indexed_rank_updates_and_repacking_match_reference() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    let mut map = std::collections::BTreeMap::new();
    let name = |i: usize| {
        if i == 0 {
            Vec::new()
        } else {
            let mut x = i.to_le_bytes().to_vec();
            x.resize(8 + i % 31, 255);
            x
        }
    };
    for i in 0..280 {
        let k = name((i * 73) % 280);
        let score = (i % 9) as f64;
        assert_eq!(db.zadd(b"z", &k, score)?, 1);
        map.insert(k, score);
    }
    for i in 0..1024 {
        let k = name(i * 37 % 280);
        let s = match i % 19 {
            0 => f64::INFINITY,
            1 => f64::NEG_INFINITY,
            _ => (i % 13) as f64 - 6.,
        };
        assert_eq!(db.zadd(b"z", &k, s)?, 0);
        assert_eq!(db.zscore(b"z", &k)?, Some(s));
        map.insert(k, s);
        if i % 73 == 0 {
            let mut expected: Vec<_> = map.clone().into_iter().collect();
            expected.sort_by(|a, b| a.1.total_cmp(&b.1));
            assert_eq!(db.zrange_withscores(b"z", 0, -1)?, expected);
            assert_eq!(db.zrange_withscores(b"z", -17, -2)?, expected[263..279]);
        }
    }
    for i in 0..32 {
        let k = name(i);
        map.remove(&k);
        assert_eq!(db.zrem(b"z", &[&k])?, 1);
    }
    let mut expected: Vec<_> = map.into_iter().collect();
    expected.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (count, max) in [(19, true), (101, false), (1, false), (127, true)] {
        let pop: Vec<_> = if max {
            expected.drain(expected.len() - count..).rev().collect()
        } else {
            expected.drain(..count).collect()
        };
        assert_eq!(db.zpop(b"z", count, max)?, pop);
        assert_eq!(db.zrange_withscores(b"z", 0, -1)?, expected);
    }
    Ok(())
}

#[test]
fn indexed_hash_reuses_shortened_slots_without_exposing_padding() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    for i in 0..145u8 {
        db.hset(b"h", &[i], &[i; 32])?;
    }
    for n in [1, 0, 17, 3, 32, 63, 33, 32, 1, 0] {
        for i in [0, 15, 16, 31, 32, 64, 144] {
            let value = vec![i; n];
            assert_eq!(db.hset(b"h", &[i], &value)?, 0);
            assert_eq!(db.hget(b"h", &[i])?, Some(value));
        }
        assert_eq!(db.hgetall(b"h")?.len(), 145);
        assert_eq!(db.hget(b"h", &[17])?, Some(vec![17; 32]));
    }
    for i in 0..90u8 {
        assert_eq!(db.hdel(b"h", &[&[i]])?, 1);
    }
    assert_eq!(db.hget(b"h", &[144])?, Some(Vec::new()));
    Ok(())
}

#[test]
fn ordered_names_disambiguate_zero_padding_and_prefixes_across_leaves() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    let mut keys: Vec<_> = (0..=10).map(|len| vec![0; len]).collect();
    for i in 1..=1300u16 {
        let mut key = vec![0; 8];
        key.extend_from_slice(&i.to_be_bytes());
        keys.push(key);
    }
    keys.push(vec![0xff; 8]);
    for name in keys.iter().rev() {
        assert_eq!(db.hset(b"h", name, name)?, 1);
        assert_eq!(db.sadd(b"s", &[name])?, 1);
        assert_eq!(db.zadd(b"z", name, 0.)?, 1);
    }
    for i in (0..keys.len()).step_by(3) {
        let name = &keys[i];
        assert_eq!(db.hdel(b"h", &[name])?, 1);
        assert_eq!(db.srem(b"s", &[name])?, 1);
        assert_eq!(db.zrem(b"z", &[name])?, 1);
    }
    let mut expected = Vec::new();
    for (i, name) in keys.iter().enumerate() {
        let live = i % 3 != 0;
        assert_eq!(db.hget(b"h", name)?.as_ref(), live.then_some(name));
        assert_eq!(db.sismember(b"s", name)?, live);
        if live {
            expected.push((name.clone(), 0.));
        }
    }
    assert_eq!(db.zrange_withscores(b"z", 0, -1)?, expected);
    Ok(())
}

#[test]
fn lcs_length_matches_traceback_and_keeps_memory_admission() -> io::Result<()> {
    for (first, second) in [
        (b"".as_slice(), b"abcd".as_slice()),
        (b"abc", b""),
        (b"abc", b"abc"),
        (b"ababc", b"bcaba"),
        (b"aaab", b"baaa"),
    ] {
        let full = longest_common_subsequence(first, second, LcsOptions::default())?;
        let mut options = LcsOptions {
            length_only: true,
            max_temporary_bytes: (first.len() + 1) * (second.len() + 1) * 4,
            ..Default::default()
        };
        let len = longest_common_subsequence(first, second, options)?;
        assert_eq!(len.length, full.sequence.len());
        assert!(len.sequence.is_empty() && len.matches.is_empty());
        options.max_temporary_bytes -= 1;
        assert!(longest_common_subsequence(first, second, options).is_err());
    }
    Ok(())
}

#[cfg(feature = "timeseries")]
#[test]
fn time_series_aggregate_agrees_with_rules_across_overflow_and_gaps() -> io::Result<()> {
    use timeseries::{
        aggregate::{aggregate_samples, aggregate_values, weighted_average},
        context::Context,
    };
    let values = [(0, f64::MAX), (2, f64::NAN), (3, f64::MAX)];
    assert_eq!(aggregate_samples(b"avg", &values), f64::MAX);
    let overflow = [(0, f64::MAX), (1, f64::MAX), (2, -f64::MAX)];
    let mut rule = Context::new(b"avg")?;
    for sample in overflow {
        rule.append(b"avg", sample);
    }
    assert_eq!(aggregate_samples(b"avg", &overflow), rule.value(b"avg"));
    assert_eq!(aggregate_values(b"count", values.iter().map(|s| s.1)), 2.);
    for op in [
        b"count".as_slice(),
        b"sum",
        b"first",
        b"last",
        b"std.s",
        b"var.s",
    ] {
        assert!(aggregate_values(op, [f64::NAN].into_iter()).is_nan());
        assert_eq!(aggregate_samples(op, &[(0, f64::NAN)]), 0.);
    }
    assert_eq!(aggregate_samples(b"min", &[]), f64::INFINITY);
    assert_eq!(aggregate_samples(b"max", &[]), f64::NEG_INFINITY);
    assert_eq!(aggregate_samples(b"range", &[]), f64::NEG_INFINITY);
    for op in [b"avg".as_slice(), b"std.p", b"var.p"] {
        assert!(aggregate_samples(op, &[]).is_nan());
    }
    let rows = [(0, 0.), (1, f64::NAN), (4, 4.), (6, f64::NAN), (8, 0.)];
    for op in [b"avg".as_slice(), b"std.p", b"std.s", b"var.p", b"var.s"] {
        let mut rule = Context::new(op)?;
        for &sample in &rows {
            if Context::accepts(op, sample.1) {
                rule.append(op, sample);
            }
        }
        assert_eq!(aggregate_samples(op, &rows), rule.value(op));
    }
    assert_eq!(weighted_average(&rows, 2, 3, 2, 6), 3.);
    assert_eq!(weighted_average(&rows, 1, 2, 1, 3), 2.);
    assert_eq!(weighted_average(&rows, 1, 2, 2, 2), 2.);
    assert_eq!(weighted_average(&[(0, 1e30), (1, 3.)], 1, 2, 1, 1), 3.);
    Ok(())
}

#[cfg(feature = "timeseries")]
#[test]
fn compaction_corrections_recompute_from_the_retained_source_bucket() -> io::Result<()> {
    use timeseries::{Duplicate, SeriesOptions, SeriesWrite};
    for compressed in [false, true] {
        let db = Native::new(ByteStore::new(2));
        let options = SeriesOptions {
            compressed: Some(compressed),
            ..Default::default()
        };
        db.ts_configure(b"d", &options, true)?;
        let add = |sample| {
            db.ts_add(
                b"s",
                sample,
                &options,
                Some(Duplicate::Last),
                SeriesWrite::Add,
            )
        };
        add((1, 100.))?;
        db.ts_rule(b"s", b"d", Some((b"sum", 10, 0)))?;
        assert_eq!(db.ts_read(b"d", |v| Ok(v.meta.latest))?, None);
        add((3, 5.))?;
        assert_eq!(db.ts_read(b"d", |v| Ok(v.meta.latest))?, Some((0, 5.)));
        add((3, 6.))?;
        assert_eq!(db.ts_read(b"d", |v| Ok(v.meta.latest))?, Some((0, 106.)));
        add((11, 1.))?;
        let sealed = || db.ts_read(b"d", |v| v.samples().collect::<io::Result<Vec<_>>>());
        assert_eq!(sealed()?, [(0, 106.)]);
        add((3, 7.))?;
        assert_eq!(sealed()?, [(0, 107.)]);
        add((1, 50.))?;
        assert_eq!(sealed()?, [(0, 57.)]);
        db.ts_del(b"s", 3, 3)?;
        assert_eq!(sealed()?, [(0, 50.)]);
        db.ts_del(b"s", 1, 1)?;
        assert!(sealed()?.is_empty());
        assert_eq!(db.ts_read(b"d", |v| Ok(v.meta.latest))?, Some((10, 1.)));
    }
    Ok(())
}

#[test]
fn fixed_width_writes_preserve_escaping_deadlines_and_array_rows() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    let deadline = Instant::now() + Duration::from_secs(60);
    db.set(b"s", b"abcd")?;
    store.native_expire(b"s", Some(deadline))?;
    assert_eq!(db.setrange(b"s", 0, &[ESC])?, 4);
    assert_eq!(db.setrange(b"s", 1, b"xy")?, 4);
    assert_eq!(db.get(b"s")?.unwrap(), [ESC, b'x', b'y', b'd']);
    assert_eq!(db.setrange(b"s", 0, b"a")?, 4);
    assert_eq!(db.setrange(b"s", 2, b"z")?, 4);
    assert_eq!(db.setrange(b"s", usize::MAX, b"")?, 4);
    assert!(db.setrange(b"s", usize::MAX, b"z").is_err());
    assert_eq!(db.get(b"s")?.unwrap(), b"axzd");
    assert_eq!(store.expiration(b"s"), Some(Some(deadline)));
    assert!(!db.arseek(b"a", 0)?);
    assert!(db.arseek(b"s", 0).is_err());
    db.arset(b"a", 50, &[b"v"])?;
    store.native_expire(b"a", Some(deadline))?;
    for next in [0, 1, 10_000, 0] {
        assert!(db.arseek(b"a", next)?);
        assert_eq!(db.arinsert(b"a", &[b"x"])?, next);
    }
    assert_eq!(store.expiration(b"a"), Some(Some(deadline)));
    Ok(())
}

#[test]
fn retries_observe_each_live_key_once() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    store.configure_access(crate::AccessConfig {
        mode: crate::AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let memory = store.native_memory().unwrap();
    let frequency = |key: &[u8]| memory.key_memory(key).map(|row| row.unwrap().frequency);
    db.zadd(b"x", b"a", 1.)?;
    db.zadd(b"y", b"b", 2.)?;
    let y = frequency(b"y")?;
    assert_eq!(db.zmpop(&[b"x", b"y"], 1, false)?.unwrap().0, b"x");
    assert_eq!(frequency(b"y")?, y);

    for multi in [true, false] {
        let raw = encode_hash_expirations([
            (b"a".as_slice(), b"1".as_slice(), Some(1)),
            (b"b", b"2", None),
        ])?;
        store.native_update(b"h", |_| (raw, ()))?;
        let h = frequency(b"h")?;
        if multi {
            db.hread_fields(b"h", &[b"a", b"b"], |fields| {
                assert_eq!(fields, [None, Some(b"2".as_slice())])
            })?;
        } else {
            assert!(!db.hexists(b"h", b"a")?);
        }
        assert_eq!(frequency(b"h")?, h + 1);
    }
    #[cfg(feature = "probabilistic")]
    {
        use probabilistic::{Digest, Sketch};
        let mut digest = Digest::new(100)?;
        digest.add(3., 1)?;
        db.sketch_create(b"t", Sketch::Digest(digest))?;
        let t = frequency(b"t")?;
        for i in 1..=2 {
            assert_eq!(db.digest_read(b"t", |d| Ok(d.size()))?, 1);
            assert_eq!(frequency(b"t")?, t + i);
        }
    }
    #[cfg(feature = "timeseries")]
    {
        use timeseries::{SeriesOptions, SeriesWrite};
        let options = SeriesOptions::default();
        db.ts_configure(b"s", &options, true)?;
        db.ts_configure(b"d", &options, true)?;
        db.ts_rule(b"s", b"d", Some((b"sum", 10, 0)))?;
        let s = frequency(b"s")?;
        let d = frequency(b"d")?;
        db.ts_add(b"s", (3, 5.), &options, None, SeriesWrite::Existing)?;
        assert_eq!(frequency(b"s")?, s + 1);
        assert_eq!(frequency(b"d")?, d + 1);
        db.ts_read(b"s", |_| Ok(()))?;
        assert_eq!(frequency(b"s")?, s + 2);
        assert_eq!(frequency(b"d")?, d + 2);

        db.ts_configure(b"e", &options, true)?;
        let e = frequency(b"e")?;
        db.ts_rule(b"s", b"e", Some((b"avg", 10, 0)))?;
        assert_eq!(frequency(b"s")?, s + 3);
        assert_eq!(frequency(b"d")?, d + 3);
        assert_eq!(frequency(b"e")?, e + 1);
        db.ts_rule(b"s", b"d", None)?;
        assert_eq!(frequency(b"s")?, s + 4);
        assert_eq!(frequency(b"d")?, d + 4);
        assert_eq!(frequency(b"e")?, e + 2);
    }
    Ok(())
}

#[cfg(feature = "key-watch")]
#[test]
fn zmpop_reclaims_only_expired_keys_visited_before_error_or_success() -> io::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for first in [b"ok".as_slice(), b"wrong"] {
        let store = ByteStore::new(2);
        let db = Native::new(&store);
        db.zadd(b"ok", b"a", 1.)?;
        db.set(b"wrong", b"plain")?;
        for key in [b"x", b"y"] {
            store.native_update(key, |_| {
                (
                    Change::until(b"old".to_vec(), Instant::now() - Duration::from_secs(1)),
                    (),
                )
            })?;
        }
        let events = Arc::new(AtomicUsize::new(0));
        let seen = events.clone();
        let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
            if key == b"x" {
                seen.fetch_add(1, Ordering::Relaxed);
            }
            if key == b"y" {
                seen.fetch_add(10, Ordering::Relaxed);
            }
        });
        store.native_observe_keys(&observer)?;
        let result = db.zmpop(&[b"x", b"x", first, b"y"], 1, false);
        assert_eq!(result.is_ok(), first == b"ok");
        assert_eq!(events.load(Ordering::Relaxed), 1);
        store.native_entry(b"x", |_| ())?;
        assert_eq!(events.load(Ordering::Relaxed), 1);
        store.native_entry(b"y", |_| ())?;
        assert_eq!(events.load(Ordering::Relaxed), 11);
    }
    Ok(())
}
