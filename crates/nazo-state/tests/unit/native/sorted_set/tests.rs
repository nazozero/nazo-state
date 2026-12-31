use super::*;
use crate::{AccessConfig, AccessMode, DatabaseId, Keyspace};
use std::time::{Duration, Instant};

const SOURCE: &[u8] = b"move:source";
const TARGET: &[u8] = b"move:target";

#[test]
fn score_lookups_match_full_rank_order_across_the_index_boundary() -> io::Result<()> {
    for len in [16, index::MIN - 1, index::MIN, index::MIN * 8] {
        let mut entries: Vec<_> = (0..len)
            .map(|i| (((i * 13) % 9) as f64 - 4., i.to_be_bytes().to_vec()))
            .collect();
        entries[0] = (-0., Vec::new());
        entries[1].0 = f64::NEG_INFINITY;
        entries[2].0 = f64::INFINITY;
        let Change::Put { value, .. } = encode_new_sorted_set(&entries)? else {
            unreachable!()
        };
        let all = sorted_set_rows(Some(&value))?;
        let view = SortedSetLookup::open(Some(&value))?;
        for &(name, score) in &all {
            assert_eq!(view.score(name)?, Some(score));
        }
        assert_eq!(view.score(b"absent")?, None);
        for (lo, hi) in [
            (0., 1.),
            (2., f64::INFINITY),
            (f64::NEG_INFINITY, -2.),
            (-1.5, 2.5),
            (-0., 0.),
            (5., 2.),
        ] {
            let expected = all
                .iter()
                .copied()
                .filter(|(_, s)| lo <= *s && *s < hi)
                .collect::<Vec<_>>();
            assert_eq!(
                view.range(lo, hi)?.collect::<io::Result<Vec<_>>>()?,
                expected
            );
        }
    }
    Ok(())
}

#[test]
fn rank_windows_match_packed_and_live_sets_in_both_directions() -> io::Result<()> {
    fn check(iter: SortedSetIter<'_>, len: usize) -> io::Result<()> {
        for (start, stop, indices) in [
            (0, -1, 0..len),
            (-3, -2, len - 3..len - 1),
            (1, -2, 1..len - 1),
            (i64::MIN, 2, 0..3),
            (-2, i64::MAX, len - 2..len),
            (i64::MAX, -1, len..len),
            (0, i64::MIN, 0..0),
            (2, 1, 2..2),
        ] {
            for reverse in [false, true] {
                let window = iter.rank_window(start, stop, reverse)?;
                assert_eq!(window.len(), indices.len());
                for (row, i) in window.zip(indices.clone()) {
                    let rank = if reverse { len - 1 - i } else { i };
                    assert_eq!(row?.1, rank as f64);
                }
            }
        }
        let mut inner = iter;
        inner.skip_n(1)?;
        inner.skip_back(1)?;
        let tail = inner
            .rank_window(-2, -1, false)?
            .collect::<io::Result<Vec<_>>>()?;
        assert_eq!([tail[0].1, tail[1].1], [(len - 3) as f64, (len - 2) as f64]);
        Ok(())
    }

    for len in [7, index::MIN + 7, 1024] {
        let store = crate::ByteStore::new(1);
        let db = Native::new(&store);
        let keys: Vec<_> = (0..len).map(usize::to_be_bytes).collect();
        let entries: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (i as f64, k.as_slice()))
            .collect();
        db.zadd_multiple(SOURCE, &entries)?;
        store.native_read(SOURCE, |raw| check(sorted_set_stream(raw)?, len))??;
        db.zadd(SOURCE, &keys[0], -1.)?;
        db.zadd(SOURCE, &keys[0], 0.)?;
        db.with_sorted_set(SOURCE, |iter| check(iter, len))?;
        assert_eq!(db.zremrange_by_rank(SOURCE, -2, i64::MAX)?, 2);
        assert_eq!(db.zrange(SOURCE, -1, -1)?, [keys[len - 3].to_vec()]);
    }
    Ok(())
}

#[test]
fn zadd_accounts_for_prior_edits_and_preserves_the_unrounded_reply() -> io::Result<()> {
    for len in [0, 1024] {
        let store = crate::ByteStore::new(1);
        let db = Native::new(&store);
        if len != 0 {
            let keys: Vec<_> = (0..len).map(usize::to_be_bytes).collect();
            let entries: Vec<_> = keys.iter().map(|key| (1., key.as_slice())).collect();
            db.zadd_multiple(SOURCE, &entries)?;
        }
        let nx = ZAddOptions {
            nx: true,
            ..Default::default()
        };
        let added = db.zadd_options(SOURCE, &[(-0., b"a"), (2., b"a")], nx)?;
        assert_eq!((added.0, added.1), (1, 1));
        assert!(added.2.unwrap().is_sign_negative());
        assert_eq!(db.zscore(SOURCE, b"a")?.unwrap().to_bits(), 0);
        let gt = ZAddOptions {
            xx: true,
            gt: true,
            ..Default::default()
        };
        assert_eq!(
            db.zadd_options(
                SOURCE,
                &[(4., b"a"), (2., b"a"), (6., b"a"), (9., b"x")],
                gt
            )?,
            (0, 2, Some(6.))
        );
        let lt = ZAddOptions {
            lt: true,
            ..Default::default()
        };
        assert_eq!(
            db.zadd_options(SOURCE, &[(5., b"a"), (7., b"a")], lt)?,
            (0, 1, Some(5.))
        );
        let increment = ZAddOptions {
            increment: true,
            ..Default::default()
        };
        assert_eq!(
            db.zadd_options(SOURCE, &[(0., b"a")], increment)?,
            (0, 0, Some(5.))
        );
        db.zadd(SOURCE, b"inf", f64::INFINITY)?;
        assert!(
            db.zadd_options(
                SOURCE,
                &[(1., b"a"), (f64::NEG_INFINITY, b"inf")],
                increment
            )
            .is_err()
        );
        assert_eq!(db.zscore(SOURCE, b"a")?, Some(5.));
        assert_eq!(db.zscore(SOURCE, b"inf")?, Some(f64::INFINITY));
    }
    Ok(())
}

fn minimum() -> ZMoveSelection<'static> {
    ZMoveSelection::Rank {
        reverse: false,
        count: 1,
    }
}

fn access_order(backend: &impl NativeBackend, id: DatabaseId) -> io::Result<()> {
    let memory = backend.native_memory().unwrap();
    memory.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let db = Native::new(backend);
    let key_memory = |key: &[u8]| id.with_key(key, |physical| memory.key_memory(physical));
    let frequency = |key: &[u8]| key_memory(key).map(|row| row.unwrap().frequency);
    db.zadd_multiple(SOURCE, &[(1., b"one"), (2., b"two"), (3., b"three")])?;
    db.zadd(TARGET, b"other", 4.)?;
    let before = frequency(TARGET)?;
    assert!(
        db.zmove(b"missing", TARGET, minimum(), ZMoveCondition::Always)?
            .is_empty()
    );
    assert_eq!(frequency(TARGET)?, before);
    db.set(b"wrong", b"string")?;
    let wrong = frequency(b"wrong")?;
    assert!(
        db.zmove(b"wrong", TARGET, minimum(), ZMoveCondition::Always)
            .is_err()
    );
    assert_eq!(frequency(b"wrong")?, wrong + 1);
    assert_eq!(frequency(TARGET)?, before);

    let source = frequency(SOURCE)?;
    assert!(
        db.zmove(SOURCE, SOURCE, minimum(), ZMoveCondition::Always)?
            .is_empty()
    );
    assert_eq!(frequency(SOURCE)?, source + 2);
    let deadline = Instant::now() + Duration::from_secs(600);
    backend.native_expire(SOURCE, Some(deadline))?;
    db.set_no_evict(SOURCE, true)?;
    let deadline = key_memory(SOURCE)?.unwrap().expires_at;
    let source = frequency(SOURCE)?;
    let target = frequency(TARGET)?;
    assert_eq!(
        db.zmove(SOURCE, TARGET, minimum(), ZMoveCondition::Always)?,
        [(b"one".to_vec(), 1.)]
    );
    assert_eq!(frequency(SOURCE)?, source + 1);
    assert_eq!(frequency(TARGET)?, target + 1);
    let source = key_memory(SOURCE)?.unwrap();
    assert!(source.no_evict);
    assert_eq!(source.expires_at, deadline);
    db.del(b"wrong")?;
    Ok(())
}

#[cfg(feature = "key-watch")]
fn expiry_order(backend: &impl NativeBackend, id: DatabaseId) -> io::Result<()> {
    use std::sync::{Arc, Mutex};
    let events = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let output = events.clone();
    let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
        output.lock().unwrap().push(key.to_vec());
    });
    backend.native_observe_keys(&observer)?;
    let db = Native::new(backend);
    let expire = |key: &[u8]| {
        backend.native_update(key, |_| {
            (
                Change::until(b"expired".to_vec(), Instant::now() - Duration::from_secs(1)),
                (),
            )
        })
    };
    for case in 0..7 {
        db.del(SOURCE)?;
        db.del(TARGET)?;
        match case {
            0 | 5 => expire(SOURCE)?,
            1 => expire(TARGET)?,
            2 => {
                db.set(SOURCE, b"wrongtype")?;
                expire(TARGET)?;
            }
            _ => {
                db.zadd_multiple(SOURCE, &[(1., b"one"), (2., b"two")])?;
                expire(TARGET)?;
            }
        }
        events.lock().unwrap().clear();
        let result = db.zmove(
            SOURCE,
            if case == 5 { SOURCE } else { TARGET },
            if case == 4 {
                ZMoveSelection::Members(&[b"absent"])
            } else {
                minimum()
            },
            if case == 6 {
                ZMoveCondition::Present
            } else {
                ZMoveCondition::Always
            },
        );
        if case == 2 {
            assert!(result.is_err());
        } else if case == 3 {
            assert_eq!(result?, [(b"one".to_vec(), 1.)]);
        } else {
            assert!(result?.is_empty());
        }
        let mut actual = events.lock().unwrap().clone();
        actual.sort();
        let expected = match case {
            0 | 5 => vec![SOURCE.to_vec()],
            1 | 2 => vec![],
            3 => vec![SOURCE.to_vec(), TARGET.to_vec()],
            _ => vec![TARGET.to_vec()],
        };
        let expected: Vec<_> = expected
            .iter()
            .map(|key| id.with_key(key, <[u8]>::to_vec))
            .collect();
        assert_eq!(actual, expected, "expiry publication for case {case}");
    }
    db.del(SOURCE)?;
    db.del(TARGET)?;
    Ok(())
}

fn exercise(backend: &impl NativeBackend, id: DatabaseId) -> io::Result<Vec<(Vec<u8>, f64)>> {
    access_order(backend, id)?;
    #[cfg(feature = "key-watch")]
    expiry_order(backend, id)?;
    let db = Native::new(backend);
    db.zadd_multiple(SOURCE, &[(3., b"three"), (7., b"seven")])?;
    db.zmove(SOURCE, TARGET, minimum(), ZMoveCondition::Always)?;
    db.zrange_withscores(TARGET, 0, -1)
}

#[test]
fn sorted_move_visits_business_keys_in_order() -> io::Result<()> {
    let store = crate::ByteStore::new(4);
    let expected = exercise(&store, DatabaseId(0))?;
    let scoped = Keyspace::select(&store, 7);
    exercise(scoped.backend(), DatabaseId(7))?;
    assert_eq!(
        Native::new(&store).zrange_withscores(TARGET, 0, -1)?,
        expected
    );
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn sorted_move_lookup_publication_survives_durable_backends() -> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        let path =
            std::env::temp_dir().join(format!("nazo-sorted-move-{SYNC}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let store = crate::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
        let expected = exercise(&store, DatabaseId(0))?;
        let scoped_expected = exercise(Keyspace::select(&store, 7).backend(), DatabaseId(7))?;
        drop(store);
        let reopened = crate::PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
        assert_eq!(
            Native::new(&reopened).zrange_withscores(TARGET, 0, -1)?,
            expected
        );
        assert_eq!(
            Keyspace::select(&reopened, 7).zrange_withscores(TARGET, 0, -1)?,
            scoped_expected
        );
        drop(reopened);
        std::fs::remove_dir_all(path)
    }
    run::<false>()?;
    run::<true>()
}

#[test]
fn unsupported_lookup_default_does_not_enter_a_generic_transaction() {
    use crate::EntryRef;
    use std::cell::Cell;
    struct GenericTransaction {
        store: crate::ByteStore,
        entered: Cell<bool>,
    }
    impl NativeBackend for GenericTransaction {
        fn native_read_many<R>(
            &self,
            keys: &[&[u8]],
            read: impl FnOnce(&[Option<&[u8]>]) -> R,
        ) -> io::Result<R> {
            self.store.native_read_many(keys, read)
        }
        fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
            self.store.native_put_many(pairs)
        }
        fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
            self.store.native_ttl(key)
        }
        fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
            self.store.native_expire(key, at)
        }
        fn native_read<R>(
            &self,
            key: &[u8],
            read: impl FnOnce(Option<&[u8]>) -> R,
        ) -> io::Result<R> {
            self.store.native_read(key, read)
        }
        fn native_update<R>(
            &self,
            key: &[u8],
            edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
        ) -> io::Result<R> {
            self.store.native_update(key, edit)
        }
        fn native_transaction<R>(
            &self,
            keys: &[&[u8]],
            edit: impl FnOnce(
                &[Option<EntryRef<'_, [u8]>>],
            ) -> io::Result<(Vec<crate::TransactionEdit>, R)>,
        ) -> io::Result<R> {
            self.entered.set(true);
            self.store.native_transaction(keys, edit)
        }
    }
    let backend = GenericTransaction {
        store: crate::ByteStore::new(1),
        entered: Cell::new(false),
    };
    let callback = Cell::new(false);
    let error = backend
        .native_transaction_lookup(&[b"key"], |_, _| {
            callback.set(true);
            Ok((vec![Change::Keep.into()], ()))
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    assert!(!backend.entered.get());
    assert!(!callback.get());
}

#[cfg(feature = "persistence")]
#[test]
fn compact_score_diff_requires_canonical_records() -> io::Result<()> {
    let image = |rows: &[(u8, f64)]| -> io::Result<Vec<u8>> {
        let mut out = header(ZSET, rows.len())?;
        for &(name, score) in rows {
            append_record(&mut out, &[name], score)?;
        }
        Ok(out)
    };
    let raw = image(&[(2, -1.), (0, 0.), (1, 0.)])?;
    let rows = compact_scores(&raw).unwrap();
    assert_eq!(rows.iter().map(|v| v.0[0]).collect::<Vec<_>>(), [0, 1, 2]);
    for invalid in [
        image(&[(0, 1.), (1, 0.)])?,
        image(&[(1, 1.), (0, 1.)])?,
        image(&[(0, 0.), (1, 1.), (0, 2.)])?,
        image(&[(0, -0.)])?,
        image(&[(0, f64::NAN)])?,
        raw[..raw.len() - 1].to_vec(),
        [raw.as_slice(), &[0]].concat(),
    ] {
        assert!(compact_scores(&invalid).is_none());
    }
    Ok(())
}
