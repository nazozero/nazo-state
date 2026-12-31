#![cfg(feature = "persistence")]
#[path = "../examples/consume_once/redeem.rs"]
mod redeem;

use nazo_state::{Change, DurableStore};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[path = "support/directory.rs"]
mod directory;
use directory::Directory;

#[test]
fn typed_transactions_and_consumption_survive_reopening() {
    let dir = Directory::new();
    {
        let store = DurableStore::open(&dir.0).unwrap();
        store.insert("token".into(), vec![1, 2, 3]).unwrap();
        store
            .transaction(["token", "receipt"], |e| {
                assert_eq!(e[0].unwrap().value, &[1, 2, 3]);
                ([Change::Delete, Change::set(vec![4, 5])], ())
            })
            .unwrap();
    }
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(
        store.read(b"token", |v| v.map(<[u8]>::to_vec)).unwrap(),
        None
    );
    assert_eq!(
        store.read(b"receipt", |v| v.map(<[u8]>::to_vec)).unwrap(),
        Some(vec![4, 5])
    );
    assert_eq!(store.remove(b"token").unwrap(), None);
}

#[test]
fn expired_overwrite_never_revives_previous_value() {
    let dir = Directory::new();
    {
        let store = DurableStore::open(&dir.0).unwrap();
        store.insert(vec![1], vec![7]).unwrap();
        store
            .insert_until(vec![1], vec![8], Instant::now() - Duration::from_secs(1))
            .unwrap();
        store
            .insert_until(vec![2], vec![9], Instant::now() + Duration::from_millis(30))
            .unwrap();
    }
    std::thread::sleep(Duration::from_millis(50));
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), None);
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), None);
}

#[test]
fn checkpoint_preserves_live_state_and_supports_subsequent_writes() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    {
        let store = DurableStore::open(&dir.0).unwrap();
        for i in 0..100 {
            store.insert(vec![1], vec![i]).unwrap();
        }
        store
            .insert_until(
                vec![2],
                vec![50],
                Instant::now() + Duration::from_secs(3600),
            )
            .unwrap();
        store
            .insert_until(vec![3], vec![60], Instant::now() - Duration::from_secs(1))
            .unwrap();
        let before = std::fs::metadata(dir.0.join("state.wal")).unwrap().len();
        store.checkpoint().unwrap();
        let after = std::fs::metadata(dir.0.join("state.wal")).unwrap().len();
        assert!(after < before / 10);
        store.insert(vec![4], vec![70]).unwrap();
    }
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(99));
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), Some(50));
    assert_eq!(store.read(&[3], |v| v.map(|b| b[0])).unwrap(), None);
    assert_eq!(store.read(&[4], |v| v.map(|b| b[0])).unwrap(), Some(70));
}

#[test]
fn checkpoint_failure_poisoning_is_visible_to_every_api() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    let store = DurableStore::open(&dir.0).unwrap();
    let prepared = store.prepare_read(&[1]);
    store.insert(vec![1], vec![7]).unwrap();
    std::fs::create_dir(dir.0.join("checkpoint.tmp")).unwrap();
    assert!(store.checkpoint().is_err());
    assert!(store.read(&[1], |v| v.map(|b| b[0])).is_err());
    assert!(prepared.read(|v| v.map(|b| b[0])).is_err());
    assert!(store.insert(vec![2], vec![8]).is_err());
    assert!(store.update([1], |_| (Change::Keep, ())).is_err());
    // Reading an absent token may still fail on an unhealthy persistent store.
    assert!(redeem::consume_once(&store, &[0], &[2], |_| unreachable!()).is_err());
    assert!(
        store
            .transaction([[1], [2]], |_| ([Change::Keep, Change::Keep], ()))
            .is_err()
    );
    let direct = store
        .transaction::<2, ()>([[0], [0]], |_| unreachable!())
        .unwrap_err();
    let consumed = redeem::consume_once(&store, &[0], &[0], |_| unreachable!()).unwrap_err();
    assert_eq!(direct.kind(), consumed.kind());
    assert_eq!(direct.to_string(), consumed.to_string());
    drop(store);
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(7));
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), None);
}

#[test]
fn consumed_expired_and_duplicate_tokens_preserve_the_receipt() -> std::io::Result<()> {
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0)?;
    assert_eq!(
        redeem::consume_once(&store, b"missing", b"missing", |_| unreachable!())
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    store.insert_until(
        b"token".to_vec(),
        vec![7],
        Instant::now() - Duration::from_secs(1),
    )?;
    assert!(!redeem::consume_once(
        &store,
        b"token",
        b"receipt",
        |_| unreachable!()
    )?);
    store.insert(b"receipt".to_vec(), vec![9])?;
    store.insert(b"token".to_vec(), vec![7])?;
    assert!(!redeem::consume_once(
        &store,
        b"token",
        b"receipt",
        |_| unreachable!()
    )?);
    assert!(store.read(b"token", |v| v == Some(&[7][..]))?);
    assert!(store.read(b"receipt", |v| v == Some(&[9][..]))?);

    store.remove(b"receipt")?;
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ =
                redeem::consume_once(&store, b"token", b"receipt", |_| panic!("receipt builder"));
        }))
        .is_err()
    );
    drop(store);
    let store = nazo_state::WriteStore::open(&dir.0)?;
    assert!(store.read(b"token", |v| v == Some(&[7][..]))?);
    assert!(store.read(b"receipt", |v| v.is_none())?);
    Ok(())
}

#[test]
fn concurrent_redemptions_build_one_receipt() -> std::io::Result<()> {
    let dir = Directory::new();
    let store = DurableStore::open(&dir.0)?;
    store.insert(b"token".to_vec(), vec![7])?;
    let ready = std::sync::Barrier::new(8);
    let builders = AtomicU64::new(0);
    let winners = std::thread::scope(|s| {
        let mut workers = Vec::new();
        for i in 0..8u8 {
            let (store, ready, builders) = (&store, &ready, &builders);
            workers.push(s.spawn(move || {
                ready.wait();
                redeem::consume_once(store, b"token", &[i], |token| {
                    builders.fetch_add(1, Ordering::Relaxed);
                    token.to_vec()
                })
                .unwrap()
            }));
        }
        workers
            .into_iter()
            .map(|h| usize::from(h.join().unwrap()))
            .sum::<usize>()
    });
    assert_eq!(winners, 1);
    assert_eq!(builders.load(Ordering::Relaxed), 1);
    drop(store);
    let store = DurableStore::open(&dir.0)?;
    assert!(store.read(b"token", |v| v.is_none())?);
    let mut receipts = 0;
    for i in 0..8u8 {
        receipts += usize::from(store.read(&[i], |v| v == Some(&[7][..]))?);
    }
    assert_eq!(receipts, 1);
    Ok(())
}

#[test]
fn put_many_borrowed_prefix_semantics_and_checkpoint_recovery() -> std::io::Result<()> {
    let dir = Directory::new();
    {
        let store = nazo_state::WriteStore::open(&dir.0)?;
        // Seed a key with active TTL and a key with no_evict=true.
        store.insert_until(
            b"ttl_key".to_vec(),
            b"old_ttl".to_vec(),
            Instant::now() + Duration::from_secs(3600),
        )?;
        store.ordered_batch(&[b"prot_key"], |b| {
            b.put_object(0, b"old_prot".to_vec(), None, true)?;
            b.finish_command()
        })?;
        store.insert(b"lru_key".to_vec(), b"old_lru".to_vec())?;
        let access_before = store.ordered_batch(&[b"lru_key"], |b| {
            Ok(b.entry(0).expect("lru_key").access_word)
        })?;
        #[cfg(feature = "key-watch")]
        let watches = store.watch_keys(&[b"dup_key"])?;

        // Batch with AccessNoTouch preserves access metadata, clears TTL, preserves no_evict,
        // handles same-key overwrite in order, and bumps WATCH version.
        {
            let _no_touch = nazo_state::AccessNoTouch::client(true);
            let pairs: [(&[u8], &[u8]); 5] = [
                (b"dup_key", b"first"),
                (b"dup_key", b"second"),
                (b"ttl_key", b"cleared"),
                (b"prot_key", b"new_prot"),
                (b"lru_key", b"new_lru"),
            ];
            let mut offset = 0;
            while offset < pairs.len() {
                let n = store.put_many_borrowed_prefix(&pairs[offset..])?;
                assert!(n >= 1);
                offset += n;
            }
        }
        assert_eq!(
            store.read(b"dup_key", |v| v.map(<[u8]>::to_vec))?,
            Some(b"second".to_vec())
        );
        assert_eq!(store.ttl(b"ttl_key")?, Some(None));
        let (prot_after, access_after) = store.ordered_batch(&[b"prot_key", b"lru_key"], |b| {
            Ok((
                b.entry(0).expect("prot_key").no_evict,
                b.entry(1).expect("lru_key").access_word,
            ))
        })?;
        assert!(prot_after);
        assert_eq!(access_after, access_before);
        #[cfg(feature = "key-watch")]
        assert!(!watches[0].unchanged_at(Instant::now()));

        // Concurrent checkpoint + batched puts + reopen.
        std::thread::scope(|s| {
            let st = &store;
            let h = s.spawn(move || {
                for wave in 0..20u32 {
                    let k0 = format!("ck:a:{wave}");
                    let k1 = format!("ck:b:{wave}");
                    let v0 = format!("va:{wave}");
                    let v1 = format!("vb:{wave}");
                    let batch = [
                        (k0.as_bytes(), v0.as_bytes()),
                        (k1.as_bytes(), v1.as_bytes()),
                    ];
                    let mut done = 0;
                    while done < batch.len() {
                        done += st.put_many_borrowed_prefix(&batch[done..]).unwrap();
                    }
                }
            });
            st.checkpoint().unwrap();
            h.join().unwrap();
        });
    }
    let reopened = nazo_state::WriteStore::open(&dir.0)?;
    assert_eq!(
        reopened.read(b"dup_key", |v| v.map(<[u8]>::to_vec))?,
        Some(b"second".to_vec())
    );
    assert_eq!(
        reopened.read(b"ttl_key", |v| v.map(<[u8]>::to_vec))?,
        Some(b"cleared".to_vec())
    );
    assert_eq!(reopened.ttl(b"ttl_key")?, Some(None));
    assert_eq!(
        reopened.read(b"prot_key", |v| v.map(<[u8]>::to_vec))?,
        Some(b"new_prot".to_vec())
    );
    let reopened_prot = reopened.ordered_batch(&[b"prot_key"], |b| {
        Ok(b.entry(0).expect("prot_key").no_evict)
    })?;
    assert!(reopened_prot);
    for wave in 0..20u32 {
        let k0 = format!("ck:a:{wave}");
        let k1 = format!("ck:b:{wave}");
        assert_eq!(
            reopened.read(k0.as_bytes(), |v| v.map(<[u8]>::to_vec))?,
            Some(format!("va:{wave}").into_bytes())
        );
        assert_eq!(
            reopened.read(k1.as_bytes(), |v| v.map(<[u8]>::to_vec))?,
            Some(format!("vb:{wave}").into_bytes())
        );
    }
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn portable_export_rejects_resident_vectors_without_breaking_native_checkpoint()
-> std::io::Result<()> {
    use nazo_state::native::Native;
    let dir = Directory::new();
    let mut store = DurableStore::open(&dir.0)?;
    store.put(b"k", b"value", None)?;
    Native::new(&store).vadd(b"vectors", b"a", &[1.; 128])?;
    let error = store.export_wal(Vec::new()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    store.checkpoint()?;
    drop(store);
    let store = DurableStore::open(&dir.0)?;
    assert_eq!(Native::new(&store).vcard(b"vectors")?, 1);
    assert!(store.read(b"k", |v| v == Some(&b"value"[..]))?);
    Ok(())
}

#[cfg(feature = "timeseries")]
#[test]
fn corrected_compaction_bucket_survives_checkpoint_before_rollover() -> std::io::Result<()> {
    use nazo_state::native::{
        Native,
        timeseries::{Duplicate, SeriesOptions, SeriesWrite},
    };
    let dir = Directory::new();
    let options = SeriesOptions {
        duplicate: Some(Duplicate::Last),
        ..Default::default()
    };
    {
        let store = DurableStore::open(&dir.0)?;
        let db = Native::new(&store);
        db.ts_configure(b"s", &options, true)?;
        db.ts_configure(b"d", &Default::default(), true)?;
        db.ts_rule(b"s", b"d", Some((b"avg", 10, 0)))?;
        for value in [f64::NAN, 7.] {
            db.ts_add(b"s", (5, value), &options, None, SeriesWrite::Add)?;
        }
        store.checkpoint()?;
    }
    {
        let store = DurableStore::open(&dir.0)?;
        Native::new(&store).ts_add(b"s", (10, 1.), &options, None, SeriesWrite::Add)?;
    }
    let store = DurableStore::open(&dir.0)?;
    Native::new(&store).ts_read(b"d", |series| {
        assert_eq!(
            series.samples().collect::<std::io::Result<Vec<_>>>()?,
            [(0, 7.)]
        );
        Ok(())
    })?;
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn exhausted_vector_ids_fail_before_logging_and_empty_attributes_survive_checkpoint()
-> std::io::Result<()> {
    use nazo_state::native::{
        Native, Quantization, VectorAdd, VectorSnapshotConfig, VectorSnapshotNode,
        encode_vector_snapshot,
    };
    let dir = Directory::new();
    let key = b"vector-with-an-imported-empty-attribute";
    let image = encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding: Quantization::Float,
            dimensions: 2,
            input_dimensions: 0,
            m: 4,
            projection: None,
        },
        &[VectorSnapshotNode {
            id: u64::MAX - 2,
            member: b"a",
            attributes: Some(b""),
            vector: &[1f32, 0.].map(f32::to_le_bytes).concat(),
            norm: 1.,
            range: 0.,
        }],
    )?;
    let options = VectorAdd {
        quantization: Quantization::Float,
        m: 4,
        ..Default::default()
    };
    {
        let store = DurableStore::open(&dir.0)?;
        store.put(key, &image, None)?;
        let db = Native::new(&store);
        assert_eq!(db.vgetattr(key, b"a")?, Some(Vec::new()));
        assert!(!db.vadd_with(key, b"a", &[0., 1.], options)?);
        assert_eq!(db.vinfo(key)?.unwrap().attrs, 1);
        store.checkpoint()?;
    }
    for _ in 0..2 {
        let store = DurableStore::open(&dir.0)?;
        let db = Native::new(&store);
        assert_eq!(db.vgetattr(key, b"a")?, Some(Vec::new()));
        assert_eq!(db.vemb(key, b"a")?, Some(vec![0., 1.]));
        let err = db.vadd_with(key, b"b", &[1., 1.], options).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(db.vcard(key)?, 1);
        store.put(b"other", b"writable", None)?;
    }
    let store = DurableStore::open(&dir.0)?;
    assert!(store.read(b"other", |v| v == Some(&b"writable"[..]))?);
    let db = Native::new(&store);
    assert!(db.vsetattr(key, b"a", b"")?);
    assert_eq!(db.vgetattr(key, b"a")?, None);
    assert_eq!(db.vinfo(key)?.unwrap().attrs, 0);
    store.checkpoint()?;
    drop(store);
    let store = DurableStore::open(&dir.0)?;
    assert_eq!(Native::new(&store).vgetattr(key, b"a")?, None);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn imported_projection_survives_checkpoint_and_incremental_replay() -> std::io::Result<()> {
    use nazo_state::native::{
        Native, Quantization, VectorAdd, VectorSnapshotConfig, VectorSnapshotNode,
        encode_vector_snapshot,
    };
    let dir = Directory::new();
    let matrix = [1f32, 0., 0., 0., 2., 0.].map(f32::to_le_bytes).concat();
    let row = [1f32, 0.].map(f32::to_le_bytes).concat();
    let image = encode_vector_snapshot(
        VectorSnapshotConfig {
            encoding: Quantization::Float,
            dimensions: 2,
            input_dimensions: 3,
            m: 4,
            projection: Some(&matrix),
        },
        &[VectorSnapshotNode {
            id: 9,
            member: b"a",
            attributes: None,
            vector: &row,
            norm: 1.,
            range: 0.,
        }],
    )?;
    {
        let store = DurableStore::open(&dir.0)?;
        store.put(b"k", &image, None)?;
        assert_eq!(Native::new(&store).vcard(b"k")?, 1);
        store.checkpoint()?;
    }
    {
        let store = DurableStore::open(&dir.0)?;
        Native::new(&store).vadd_with(
            b"k",
            b"b",
            &[3., 4., 5.],
            VectorAdd {
                quantization: Quantization::Float,
                reduce: Some(2),
                m: 4,
                ..Default::default()
            },
        )?;
    }
    let store = DurableStore::open(&dir.0)?;
    let db = Native::new(&store);
    let v = db.vemb(b"k", b"b")?.unwrap();
    assert!((v[0] - 3.).abs() < 1e-5 && (v[1] - 8.).abs() < 1e-5);
    assert_eq!(db.vsim(b"k", &[3., 4., 5.], 1)?[0].0, b"b");
    Ok(())
}
