use super::*;

#[test]
fn compact_deltas_can_only_reuse_the_same_stable_deadline() {
    let at = Instant::now();
    let other = at + Duration::from_secs(1);
    for fixed in [false, true] {
        assert!(wire::can_reuse_preimage(None, None, fixed));
        assert!(!wire::can_reuse_preimage(Some(at), None, fixed));
        assert!(!wire::can_reuse_preimage(None, Some(at), fixed));
        assert!(!wire::can_reuse_preimage(Some(at), Some(other), fixed));
        assert_eq!(wire::can_reuse_preimage(Some(at), Some(at), fixed), fixed);
    }
}

#[test]
fn frame_clock_is_lazy_and_shared_by_put_and_container_effects() -> io::Result<()> {
    let wall = SystemTime::UNIX_EPOCH;
    let mono = Instant::now();
    let at = Some(mono + Duration::from_secs(60));
    let calls = std::cell::Cell::new(0u64);
    let read = || {
        calls.set(calls.get() + 1);
        Ok((wall + Duration::from_secs(calls.get()), mono))
    };
    let mut times = wire::frame_times(read);
    put_operation(b"permanent", b"value", None, &mut times)?;
    assert_eq!(calls.get(), 0);
    let mut fields = crate::native::FieldEdits::new();
    fields.push((b"f".to_vec(), crate::native::FieldState::Value(vec![1], 0)));
    let scores = [(b"m".to_vec(), Some(1.0))];
    let ops = [
        put_operation(b"timed", b"value", at, &mut times)?,
        WriteStore::hash_operation(b"hash", &fields, 1, 2, at, false, &mut times)?,
        WriteStore::score_operation(b"zset", &scores, 1, 2, at, false, &mut times)?,
    ];
    assert_eq!(calls.get(), 1);
    let bytes = postcard::to_stdvec(&ops[..]).unwrap();
    let decoded: Vec<Operation<&[u8], &[u8]>> = postcard::from_bytes(&bytes).unwrap();
    let expected = absolute_deadline(at, wall + Duration::from_secs(1), mono)?;
    assert_eq!(decoded.len(), ops.len());
    assert!(decoded.iter().all(|op| op.expires_at() == expected));
    put_operation(b"next", b"value", at, wire::frame_times(read))?;
    assert_eq!(calls.get(), 2);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn expired_vector_consumes_its_chunks_before_the_next_snapshot_row() -> io::Result<()> {
    let wall = SystemTime::UNIX_EPOCH;
    let mono = Instant::now();
    let ttl = Duration::from_secs(1);
    let mut table = ByteStore::new(1);
    table.restore(b"v", Some(b"old"), None, false);
    let mut reader = recovery::SnapshotReader {
        _dir: None,
        pending: None,
    };
    let mut apply =
        |op: Operation<&[u8], &[u8]>| op.replay(&mut table, wall + ttl, mono, Some(&mut reader));
    apply(Operation::VectorBegin {
        key: b"v",
        dim: 1,
        input_dim: 1,
        m: 16,
        ef: 64,
        enc: 0,
        start_vec: &1.0f32.to_le_bytes(),
        projection: b"",
        expires_at: absolute_deadline(Some(mono + ttl), wall, mono)?,
        no_evict: false,
    })?;
    for kind in [1, 3] {
        apply(Operation::VectorChunk {
            key: b"v",
            kind,
            data: b"",
        })?;
    }
    apply(Operation::Put {
        key: b"next",
        value: b"live",
        expires_at: None,
        no_evict: false,
    })?;
    assert!(reader.pending.is_none());
    assert!(table.get_owned(b"v").is_none());
    assert_eq!(
        table.get_owned(b"next").as_deref(),
        Some(b"live".as_slice())
    );
    Ok(())
}

#[test]
fn compact_field_replays_permanent_images_and_checkpoint_suffixes() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("nazo-field-redo-{SYNC}-{}", std::process::id()));
        // Initialize an ordinary WAL, also for Sync on Linux.
        drop(WriteStore::open_with_shards(&dir, 2)?);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        let key = b"field";
        let mut expected = vec![0x35; 96 * 1024];
        let offset = 70_000;
        db.put(key, &expected, None)?;
        let length = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
        let before = length()?;
        assert!(db.edit_field(key, offset, |f: &mut [u8; 4]| {
            *f = *b"redo";
            Ok(())
        })?);
        assert!(length()? - before < 100);
        expected[offset..offset + 4].copy_from_slice(b"redo");
        let before = length()?;
        assert!(
            db.edit_field(key, usize::MAX, |_: &mut [u8; 1]| Ok(()))
                .is_err()
        );
        assert!(!db.edit_field(b"gone", 0, |_: &mut [u8; 1]| Ok(()))?);
        let rejected = db.edit_field(key, offset, |f: &mut [u8; 1]| {
            f[0] = 0;
            Err(io::Error::other("cancel"))
        });
        assert!(rejected.is_err());
        assert_eq!(length()?, before);
        drop(db);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        db.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
        db.checkpoint()?;
        assert!(db.edit_field(key, offset, |f: &mut [u8; 4]| {
            *f = *b"next";
            Ok(())
        })?);
        expected[offset..offset + 4].copy_from_slice(b"next");
        drop(db);
        let db = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        db.read(key, |v| assert_eq!(v, Some(expected.as_slice())))?;
        drop(db);
        std::fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn compact_field_rejects_missing_timed_and_out_of_range_bases() {
    let mut inner = ByteStore::new(1);
    let mono = Instant::now();
    let apply = |inner: &mut ByteStore, offset| {
        Operation::Field {
            key: &b"k"[..],
            offset,
            bytes: &b"xy"[..],
        }
        .replay(inner, SystemTime::UNIX_EPOCH, mono, None)
    };
    assert_eq!(
        apply(&mut inner, 0).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    inner.restore(
        b"k",
        Some(b"1234"),
        Some(mono + Duration::from_secs(60)),
        false,
    );
    assert!(apply(&mut inner, 1).is_err());
    inner.restore(b"k", Some(b"1234"), None, false);
    assert!(apply(&mut inner, usize::MAX).is_err());
    assert!(apply(&mut inner, 3).is_err());
    apply(&mut inner, 2).unwrap();
    assert_eq!(inner.get_owned(b"k").as_deref(), Some(&b"12xy"[..]));
}

#[cfg(feature = "fixed-clock")]
#[test]
fn fixed_clock_field_reopens_at_its_exact_absolute_deadline() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-timed-field-redo-{}", std::process::id()));
    let clock = crate::FixedClock::new();
    let stamp = SystemTime::now() + Duration::from_secs(3600);
    let at = clock.to_instant(stamp).unwrap();
    let db = WriteStore::open_with_shards_and_clock(&dir, 2, clock)?;
    let mut expected = vec![0x35; 4096];
    db.put(b"k", &expected, Some(at))?;
    let wal = dir.join("state.wal");
    let before = std::fs::metadata(&wal)?.len();
    assert!(db.edit_field(b"k", 51, |f: &mut [u8; 2]| {
        *f = *b"XY";
        Ok(())
    })?);
    assert!(std::fs::metadata(wal)?.len() - before < 100);
    expected[51..53].copy_from_slice(b"XY");
    drop(db);
    // Windows FILETIME represents wall time in 100 ns ticks.
    let tick = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
    assert!(stamp - tick < stamp && stamp < stamp + tick);
    // The future monotonic anchor keeps execution time outside the boundary check.
    for (wall, live) in [(stamp - tick, true), (stamp, false), (stamp + tick, false)] {
        let mono = Instant::now() + Duration::from_secs(3600);
        let db = WriteStore::open_at(&dir, 2, wall, mono, None)?;
        db.read(b"k", |row| {
            assert_eq!(row, live.then_some(expected.as_slice()))
        })?;
    }
    std::fs::remove_dir_all(dir)
}

#[test]
fn live_timed_field_requires_its_exact_predecessor_deadline() {
    let wall = SystemTime::UNIX_EPOCH;
    let mono = Instant::now();
    let delta = Duration::from_secs(60);
    let mut inner = ByteStore::new(1);
    let apply = |inner: &mut ByteStore| {
        Operation::TimedField {
            key: &b"k"[..],
            offset: 1,
            expires_at: absolute_deadline(Some(mono + delta), wall, mono)
                .unwrap()
                .unwrap(),
            bytes: &b"X"[..],
        }
        .replay(inner, wall, mono, None)
    };
    assert!(apply(&mut inner).is_err());
    inner.restore(b"k", Some(b"ABC"), None, false);
    assert!(apply(&mut inner).is_err());
    inner.restore(
        b"k",
        Some(b"ABC"),
        Some(mono + delta + Duration::from_nanos(1)),
        false,
    );
    assert!(apply(&mut inner).is_err());
    inner.restore(b"k", Some(b"ABC"), Some(mono + delta), false);
    apply(&mut inner).unwrap();
    assert_eq!(inner.get_owned(b"k").as_deref(), Some(&b"AXC"[..]));
}

#[test]
fn deadline_redo_rejects_a_live_extension_without_a_body() {
    let epoch = SystemTime::UNIX_EPOCH;
    let mono = Instant::now();
    let mut table = ByteStore::new(1);
    table.restore(
        b"k",
        Some(b"current"),
        Some(mono + Duration::from_secs(20)),
        false,
    );
    let op = Operation::Deadline {
        key: &b"k"[..],
        expires_at: absolute_deadline(Some(mono + Duration::from_secs(21)), epoch, mono)
            .unwrap()
            .unwrap(),
    };
    assert_eq!(
        op.replay(&mut table, epoch, mono, None).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn set_redo_and_checkpoint() -> io::Result<()> {
    use crate::native::Native;
    fn check<const SYNC: bool>() -> io::Result<()> {
        let path =
            std::env::temp_dir().join(format!("nazo-set-redo-{SYNC}-{}", std::process::id()));
        drop(WriteStore::open_with_shards(&path, 4)?);
        let open = || PersistentStore::<SYNC>::open_with_shards(&path, 4);
        let length = || std::fs::metadata(path.join("state.wal")).map(|m| m.len());
        let data: Vec<_> = (0u64..512).map(u64::to_be_bytes).collect();
        let xs: Vec<_> = data.iter().map(|x| x.as_slice()).collect();
        for k in [b"k".as_slice(), b"a longer key in the same logical store"] {
            {
                let db = open()?;
                let c = Native::new(&db);
                assert_eq!(c.sadd(k, &xs)?, 512);
                let start = length()?;
                assert_eq!(c.srem(k, &[xs[255]])?, 1);
                assert_eq!(c.srem(k, &[xs[255]])?, 0);
                assert_eq!(c.sadd(k, &[b"new", b"new", b"extra"])?, 2);
                assert_eq!(c.srem(k, &[b"extra"])?, 1);
                assert!(length()? - start < 512);
                db.durability_barrier()?;
            }
            {
                let db = open()?;
                let c = Native::new(&db);
                assert_eq!(c.scard(k)?, 512);
                assert!(!c.sismember(k, xs[255])?);
                assert!(c.sismember(k, b"new")?);
                db.checkpoint()?;
                assert_eq!(c.srem(k, &[b"new"])?, 1);
                db.durability_barrier()?;
            }
            let db = open()?;
            let c = Native::new(&db);
            assert_eq!(c.scard(k)?, 511);
            assert!(!c.sismember(k, b"new")?);
        }
        std::fs::remove_dir_all(path)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn set_redo_failure_does_not_publish() {
    use crate::native::Native;
    let dir = std::env::temp_dir().join(format!("nazo-fail-set-{}", std::process::id()));
    let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
    journal.fail_writes();
    let store = PersistentStore::<true> {
        inner: ByteStore::new(4),
        #[cfg(target_os = "linux")]
        put_lanes: Box::default(),
        journal: Committer::new(journal),
        checkpoint: parking_lot::Mutex::new(None),
        #[cfg(feature = "fixed-clock")]
        clock: None,
    };
    let data: Vec<_> = (0u32..256).map(u32::to_be_bytes).collect();
    let xs: Vec<_> = data.iter().map(|x| x.as_slice()).collect();
    Native::new(&store.inner).sadd(b"s", &xs).unwrap();
    let c = Native::new(&store);
    assert!(c.sadd(b"s", &[b"lost"]).is_err());
    assert!(c.scard(b"s").is_err());
    assert_eq!(Native::new(&store.inner).scard(b"s").unwrap(), 256);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hash_replay_switches_format_when_the_last_field_deadline_is_removed() -> io::Result<()> {
    use hash_redo::ResultField;
    let stamp = 4_000_000_000_000;
    let keys: Vec<_> = (0..64u8).map(|i| [i]).collect();
    for count in [1, 63, 64] {
        let keys = &keys[..count];
        let image = |timed| {
            let rows = keys.iter().rev().map(|k| {
                let expiry = (timed && k[0] == 0).then_some(stamp);
                (k.as_slice(), b"v".as_slice(), expiry)
            });
            let Change::Put { value, .. } = crate::native::encode_hash_expirations(rows).unwrap()
            else {
                panic!("nonempty hash");
            };
            value
        };
        let (timed, plain) = (image(true), image(false));
        assert_eq!(timed[1], if count < 64 { b'e' } else { b'E' });
        assert_eq!(plain[1], if count < 64 { b'h' } else { b'H' });
        let mut table = ByteStore::new(1);
        let edits: Vec<_> = keys
            .iter()
            .map(|k| {
                let expiry = if k[0] == 0 { stamp } else { 0 };
                (k.as_slice(), ResultField::Set(b"v".as_slice(), expiry))
            })
            .collect();
        hash_redo::apply_delta(&mut table, b"k", None, timed.len(), &edits, None, false)?;
        assert_eq!(table.get_owned(b"k").as_deref(), Some(timed.as_slice()));
        hash_redo::apply_delta(
            &mut table,
            b"k",
            Some(timed.len()),
            plain.len(),
            &[(keys[0].as_slice(), ResultField::ExpireAt(0))],
            None,
            false,
        )?;
        assert_eq!(table.get_owned(b"k").as_deref(), Some(plain.as_slice()));
    }
    Ok(())
}

#[test]
fn hash_delta_round_trip_across_promotion_checkpoint_and_demotion() -> io::Result<()> {
    use crate::native::{HashExpireCondition, Native};
    let dir = std::env::temp_dir().join(format!("nazo-hash-redo-{}", std::process::id()));
    let key = b"long binary hash row\0\xff";
    let names: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    let all: Vec<_> = names
        .iter()
        .map(|k| (k.as_slice(), b"1234567890123456".as_slice()))
        .collect();
    let deadline = 4_000_000_000_000;
    let size = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
    {
        let db = WriteStore::open_with_shards(&dir, 4)?;
        let api = Native::new(&db);
        api.hset_multiple(key, &all[..128])?;
        let before = size()?;
        assert_eq!(api.hset(key, &names[1], b"1")?, 0);
        assert!(size()? - before < 128);
        api.hset_multiple(key, &all[128..])?;
        let before = size()?;
        assert_eq!(
            api.hfield_expire(
                key,
                &[&names[0]],
                Some(deadline),
                HashExpireCondition::Always
            )?,
            [1]
        );
        assert!(size()? - before < 128);
        db.durability_barrier()?;
    }
    {
        let db = WriteStore::open_with_shards(&dir, 4)?;
        let api = Native::new(&db);
        assert_eq!(api.hlen(key)?, 512);
        assert_eq!(api.hget(key, &names[1])?, Some(b"1".to_vec()));
        api.hset(key, &names[2], b"")?;
        db.checkpoint()?;
        let remove: Vec<_> = names[3..].iter().map(|k| k.as_slice()).collect();
        assert_eq!(api.hdel(key, &remove)?, 509);
        db.durability_barrier()?;
    }
    {
        let db = WriteStore::open_with_shards(&dir, 4)?;
        let api = Native::new(&db);
        assert_eq!(api.hlen(key)?, 3);
        assert_eq!(api.hget(key, &names[2])?, Some(vec![]));
        assert_eq!(
            api.hfield_ttls(key, &[&names[0]], true, false)?,
            [deadline as i64]
        );
    }
    std::fs::remove_dir_all(dir)
}

#[test]
fn terminal_scores_replay_across_promotion_pop_and_checkpoint() -> io::Result<()> {
    use crate::native::{Native, ZAddOptions};
    let dir = std::env::temp_dir().join(format!("nazo-score-redo-{}", std::process::id()));
    let k = b"long key\0binary zset\xff";
    let keys: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    let vals: Vec<_> = keys
        .iter()
        .enumerate()
        .map(|(i, m)| (i as f64, m.as_slice()))
        .collect();
    let size = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
    {
        let db = WriteStore::open_with_shards(&dir, 8)?;
        let scores = Native::new(&db);
        scores.zadd_multiple(k, &vals[..8])?;
        scores.zadd_multiple(k, &vals[8..])?;
        let before = size()?;
        assert_eq!(
            scores
                .zadd_options(
                    k,
                    &[(-513.125, &keys[511])],
                    ZAddOptions {
                        increment: true,
                        ..Default::default()
                    }
                )?
                .2,
            Some(-2.125)
        );
        assert!(size()? - before < 128);
        db.durability_barrier()?;
    }
    {
        let db = WriteStore::open_with_shards(&dir, 8)?;
        let scores = Native::new(&db);
        assert_eq!(scores.zscore(k, &keys[511])?, Some(-2.125));
        assert_eq!(scores.zpop(k, 1, false)?, [(keys[511].to_vec(), -2.125)]);
        db.checkpoint()?;
        assert_eq!(scores.zpop(k, 480, true)?.len(), 480);
        db.durability_barrier()?;
    }
    {
        let db = WriteStore::open_with_shards(&dir, 8)?;
        let scores = Native::new(&db);
        assert_eq!(scores.zcard(k)?, 31);
        assert_eq!(scores.zrange(k, 0, -1)?, &keys[..31]);
    }
    std::fs::remove_dir_all(dir)
}

#[test]
fn stream_pages_replay_holes_and_exact_ids() -> io::Result<()> {
    use crate::native::Native;
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("nazo-stream-pages-{SYNC}-{}", std::process::id()));
        drop(WriteStore::open_with_shards(&dir, 8)?);
        let k = b"stream-pages-test-long-key";
        let ids = (1..=907)
            .map(|i| format!("{i}-0").into_bytes())
            .collect::<Vec<_>>();
        let mut image = Vec::new();
        {
            let db = PersistentStore::<SYNC>::open_with_shards(&dir, 8)?;
            let a = Native::new(&db);
            let size = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
            for id in &ids[..905] {
                let got = a.xadd(k, id, &[(b"f", id), (b"z", b"x")])?;
                assert_eq!(*id, got);
            }
            let before = size()?;
            assert_eq!(a.xdel(k, &[&ids[0], &ids[357], &ids[904], &ids[0]])?, 3);
            assert_eq!(a.xadd(k, &ids[905], &[(b"f", b"v")])?, ids[905]);
            assert!(size()? - before < 256);
            assert_eq!(
                a.xdel(
                    k,
                    &ids[100..200].iter().map(Vec::as_slice).collect::<Vec<_>>()
                )?,
                100
            );
            db.read(k, |r| image = r.unwrap().to_vec())?;
            db.durability_barrier()?;
        }
        for snap in [false, true] {
            let db = PersistentStore::<SYNC>::open_with_shards(&dir, 8)?;
            let a = Native::new(&db);
            db.read(k, |r| assert_eq!(r.unwrap(), image))?;
            if !snap {
                assert_eq!(a.xlen(k)?, 803);
                assert_eq!(a.xrange(k, b"100", b"201", None)?.len(), 2);
                db.checkpoint()?;
                assert_eq!(
                    a.xdel(k, &ids[..906].iter().map(Vec::as_slice).collect::<Vec<_>>())?,
                    803
                );
                assert_eq!(a.xlen(k)?, 0);
                assert!(a.xadd(k, &ids[905], &[(b"k", b"v")]).is_err());
                assert_eq!(a.xadd(k, &ids[906], &[(b"k", b"v")])?, ids[906]);
                db.read(k, |r| image = r.unwrap().to_vec())?;
                db.durability_barrier()?;
            } else {
                assert_eq!(a.xlen(k)?, 1);
            }
        }
        std::fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn stream_directories_reopen_without_rewriting_records() -> io::Result<()> {
    use crate::native::{
        Native, StreamAddOptions, StreamDelivery, StreamProducer, StreamThreshold, StreamTrim,
    };
    let dir = std::env::temp_dir().join(format!("stream-consumers-{}", std::process::id()));
    let k = b"log";
    let producer = StreamProducer {
        producer: b"p",
        id: Some(b"once"),
    };
    let request = || StreamDelivery {
        group: b"g",
        consumer: b"c",
        after: b">",
        count: 2,
        no_ack: false,
    };
    let id;
    {
        let db = WriteStore::open_with_shards(&dir, 8)?;
        let a = Native::new(&db);
        for i in 1..=1000 {
            a.xadd(k, format!("{i}-0").as_bytes(), &[(b"f", b"value")])?;
        }
        db.checkpoint()?;
        let size = || std::fs::metadata(dir.join("state.wal")).map(|m| m.len());
        let before = size()?;
        a.xgroup_create(k, b"g", b"0", false)?;
        assert!(
            a.visit_xreadgroup(k, request(), |_, _| Err(io::Error::other("abort reply")))
                .is_err()
        );
        assert_eq!(a.xpending(k, b"g")?.count, 0);
        assert_eq!(a.visit_xreadgroup(k, request(), |_, _| Ok(()))?, 2);
        id = a
            .xadd_options(
                k,
                b"*",
                &[(b"f", b"value")],
                StreamAddOptions {
                    producer: Some(producer),
                    ..Default::default()
                },
            )?
            .unwrap();
        assert_eq!(a.xdel(k, &[b"1-0"])?, 1);
        assert!(size()? - before < 2048);
        db.durability_barrier()?;
    }
    for snap in [false, true] {
        let db = WriteStore::open_with_shards(&dir, 8)?;
        let a = Native::new(&db);
        assert_eq!(a.xpending(k, b"g")?.count, if snap { 1 } else { 2 });
        let options = StreamAddOptions {
            producer: Some(producer),
            trim: Some(StreamTrim {
                threshold: StreamThreshold::MaxLen(0),
                approximate_limit: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            a.xadd_options(k, b"*", &[(b"f", b"new")], options)?
                .as_deref(),
            Some(id.as_slice())
        );
        assert_eq!(a.xlen(k)?, 1000);
        if !snap {
            assert_eq!(a.xack(k, b"g", &[b"1-0"])?, 1);
            db.checkpoint()?;
        }
    }
    std::fs::remove_dir_all(dir)
}

#[test]
fn checkpoint_of_shrunken_list_accepts_subsequent_sequence_deltas() -> io::Result<()> {
    use crate::native::Native;
    fn check<const SYNC: bool>(timed: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-shrunk-list-{SYNC}-{timed}-{}",
            std::process::id()
        ));
        if dir.try_exists()? {
            std::fs::remove_dir_all(&dir)?;
        }
        let deadline = timed.then(|| Instant::now() + Duration::from_secs(3600));
        let key = b"m0:growl";
        {
            let db = PersistentStore::<SYNC>::open_with_shards(&dir, 8)?;
            let a = Native::new(&db);
            for i in 0..256 {
                a.lpush(key, &[i.to_string().as_bytes()])?;
            }
            for _ in 0..251 {
                a.rpop(key)?;
            }
            if timed {
                db.ordered_batch(&[key], |batch| {
                    batch.expire(0, deadline)?;
                    batch.finish_command()
                })?;
            }
            db.checkpoint()?;
            assert_eq!(a.rpop(key)?.as_deref(), Some(b"251".as_slice()));
            a.lpush(key, &[b"extra"])?;
        }
        for _ in 0..2 {
            let db = PersistentStore::<SYNC>::open_with_shards(&dir, 8)?;
            let a = Native::new(&db);
            assert_eq!(db.resident_len()?, 1);
            match (deadline, db.expiration(key)?) {
                (Some(at), Some(Some(actual))) => {
                    assert!(actual.max(at).duration_since(actual.min(at)) < Duration::from_secs(1));
                }
                (None, Some(None)) => {}
                pair => panic!("unexpected list deadline {pair:?}"),
            }
            assert_eq!(
                a.lrange(key, 0, -1)?,
                [b"extra".as_slice(), b"255", b"254", b"253", b"252"]
            );
            db.checkpoint()?;
        }
        std::fs::remove_dir_all(dir)
    }
    for timed in [false, true] {
        check::<true>(timed)?;
        check::<false>(timed)?;
    }
    Ok(())
}
