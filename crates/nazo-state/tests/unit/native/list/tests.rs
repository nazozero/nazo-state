use super::*;
use crate::ByteStore;
use std::collections::VecDeque;

#[cfg(feature = "key-watch")]
#[test]
fn full_range_trim_invalidates_watches_for_compact_and_paged_lists() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    for (key, count) in [(b"compact".as_slice(), 3), (b"paged", 256)] {
        db.rpush(key, &vec![b"item".as_slice(); count])?;
        let before = store.get_owned(key).unwrap();
        for (first, last) in [(0, -1), (-500, 500)] {
            let watches = store.watch_keys(&[key, b"missing"])?;
            db.ltrim(b"missing", first, last)?;
            assert_eq!(db.lrem(key, 0, b"absent")?, 0);
            assert!(watches[0].unchanged_at(std::time::Instant::now()));
            db.ltrim(key, first, last)?;
            assert!(!watches[0].unchanged_at(std::time::Instant::now()));
            assert!(watches[1].unchanged_at(std::time::Instant::now()));
            assert_eq!(store.get_owned(key).as_ref(), Some(&before));
        }
    }
    Ok(())
}

#[test]
fn ring_cursor_rejects_truncated_remaining_records_before_publication() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    for left in [false, true] {
        for gap in 0..8 {
            for wrapped in [false, true] {
                let mut raw = ring::encode(&[b"12345678"])?;
                let mut h = ring::Head::open(Some(&raw))?;
                if !left {
                    raw.copy_within(ring::HEADER..ring::HEADER + h.used, ring::HEADER + gap);
                }
                h.count = 2;
                h.used += gap;
                if wrapped {
                    h.head = h.capacity - 2;
                    raw[ring::HEADER..].rotate_right(h.head);
                }
                raw[..ring::HEADER].copy_from_slice(&h.bytes());
                store.set(b"list", &raw);
                assert!(
                    db.lmpop_bounded(b"list", left, 2, usize::MAX, usize::MAX)
                        .is_err()
                );
                assert_eq!(store.get_owned(b"list"), Some(raw));
            }
        }
    }
    for field in [2, 10, 18] {
        let mut raw = ring::encode(&[b"value"])?;
        raw[field..field + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(ring::View::open(Some(&raw)).is_err());
    }
    Ok(())
}

#[test]
fn ring_model_covers_wrap_growth_reclaim_and_non_deque_edits() -> io::Result<()> {
    let db = Native::new(ByteStore::new(4));
    let mut model = VecDeque::new();
    let mut seed = 0x8b71c9e53u64;
    for i in 0..600 {
        let value = vec![i as u8; i % 83];
        db.rpush(b"list", &[&value])?;
        model.push_back(value);
    }
    for step in 0..4000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let left = seed & 1 != 0;
        let value = vec![step as u8; [0, 1, 3, 7, 31, 127, 2048][(seed as usize >> 8) % 7]];
        match (seed >> 2) % 9 {
            0..=3 => {
                let other = [step as u8, 0];
                let count = if left {
                    model.push_front(value.clone());
                    model.push_front(other.to_vec());
                    db.lpush(b"list", &[&value, &other])?
                } else {
                    model.push_back(value.clone());
                    model.push_back(other.to_vec());
                    db.rpush(b"list", &[&value, &other])?
                };
                assert_eq!(count, model.len());
            }
            4..=5 => {
                let expected = if left {
                    model.pop_front()
                } else {
                    model.pop_back()
                };
                let got = if left {
                    db.lpop(b"list")?
                } else {
                    db.rpop(b"list")?
                };
                assert_eq!(got, expected);
            }
            6 if !model.is_empty() => {
                let index = (seed as usize >> 16) % model.len();
                db.lset(b"list", index as i64, &value)?;
                model[index] = value;
            }
            7 if !model.is_empty() => {
                let keep = model.len() / 2;
                db.ltrim(b"list", -(keep as i64), -1)?;
                if keep != 0 {
                    model.drain(..model.len() - keep);
                }
            }
            8 => {
                let before = model.len();
                model.retain(|v| v != &value);
                assert_eq!(db.lrem(b"list", 0, &value)?, before - model.len());
            }
            _ => {}
        }
        assert_eq!(db.llen(b"list")?, model.len());
        assert_eq!(db.lindex(b"list", -1)?, model.back().cloned());
        if step % 19 == 0 {
            assert_eq!(
                db.lrange(b"list", 0, -1)?,
                model.iter().cloned().collect::<Vec<_>>()
            );
        }
    }
    while let Some(value) = model.pop_front() {
        assert_eq!(db.lpop(b"list")?, Some(value));
    }
    assert!(!db.exists(b"list")?);
    Ok(())
}

#[test]
fn rejected_or_unwinding_journal_never_publishes_partial_ring() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    db.rpush(b"list", &[b"one", b"two"])?;
    let before = store.get_owned(b"list").unwrap();
    let prepare = |entry: Option<crate::EntryRef<'_, [u8]>>, _| {
        ring::push(
            entry.map(|entry| entry.value),
            &[b"next"],
            End::Left,
            PushCondition::CreateIfMissing,
        )
    };
    assert!(
        store
            .edit_bytes_after(b"list", prepare, |_, _| Err(io::Error::other(
                "rejected journal"
            )))
            .is_err()
    );
    assert_eq!(store.get_owned(b"list"), Some(before.clone()));
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.edit_bytes_after(b"list", prepare, |_, _| panic!("journal unwind"));
    }));
    assert!(panic.is_err());
    assert_eq!(store.get_owned(b"list"), Some(before));
    assert!(db.lmpop_bounded(b"list", true, 2, 10, 67).is_err());
    assert_eq!(
        db.lrange(b"list", 0, -1)?,
        [b"one".to_vec(), b"two".to_vec()]
    );
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn deque_delta_wal_reopens_and_checkpoint_retains_logical_order() -> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("nazo-ring-delta-{SYNC}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        drop(crate::WriteStore::open_with_shards(&dir, 2)?);
        let store = crate::PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        let db = Native::new(&store);
        let value = [7; 32];
        let seed: Vec<_> = (0..4096).map(|_| value.as_slice()).collect();
        db.rpush(b"list", &seed)?;
        let wal = dir.join("state.wal");
        let growth_before = std::fs::metadata(&wal)?.len();
        db.lpush(b"list", &[&value])?;
        db.rpop(b"list")?;
        let growth_bytes = std::fs::metadata(&wal)?.len() - growth_before;
        // Promotion and the first two edits must not journal the old list.
        assert!((40..256).contains(&growth_bytes), "{growth_bytes}");
        let before = std::fs::metadata(&wal)?.len();
        for i in 0..128u8 {
            db.lpush(b"list", &[&[i]])?;
            db.rpop(b"list")?;
        }
        assert!(std::fs::metadata(&wal)?.len() - before < 40_000);
        let expected = db.lrange(b"list", 0, -1)?;
        drop(store);
        for _ in 0..2 {
            let store = crate::PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
            let db = Native::new(&store);
            assert_eq!(db.lrange(b"list", 0, -1)?, expected);
            store.checkpoint()?;
        }
        std::fs::remove_dir_all(dir)
    }
    run::<false>()?;
    run::<true>()
}

#[cfg(feature = "persistence")]
#[test]
fn ordered_ring_edits_reuse_one_private_value_and_keep_individual_redos() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-ring-batch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = crate::WriteStore::open_with_shards(&dir, 2)?;
    let db = Native::new(&store);
    let initial = vec![b"x".as_slice(); 4096];
    db.rpush(b"list", &initial)?;
    db.lpush(b"list", &[b"x"])?;
    db.rpop(b"list")?;
    let old = db.lrange(b"list", 0, -1)?;
    let stage = |batch: &mut crate::OrderedBatch<'_>| {
        let mut first = None;
        for _ in 0..32 {
            let (edit, _) = ring::push(
                batch.entry(0).map(|e| e.value),
                &[b"a"],
                End::Left,
                PushCondition::CreateIfMissing,
            )?;
            batch.edit_bytes(0, edit)?;
            batch.finish_command()?;
            let current = batch.entry(0).unwrap().value.as_ptr();
            assert_eq!(*first.get_or_insert(current), current);
        }
        assert!(batch.staged_bytes() < 10_000);
        Ok(())
    };
    let rejected = store.ordered_batch(&[b"list"], |batch| {
        stage(batch)?;
        Err::<(), _>(io::Error::other("rollback"))
    });
    assert!(rejected.is_err());
    assert_eq!(db.lrange(b"list", 0, -1)?, old);
    store.ordered_batch(&[b"list"], stage)?;
    let expected = db.lrange(b"list", 0, -1)?;
    drop(store);
    let store = crate::WriteStore::open_with_shards(&dir, 2)?;
    assert_eq!(Native::new(&store).lrange(b"list", 0, -1)?, expected);
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[test]
fn wrapped_list_push_and_bounded_pops_keep_the_same_deadline() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let at = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let original = ring::encode(&[&b"123"[..], b"456"])?;
    for head in [0, 1, 4, 28, 60, 63] {
        let mut bytes = original.clone();
        let mut h = ring::Head::open(Some(&bytes))?;
        bytes[ring::HEADER..].rotate_right(head);
        h.head = head;
        bytes[..ring::HEADER].copy_from_slice(&h.bytes());
        for left in [true, false] {
            store.put(b"queue", &bytes, Some(at))?;
            let before = store.memory_usage();
            let values = [&b"\x00\xff"[..], b"0123456"];
            if left {
                db.lpush(b"queue", &values)?;
            } else {
                db.rpush(b"queue", &values)?;
            }
            let ready = store.get_owned(b"queue");
            let pop = |n| {
                if left {
                    db.lpop_bounded(b"queue", n)
                } else {
                    db.rpop_bounded(b"queue", n)
                }
            };
            assert!(pop(6).is_err());
            assert!(db.lmpop_bounded(b"queue", left, 2, 7, 72).is_err());
            assert_eq!(store.get_owned(b"queue"), ready);
            assert_eq!(pop(7)?, Some(values[1].to_vec()));
            assert_eq!(pop(2)?, Some(values[0].to_vec()));
            assert_eq!(db.lrange(b"queue", 0, -1)?, [b"123", b"456"]);
            assert_eq!(store.memory_usage(), before);
            store.read_entry(b"queue", |row| {
                assert_eq!(row.unwrap().expires_at, Some(at))
            });
        }
    }
    Ok(())
}

#[test]
fn segmented_list_publishes_only_successful_edits() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    let k = b"long-list-key-over-sixteen";
    let mut model: VecDeque<Vec<u8>> = (0..265u32).map(|i| i.to_le_bytes().to_vec()).collect();
    db.rpush(k, &model.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
    db.lpush(k, &[b"first", b"", b"second"])?;
    for x in [b"first".as_slice(), b"", b"second"] {
        model.push_front(x.to_vec())
    }
    let raw = store.get_owned(k).unwrap();
    assert!(db.lmpop_bounded(k, true, 7, 100, 105).is_err());
    assert!(db.lset(k, -1000, b"out").is_err());
    assert_eq!(store.get_owned(k), Some(raw.clone()));
    for i in 0..99 {
        assert_eq!(db.rpop(k)?, model.pop_back());
        let v = vec![0; i];
        db.lpush(k, &[&v])?;
        model.push_front(v);
    }
    for j in [0, 63, 64, 128, 264] {
        let b = [0xff; 23];
        db.lset(k, j as i64, &b)?;
        model[j] = b.to_vec();
    }
    assert_eq!(db.lrem(k, -2, &[0xff; 23])?, 2);
    model.remove(264);
    model.remove(128);
    db.linsert(k, &[0xff; 23], b"after", false)?;
    model.insert(1, b"after".to_vec());
    assert_eq!(db.lrange(k, 0, -1)?, Vec::from(model));
    let bytes = store.get_owned(k).unwrap();
    store.set(b"copy", &bytes);
    assert_eq!(db.lrange(k, 0, -1)?, db.lrange(b"copy", 0, -1)?);
    db.ltrim(k, 7, 1)?;
    assert_eq!(store.get_owned(k), None);
    assert_eq!(db.lpush_exists(k, &[b"x"], true)?, 0);
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn paged_list_replays_bulk_edits_and_empty_deletion() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("nazo-list-redo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let open = || crate::WriteStore::open_with_shards(&path, 2);
    let k = b"list";
    let data: Vec<_> = (0..4096u32)
        .map(|i| {
            if i % 2 == 0 {
                vec![0]
            } else {
                i.to_le_bytes().to_vec()
            }
        })
        .collect();
    let refs: Vec<_> = data.iter().map(Vec::as_slice).collect();
    let expected = {
        let store = open()?;
        let api = Native::new(&store);
        api.rpush(k, &refs)?;
        api.lpush(k, &refs)?;
        assert_eq!(api.lrem(k, 0, &[0])?, 4096);
        assert_eq!(api.linsert(k, &1u32.to_le_bytes(), b"", false)?, 4097);
        let prefix = store.written_prefix()?.sequence();
        api.ltrim(k, 0, -1)?;
        assert_eq!(store.written_prefix()?.sequence(), prefix);
        let expected = api.lrange(k, 0, -1)?;
        assert_eq!(expected[0], 4095u32.to_le_bytes());
        assert_eq!(expected[2048], b"");
        store.durability_barrier()?;
        expected
    };
    {
        let store = open()?;
        let api = Native::new(&store);
        assert_eq!(api.lrange(k, 0, -1)?, expected);
        store.checkpoint()?;
        api.ltrim(k, 1, 0)?;
        store.durability_barrier()?;
    }
    assert!(!Native::new(&open()?).exists(k)?);
    std::fs::remove_dir_all(path)
}

#[test]
fn rotating_shrunken_list_keeps_order_across_partial_ends() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let k = b"fifo";
    let values: Vec<_> = (0..260u32).map(|v| v.to_le_bytes()).collect();
    db.rpush(k, &values.iter().map(|v| v.as_slice()).collect::<Vec<_>>())?;
    db.ltrim(k, 0, 7)?;
    for _ in 0..100 {
        for item in &values[..8] {
            assert_eq!(db.lpop(k)?.as_deref(), Some(item.as_slice()));
            assert_eq!(db.rpush(k, &[item])?, 8);
        }
    }
    assert_eq!(db.lrange(k, 0, -1)?, values[..8]);
    Ok(())
}

#[test]
fn bulk_creation_and_direct_push_share_list_order_and_raw_access() -> io::Result<()> {
    let store = ByteStore::new(1);
    let db = Native::new(&store);
    let vals: Vec<_> = (0..259u32).map(|i| i.to_be_bytes()).collect();
    let args: Vec<_> = vals.iter().map(|v| v.as_slice()).collect();
    for (key, left) in [
        (b"k".as_slice(), false),
        (b"a key longer than sixteen bytes", true),
    ] {
        assert_eq!(db.lpush_exists(key, &args, left)?, 0);
        assert_eq!(
            if left {
                db.lpush(key, &args)?
            } else {
                db.rpush(key, &args)?
            },
            args.len()
        );
        let mut expected = args.clone();
        if left {
            expected.reverse()
        }
        let raw = store.get_owned(key).unwrap();
        assert!(db.lpush(key, &[]).is_err());
        assert_eq!(store.get_owned(key).unwrap(), raw);
        assert_eq!(db.lrange(key, 0, -1)?, expected);
        db.lpush(key, &[b"", b"front"])?;
        db.rpush(key, &[b"end"])?;
        expected.splice(0..0, [b"front".as_slice(), b""]);
        expected.push(b"end");
        let bytes = store.get_owned(key).unwrap();
        assert_ne!(bytes, raw);
        store.set(b"copy", &bytes);
        assert_eq!(db.lrange(b"copy", 0, -1)?, expected);
        assert_eq!(db.lrange(key, 0, -1)?, expected);
    }
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn journal_indices_must_not_wrap_to_zero() -> io::Result<()> {
    let base = pages::Pages::load(&ring::encode(&[b"value"])?, false)?;
    for (tag, first, second) in [(128, 1u64 << 32, 1u64), (132, 1, 1 << 32)] {
        let mut log = vec![tag];
        log.extend_from_slice(&first.to_le_bytes());
        log.extend_from_slice(&second.to_le_bytes());
        assert!(base.patch().apply(&base, &log).is_err());
    }
    Ok(())
}

#[test]
fn counted_pops_and_directional_positions_share_one_list_view() -> io::Result<()> {
    let db = Native::new(ByteStore::new(1));
    for count in [5, 260] {
        let key = count.to_string();
        let key = key.as_bytes();
        assert!(db.lmpop_existing_bounded(key, true, 0, 10, 100)?.is_none());
        let mut values = vec![b"-".as_slice(); count];
        for i in [0, 1, count - 1] {
            values[i] = b"x";
        }
        db.rpush(key, &values)?;
        assert_eq!(
            db.lmpop_existing_bounded(key, false, 0, 10, 100)?,
            Some(vec![])
        );
        assert_eq!(db.lpos(key, b"x", 1, None, 0)?, [0]);
        assert_eq!(db.lpos(key, b"x", -1, Some(0), 0)?, [count - 1, 1, 0]);
        assert_eq!(db.lpos(key, b"x", -2, Some(1), 0)?, [1]);
        assert!(db.lpos(key, b"x", -2, Some(0), 2)?.is_empty());
        assert!(db.lmpop_existing_bounded(key, true, 2, 10, 1).is_err());
        assert_eq!(db.llen(key)?, count);
        assert_eq!(
            db.lmpop_existing_bounded(key, true, 2, 10, 100)?,
            Some(vec![b"x".to_vec(); 2])
        );
    }
    Ok(())
}
