use super::*;
use crate::{AccessConfig, AccessMode, AccessNoTouch, ByteStore, Change, MemoryIntrospection};
use std::time::Duration;

// Reconcile the existing table MemoryUsage contract. Process RSS and control
// allocations outside that contract are measured separately.
fn check(store: &ByteStore) {
    let (mut payload, mut keys) = (0, 0);
    let mut allocated = std::mem::size_of::<ByteStore>()
        + store.shards.len() * std::mem::size_of::<super::super::Shard>()
        + std::mem::size_of::<super::super::usage::Totals>()
        + std::mem::size_of::<super::super::access::Settings>()
        + 4 * std::mem::size_of::<usize>();
    for shard in &store.shards {
        let table = shard.table.read();
        allocated += table.memory_usage().allocated_bytes;
        table.short.assert_accounting();
        assert_eq!(
            table.heap.allocated,
            table
                .heap
                .rows
                .iter()
                .fold(Footprint::default(), |sum, row| sum + row.body.footprint())
        );
        assert_eq!(
            table.long.allocated,
            table
                .long
                .rows
                .iter()
                .fold(Footprint::default(), |sum, row| sum + row.body.footprint())
        );
        if let Some(access) = &table.heap.access {
            assert_eq!(access.buckets(), 0);
        }
        if let Some(access) = &table.long.access {
            assert_eq!(access.buckets(), table.long.rows.num_buckets());
        }
        table
            .visit_rows(|(key, value, _, _)| {
                keys += 1;
                payload += key.len() + value.len();
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(store.memory_usage().keys, keys);
    assert_eq!(store.memory_usage().payload_bytes, payload);
    assert_eq!(store.memory_usage().allocated_bytes, allocated);
    assert!(store.memory_usage().peak_bytes >= allocated);
}

#[test]
fn direct_deadlines_keep_the_earliest_hint_and_exact_owner_charges() {
    let db = ByteStore::new(1);
    let now = Instant::now();
    let later = now + Duration::from_secs(3600);
    db.put(b"later", &[7; 64], Some(later)).unwrap();
    db.put(b"due", &[9; 64], Some(now)).unwrap();
    check(&db);
    assert_eq!(db.memory_usage().keys, 2);
    db.sweep().unwrap();
    check(&db);
    assert_eq!(db.memory_usage().keys, 1);
    assert_eq!(db.take(b"due"), None);
    assert_eq!(db.take(b"later").unwrap(), [7; 64]);
    check(&db);
}

#[test]
fn publication_accounting_matches_physical_tables_after_guard_exits() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let store = ByteStore::new(1);
    let key = b"long:publication:accounting";
    let (hash, shard) = store.write_route(key);
    check(&store);
    {
        let mut table = store.shards[shard].table.write();
        table.upsert(&store.hash, hash, key, b"first", None);
    }
    check(&store);
    {
        let shared = store.shards[shard].table.read();
        assert!(store.shards[shard].table.try_write().is_none());
        drop(shared);
    }
    check(&store);
    {
        let mut table = store.shards[shard].table.try_write().unwrap();
        table.upsert(&store.hash, hash, key, &[7; 4096], None);
    }
    check(&store);
    let peak = store.memory_usage().peak_bytes;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut table = store.shards[shard].table.write();
        table.upsert(&store.hash, hash, key, b"changed before unwind", None);
        panic!("controlled guard exit after mutation");
    }));
    assert!(result.is_err());
    check(&store);
    assert!(store.memory_usage().peak_bytes >= peak);
    assert_eq!(
        store.try_take(key, |_| Err("callback rejected")),
        Err("callback rejected")
    );
    check(&store);
    let before = store.memory_usage();
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _: std::io::Result<()> = store.update_borrowed(key, |old| {
            assert_eq!(old.unwrap().value, b"changed before unwind");
            panic!("controlled callback exit before mutation");
        });
    }));
    assert!(result.is_err());
    assert_eq!(store.memory_usage(), before);
    check(&store);
    store.delete(key).unwrap();
    store.shrink_to_fit();
    check(&store);
}

#[cfg(feature = "persistence")]
#[test]
fn publication_accounting_covers_exclusive_restore_and_rejection() {
    let mut store = ByteStore::new(4);
    let key = b"long:restore:accounting";
    let now = Instant::now();
    let deadline = now + Duration::from_secs(60);
    store.configure_access(config(AccessMode::Lru)).unwrap();
    store.restore(key, Some(b"abcd"), None, false);
    check(&store);
    assert!(
        store
            .restore_renewal(key, 4, Some(None), now, true)
            .unwrap()
    );
    check(&store);
    store.restore_suffix(key, 4, 2, b"XYZ", None, now).unwrap();
    check(&store);
    store.restore_field(key, 1, b"Q", None, now).unwrap();
    check(&store);
    store.restore_deadline(key, deadline, now).unwrap();
    check(&store);
    assert!(
        store
            .restore_renewal(key, 5, Some(None), now, false)
            .unwrap()
    );
    check(&store);
    let before = store.memory_usage();
    assert!(
        !store
            .restore_renewal(b"missing", 4, Some(None), now, true)
            .unwrap()
    );
    assert!(store.restore_deadline(b"missing", deadline, now).is_err());
    assert!(store.restore_suffix(key, 99, 0, b"x", None, now).is_err());
    assert!(store.restore_field(key, 99, b"x", None, now).is_err());
    assert!(
        store
            .restore_renewal(key, 99, Some(None), now, false)
            .is_err()
    );
    assert!(
        !store
            .restore_renewal(b"missing", 5, None, now, false)
            .unwrap()
    );
    assert_eq!(store.memory_usage(), before);
    check(&store);
    assert!(store.restore_renewal(key, 5, None, now, false).unwrap());
    check(&store);
    store.restore(key, None, None, false);
    check(&store);
    store.put(key, &[9; 512], None).unwrap();
    check(&store);
    store
        .configure_access(config(AccessMode::Disabled))
        .unwrap();
    check(&store);
}

#[cfg(feature = "persistence")]
#[test]
fn renewing_a_resident_row_does_not_encode_a_second_copy() -> std::io::Result<()> {
    use crate::native::Native;

    let mut store = ByteStore::new(1);
    let items = [&[7; 512][..]; 128];
    Native::new(&store).rpush(b"reference", &items)?;
    let len = store.read(b"reference", |raw| raw.unwrap().len());
    for key in [b"s".as_slice(), b"packed-long-key-over-sixteen"] {
        Native::new(&store).rpush(key, &items)?;
        assert_eq!(store.key_memory(key).unwrap().encoding, "native-list");
        let before = store.memory_usage();
        assert!(store.restore_renewal(key, len, Some(None), Instant::now(), false)?);
        assert_eq!(store.memory_usage(), before);
    }
    Ok(())
}

#[test]
fn publication_accounting_records_and_bounds_owner_layout() {
    use super::super::{Shard, TableLock, usage::Totals};
    use std::mem::{align_of, size_of};
    use std::sync::{Arc, atomic::AtomicU64};

    // Model the original inner alignment even after moving it to the shard.
    #[repr(align(64))]
    struct PreviousTable {
        _table: Table,
    }
    struct PreviousTableLock {
        _inner: parking_lot::RwLock<PreviousTable>,
        _totals: Arc<Totals>,
    }
    struct PreviousShard {
        _table: PreviousTableLock,
        _short_deadline: AtomicU64,
        _long_deadline: AtomicU64,
    }
    println!(
        "ACCOUNTING_LAYOUT {{\"table_lock\":{},\"previous_table_lock\":{},\"table_lock_align\":{},\"shard\":{},\"previous_shard\":{},\"shard_align\":{},\"store\":{},\"store_align\":{},\"one_shard_owned\":{},\"many_shards_owned\":{}}}",
        size_of::<TableLock>(),
        size_of::<PreviousTableLock>(),
        align_of::<TableLock>(),
        size_of::<Shard>(),
        size_of::<PreviousShard>(),
        align_of::<Shard>(),
        size_of::<ByteStore>(),
        align_of::<ByteStore>(),
        ByteStore::new(1).memory_usage().allocated_bytes,
        ByteStore::new(1024).memory_usage().allocated_bytes,
    );
    assert_eq!(align_of::<Shard>(), align_of::<PreviousShard>());
    assert!(size_of::<TableLock>() <= size_of::<PreviousTableLock>());
    assert!(size_of::<Shard>() <= size_of::<PreviousShard>());
}

fn config(mode: AccessMode) -> AccessConfig {
    AccessConfig {
        mode,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    }
}
fn old_word() -> u32 {
    let now = AccessConfig::modified_word(0) >> 8;
    ((now.wrapping_sub(10) & 0x00ff_ffff) << 8) | 42
}
fn stamp(store: &ByteStore, key: &[u8], word: u32) {
    let (hash, shard) = store.write_route(key);
    let table = store.shards[shard].table.read();
    table.set_access_word(table.find(hash, key).unwrap(), word);
}

#[cfg(feature = "vector")]
#[test]
fn vector_owner_and_deadlines_do_not_require_a_cached_image() -> std::io::Result<()> {
    for key in [b"vec".as_slice(), &[b'k'; 4096]] {
        let store = ByteStore::new(1);
        let table = &store.shards[0].table;
        let base =
            store.memory_usage().allocated_bytes - table.read().memory_usage().allocated_bytes;
        store.configure_access(config(AccessMode::Lfu))?;
        store.track_memory_limit(true);
        let db = crate::native::Native::new(&store);
        db.vadd(key, b"seed", &[1., 0.])?;
        assert_eq!(db.ttl(key)?, -1);
        let deadline = Instant::now() + Duration::from_secs(3600);
        assert!(store.expire(key, Some(deadline))?);
        stamp(&store, key, old_word());
        assert_eq!(store.expiration(key), Some(Some(deadline)));
        assert!(db.pttl(key)? > 0);
        assert_eq!(store.key_memory(key).unwrap().frequency, 42);

        let (_, candidates) = store.eviction_candidates(0, 64)?;
        assert_eq!(candidates.len(), 1);
        let suffix = if key.len() > SHORT_KEY { key.len() } else { 0 };
        let expected = {
            let guard = table.read();
            let bucket = guard.find(store.write_route(key).0, key).unwrap();
            assert!(guard.capture_access(Some(bucket), true).is_some());
            let vector = guard.resident_vector(bucket).unwrap();
            assert!(!vector.inner.image_was_materialized());
            let owner = size_of::<resident::Container>() + suffix;
            assert_eq!(
                guard.heap.allocated.allocated + guard.long.allocated.allocated,
                owner
            );
            assert_eq!(vector.allocated(), owner + vector.inner.memory_bytes());
            base + guard.memory_usage().allocated_bytes + vector.inner.memory_bytes()
        };
        assert_eq!(store.memory_usage().allocated_bytes, expected);
        assert_eq!(store.memory_allocated()?, expected);
        let image = store.read(key, |value| value.unwrap().len()) + suffix;
        assert_eq!(store.memory_allocated()?, expected + image);
        assert!(!db.vadd(key, b"seed", &[1., 0.])?);
        assert_eq!(store.memory_allocated()?, expected);
        assert!(store.delete(key)?);
        assert_eq!(
            store.memory_allocated()?,
            base + table.read().memory_usage().allocated_bytes
        );
    }
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn vector_access_stamps_do_not_require_exclusive_publication() {
    use crate::native::{Native, VectorAdd};

    let store = ByteStore::new(1);
    let key = b"vec";
    let db = Native::new(&store);
    db.vadd(key, b"seed", &[1., 0.]).unwrap();
    for mode in [AccessMode::Lru, AccessMode::Lrm, AccessMode::Lfu] {
        store.configure_access(config(mode)).unwrap();
        stamp(&store, key, old_word());
        let write = |fail: bool| {
            store.vec_vadd_with_wal(
                key,
                b"next",
                &[0., 1.],
                VectorAdd::default(),
                |_, _| {
                    assert!(store.shards[0].table.try_read().is_some());
                    if fail {
                        return Err(std::io::Error::other("reject before publish"));
                    }
                    Ok(())
                },
                |_| unreachable!(),
            )
        };
        assert!(write(true).is_err());
        assert!(store.key_memory(key).unwrap().idle_seconds >= 10);
        assert!(write(false).unwrap().is_some());
        let meta = store.key_memory(key).unwrap();
        if mode == AccessMode::Lfu {
            assert_eq!(meta.frequency, 42);
        } else {
            assert!(meta.idle_seconds < 10);
        }
    }
    #[cfg(feature = "key-watch")]
    {
        let watches = store.watch_keys(&[key]).unwrap();
        assert!(!db.vadd(key, b"next", &[1., 1.]).unwrap());
        assert!(!watches[0].unchanged_at(std::time::Instant::now()));
    }
    // Fresh snapshot encodings have independent UIDs. Check the decoded contents.
    let copy = ByteStore::new(1);
    let snapshot = Native::new(&copy);
    copy.put(key, &store.get_owned(key).unwrap(), None).unwrap();
    assert_eq!(snapshot.vcard(key).unwrap(), 2);
    let cached = store.get(key, |v| v.unwrap().to_vec()).unwrap();
    assert_eq!(store.get_owned(key).unwrap(), cached);
    assert!(db.vadd(key, b"other", &[1., 1.]).unwrap());
    copy.put(key, &store.get_owned(key).unwrap(), None).unwrap();
    assert_eq!(snapshot.vcard(key).unwrap(), 3);
    assert!(snapshot.vismember(key, b"other").unwrap());
}

#[test]
fn owned_capacity_and_payload_follow_layouts_growth_expiry_and_reclaim() {
    let store = ByteStore::new(4);
    let baseline = store.memory_usage().allocated_bytes;
    store.configure_access(config(AccessMode::Lru)).unwrap();
    let mut rng = 7u64;
    for step in 0..4000 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let id = rng % 173;
        let key = if id.is_multiple_of(3) {
            format!("long:memory-accounting:{id}")
        } else {
            format!("k{id}")
        };
        let length = [0, 4, 17, 64, 106, 107, 108, 257, 4096][(rng as usize >> 8) % 9];
        match rng % 7 {
            0 => {
                store.delete(key.as_bytes()).unwrap();
            }
            1 => {
                store
                    .update(key.as_bytes(), |_| {
                        (Change::set(vec![step as u8; length]), ())
                    })
                    .unwrap();
            }
            2 => {
                let deadline = Instant::now() - Duration::from_millis(1);
                store
                    .put(key.as_bytes(), &vec![4; length], Some(deadline))
                    .unwrap();
            }
            _ => store
                .put(key.as_bytes(), &vec![step as u8; length], None)
                .unwrap(),
        }
        if step % 31 == 0 {
            store.sweep_budget(4);
            check(&store);
        }
        if step % 173 == 0 {
            store.shrink_to_fit();
            check(&store);
        }
    }
    check(&store);
    store.sweep_budget(store.shard_count());
    let mut keys = Vec::new();
    store
        .visit_live_rows(|key, _| {
            keys.push(key.to_vec());
            Ok(())
        })
        .unwrap();
    for key in keys {
        store.delete(&key).unwrap();
    }
    assert_eq!(store.resident_len(), 0);
    store
        .configure_access(config(AccessMode::Disabled))
        .unwrap();
    store.shrink_to_fit();
    check(&store);
    assert_eq!(store.memory_usage().allocated_bytes, baseline);
}

#[test]
fn access_words_survive_rehash_layout_moves_and_respect_lrm_and_no_touch() {
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lrm)).unwrap();
    let keys: Vec<_> = (0..600)
        .map(|i| {
            if i % 3 == 0 {
                format!("long:access:rehash:key:{i}").into_bytes()
            } else {
                format!("k{i}").into_bytes()
            }
        })
        .collect();
    // A rehash can cross a clock tick. Compare the stored word, not its age.
    let original = old_word();
    let word = |key: &[u8]| {
        let (hash, shard) = store.write_route(key);
        let table = store.shards[shard].table.read();
        table.access_word(table.find(hash, key).unwrap())
    };
    for key in &keys {
        store.put(key, b"x", None).unwrap();
        stamp(&store, key, original);
    }
    for key in &keys {
        assert_eq!(word(key), original);
        store
            .get(key, |value| assert_eq!(value, Some(b"x".as_slice())))
            .unwrap();
        assert_eq!(word(key), original);
    }
    store.shrink_to_fit();
    for key in &keys {
        assert_eq!(word(key), original);
    }
    {
        let _peek = AccessNoTouch::enter();
        store.put(&keys[1], &[3; 300], None).unwrap();
    }
    assert_eq!(store.key_memory(&keys[1]).unwrap().idle_seconds, 0);
    assert_eq!(store.key_memory(&keys[1]).unwrap().frequency, 42);
    store.configure_access(config(AccessMode::Lru)).unwrap();
    {
        let _peek = AccessNoTouch::enter();
        store.get(&keys[2], |_| ()).unwrap();
    }
    assert_eq!(word(&keys[2]), original);
    store.get(&keys[2], |_| ()).unwrap();
    assert_eq!(store.key_memory(&keys[2]).unwrap().idle_seconds, 0);
    store.configure_access(config(AccessMode::Lfu)).unwrap();
    store.get(&keys[3], |_| ()).unwrap();
    assert_eq!(store.key_memory(&keys[3]).unwrap().frequency, 43);
    for _ in 0..4 {
        store.key_memory(&keys[3]);
    }
    assert_eq!(store.key_memory(&keys[3]).unwrap().frequency, 43);
    check(&store);
}

#[test]
fn deferred_purge_runs_after_transaction_guards_and_sampling_keeps_metadata() {
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lru)).unwrap();
    for i in 0..1000 {
        store.put(format!("k{i}").as_bytes(), b"v", None).unwrap();
    }
    for i in 1..1000 {
        store.delete(format!("k{i}").as_bytes()).unwrap();
    }
    let before = store.memory_usage().allocated_bytes;
    store
        .transaction_dyn(&[b"k0"], |_| {
            store.defer_reclaim()?;
            Ok((vec![Change::Keep], ()))
        })
        .unwrap();
    assert!(store.memory_usage().allocated_bytes < before);
    crate::native::Native::new(&store)
        .set_no_evict(b"k0", true)
        .unwrap();
    let mut cursor = 0;
    let mut found = false;
    loop {
        let (next, rows) = store.eviction_candidates(cursor, 5).unwrap();
        for row in rows {
            assert!(row.metadata.no_evict);
            assert_eq!(row.key, b"k0");
            found = true;
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    assert!(found);
    assert!(
        !crate::native::Native::new(&store)
            .evict_if_eligible(b"k0", false)
            .unwrap()
    );
    crate::native::Native::new(&store)
        .set_no_evict(b"k0", false)
        .unwrap();
    assert!(
        !crate::native::Native::new(&store)
            .evict_if_eligible(b"k0", true)
            .unwrap()
    );
    assert!(
        crate::native::Native::new(&store)
            .evict_if_eligible(b"k0", false)
            .unwrap()
    );
    check(&store);
}

#[test]
fn borrowed_rewrites_preserve_charges_deadlines_and_eviction_bits() -> std::io::Result<()> {
    use crate::native::Native;
    let now = Instant::now();
    let later = now + Duration::from_secs(90);
    // Exercise inline, fixed-width, mixed-bank, heap and packed owners.
    for len in [0, 8, 15, 16, 17, 32] {
        let store = ByteStore::new(1);
        let native = Native::new(&store);
        let key = vec![0x42; len];
        for n in [
            0, 1, 8, 20, 21, 35, 36, 49, 50, 51, 64, 65, 81, 106, 107, 2048, 2500, 2048, 0,
        ] {
            let v = vec![7; n];
            store.set(&key, &v);
            check(&store);
            native.set_no_evict(&key, true)?;
            store.put(&key, &v, Some(later))?;
            let before = store.memory_usage();
            store.put(&key, &vec![9; n], Some(later + Duration::from_secs(1)))?;
            assert_eq!(store.memory_usage(), before);
            check(&store);
            store.update_borrowed(&key, |prev| {
                let prev = prev.unwrap();
                assert_eq!(prev.expires_at, Some(later + Duration::from_secs(1)));
                assert!(prev.no_evict && prev.value.iter().all(|&x| x == 9));
                (
                    crate::Change::Put {
                        value: v.as_slice(),
                        expires_at: prev.expires_at,
                    },
                    (),
                )
            })?;
            assert_eq!(store.get_owned(&key), Some(v.clone()));
            store.set(&key, &v);
            assert_eq!(native.no_evict(&key)?, Some(true));
            assert_eq!(store.ttl(&key), Some(None));
            store.put(&key, &v, Some(now))?;
            native.set(&key, &v)?;
            assert_eq!(native.no_evict(&key)?, Some(false));
            assert_eq!(native.get(&key)?, Some(v));
            check(&store);
        }
    }
    Ok(())
}

#[test]
fn conditional_updates_and_rewrites_preserve_signals_and_access() -> std::io::Result<()> {
    use crate::native::Native;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let store = ByteStore::new(2);
    let native = Native::new(&store);
    let key = b"conditional";
    native.set(key, b"old")?;
    let signal = store.change_signal(Arc::from(key.as_slice()));
    let notified = Arc::new(AtomicUsize::new(0));
    let seen = notified.clone();
    signal.attach(Arc::new(move || {
        seen.fetch_add(1, Ordering::Relaxed);
    }));
    #[cfg(feature = "key-watch")]
    let watches = store.watch_keys(&[key])?;
    assert!(!native.set_nx(key, b"bad")?);
    assert_eq!(notified.load(Ordering::Relaxed), 0);
    #[cfg(feature = "key-watch")]
    assert!(watches[0].unchanged_at(Instant::now()));
    native.set(key, b"new")?;
    assert_eq!(notified.load(Ordering::Relaxed), 1);
    #[cfg(feature = "key-watch")]
    assert!(!watches[0].unchanged_at(Instant::now()));
    for mode in [
        AccessMode::Lrm,
        AccessMode::Disabled,
        AccessMode::Lfu,
        AccessMode::Disabled,
    ] {
        store.configure_access(config(mode))?;
        if mode != AccessMode::Disabled {
            stamp(&store, key, old_word());
        }
        native.set(key, b"abc")?;
        if mode == AccessMode::Lrm {
            assert!(store.key_memory(key).unwrap().idle_seconds < 10);
        } else if mode == AccessMode::Lfu {
            assert!(store.key_memory(key).unwrap().frequency > 42);
        }
        check(&store);
    }
    Ok(())
}

#[test]
fn access_transitions_do_not_lose_concurrent_overwrite_deltas() {
    let store = ByteStore::new(8);
    std::thread::scope(|scope| {
        for id in 0..4u8 {
            let store = &store;
            scope.spawn(move || {
                for i in 0..2048 {
                    let k = [id, (i % 19) as u8];
                    store.set(&k, &[id; 128][..[64, 65, 31, 127][i % 4]]);
                    if i % 29 == 0 {
                        store.delete(&k).unwrap();
                    }
                    if i % 17 == 0 {
                        store.put(&k, b"expired", Some(Instant::now())).unwrap();
                    }
                }
            });
        }
        for _ in 0..16 {
            store.configure_access(config(AccessMode::Lru)).unwrap();
            store
                .configure_access(config(AccessMode::Disabled))
                .unwrap();
        }
    });
    check(&store);
    store.sweep_budget(store.shard_count());
    store.shrink_to_fit();
    check(&store);
}

#[test]
fn stable_bucket_preserves_watch_word_and_post_callback_access() -> std::io::Result<()> {
    for (k, n) in [(b"short".as_slice(), 8), (b"a-longer-id", 64)] {
        let store = ByteStore::new(1);
        store.configure_access(config(AccessMode::Lfu))?;
        store.set(k, &vec![0; n]);
        #[cfg(feature = "key-watch")]
        let token = store.watch_keys(&[k])?;
        stamp(&store, k, old_word());
        let expected = store.memory_usage();
        let bytes = vec![9u8; n];
        let mut calls = 0;
        store.update_borrowed(k, |row| {
            calls += 1;
            let access = row.unwrap().access.unwrap();
            assert_eq!(access.word() as u8, 43);
            // Changes through an EntryRef are observable even before replacement.
            assert_eq!(access.observe() as u8, 44);
            (Change::set(bytes.as_slice()), ())
        })?;
        assert_eq!(calls, 1);
        #[cfg(feature = "key-watch")]
        assert!(!token[0].unchanged_at(Instant::now()));
        assert_eq!(store.key_memory(k).unwrap().frequency, 44);
        assert_eq!(store.memory_usage(), expected);
        let no_touch = AccessNoTouch::enter();
        stamp(&store, k, 0);
        store.update(k, |_| (Change::set(vec![8; n]), ()))?;
        assert_eq!(store.key_memory(k).unwrap().frequency, 5);
        drop(no_touch);
        assert_eq!(store.get_owned(k), Some(vec![8; n]));
        check(&store);
    }
    Ok(())
}

#[test]
fn permanent_resize_observes_one_live_owner_and_can_still_promote() -> std::io::Result<()> {
    use crate::native::Native;
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lfu))?;
    let native = Native::new(&store);
    // One wide bank, first using the key tail, then its box and finally a heap owner.
    store.set(b"wide", &[1; 64]);
    let key = b"k";
    store.set(key, b"x");
    native.set_no_evict(key, true)?;
    let mut previous = 1;
    for size in [15, 16, 64, 65, 2, 0, 66, 67, 107, 4096] {
        let before = store.memory_usage();
        #[cfg(feature = "key-watch")]
        let watch = store.watch_keys(&[key])?;
        stamp(&store, key, old_word());
        let bytes = vec![9; size];
        store.update_borrowed(key, |entry| {
            let row = entry.unwrap();
            assert_eq!(row.value.len(), previous);
            assert!(row.no_evict);
            assert_eq!(row.access.unwrap().observe() as u8, 44);
            (Change::set(bytes.as_slice()), ())
        })?;
        #[cfg(feature = "key-watch")]
        assert!(!watch[0].unchanged_at(Instant::now()));
        let meta = store.key_memory(key).unwrap();
        assert!(meta.no_evict);
        assert_eq!(meta.frequency, 44);
        assert_eq!(
            store.memory_usage().payload_bytes,
            before.payload_bytes - previous + size
        );
        assert_eq!(store.get_owned(key).unwrap(), bytes);
        check(&store);
        previous = size;
    }
    Ok(())
}

#[test]
fn accounted_replacement_keeps_heap_ownership_and_totals() -> std::io::Result<()> {
    use crate::native::Native;
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lfu))?;
    let key = b"owner";
    store.set(key, &[4; 4096]);
    store.set(&[2; 64], &[5; 512]);
    Native::new(&store).set_no_evict(key, true)?;
    let mut len = 4096;
    for (index, size) in [4097, 4096, 16384, 4096, 4095, 16385, 511, 4097]
        .into_iter()
        .enumerate()
    {
        let at = (index % 3 == 1).then(|| Instant::now() + Duration::from_secs(90));
        let previous = store.memory_usage();
        #[cfg(feature = "key-watch")]
        let watch = store.watch_keys(&[key])?;
        let bytes = vec![(index + 7) as u8; size];
        let mut count = 0;
        stamp(&store, key, old_word());
        let mut visit = |e: Option<crate::EntryRef<'_, [u8]>>| {
            count += 1;
            let p = e.unwrap();
            assert_eq!(p.value.len(), len);
            assert!(p.no_evict);
            assert_eq!(p.access.unwrap().observe() as u8, 44);
        };
        if index % 2 == 0 {
            store.update_borrowed(key, |e| {
                visit(e);
                (
                    Change::Put {
                        value: bytes.as_slice(),
                        expires_at: at,
                    },
                    (),
                )
            })?;
        } else {
            let mut v = Vec::with_capacity(size + 31);
            v.extend_from_slice(&bytes);
            store.update(key, |e| {
                visit(e);
                (
                    Change::Put {
                        value: v,
                        expires_at: at,
                    },
                    (),
                )
            })?;
        }
        assert_eq!(count, 1);
        check(&store);
        let after = store.memory_usage();
        assert_eq!(after.keys, previous.keys);
        assert_eq!(after.payload_bytes, previous.payload_bytes - len + size);
        assert!(after.peak_bytes >= previous.peak_bytes.max(after.allocated_bytes));
        let meta = store.key_memory(key).unwrap();
        assert_eq!(meta.expires_at, at);
        assert!(meta.no_evict);
        assert_eq!(meta.frequency, 44);
        #[cfg(feature = "key-watch")]
        assert!(!watch[0].unchanged_at(Instant::now()));
        assert_eq!(store.get_owned(key).unwrap(), bytes);
        len = size;
    }
    let before = store.memory_usage();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.update(key, |_| -> (Change<Vec<u8>>, ()) {
            panic!("before replacement")
        });
    }));
    assert!(failure.is_err());
    assert_eq!(before, store.memory_usage());
    check(&store);
    Ok(())
}

#[test]
fn vacant_owner_capacity_and_delete_match_physical_rows() {
    let db = ByteStore::new(4);
    for n in [64, 0, 32, 65, 80, 115, 4096] {
        for i in 0u32..96 {
            let mut key = i.to_le_bytes().to_vec();
            key.extend_from_slice(&(n as u32).to_be_bytes());
            db.set(&key, &vec![7; n]);
            if i < 12 || i % 16 == 0 {
                check(&db);
            }
        }
        check(&db);
    }
    for i in 0u32..96 {
        for n in [64u32, 0, 32, 65, 80, 115, 4096] {
            let mut key = i.to_le_bytes().to_vec();
            key.extend_from_slice(&n.to_be_bytes());
            assert_eq!(db.take(&key).unwrap().len(), n as usize);
        }
    }
    check(&db);
}

#[test]
fn concurrent_owner_phases_preserve_observed_peak_and_exact_totals() {
    use std::sync::Barrier;

    // Sample each growth phase at the barrier and reconcile against the tables.
    let store = ByteStore::new(32);
    let base = store.memory_usage().allocated_bytes;
    let gate = Barrier::new(17);
    std::thread::scope(|scope| {
        for worker in 0u32..16 {
            let (store, gate) = (&store, &gate);
            scope.spawn(move || {
                for round in 0u32..4 {
                    for item in 0u32..128 {
                        let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                        store.set(&key, &vec![round as u8; 4096 + item as usize % 2]);
                    }
                    gate.wait();
                    gate.wait();
                    for item in 0u32..128 {
                        let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                        assert_eq!(store.take(&key).unwrap().len(), 4096 + item as usize % 2);
                    }
                    gate.wait();
                    gate.wait();
                }
            });
        }
        let mut high = base;
        for _ in 0..4 {
            gate.wait();
            let actual = base
                + store
                    .shards
                    .iter()
                    .map(|s| s.table.read().memory_usage().allocated_bytes)
                    .sum::<usize>();
            high = high.max(actual);
            assert_eq!(store.memory_usage().allocated_bytes, actual);
            gate.wait();
            gate.wait();
            check(&store);
            let view = store.memory_usage();
            assert_eq!((view.keys, view.payload_bytes), (0, 0));
            assert_eq!(view.peak_bytes, high);
            gate.wait();
        }
    });
}

#[test]
fn overlapping_count_queries_never_invent_an_empty_store() {
    use std::sync::{
        Barrier,
        atomic::{AtomicBool, Ordering},
    };

    let store = ByteStore::new(32);
    let gate = Barrier::new(2);
    let done = AtomicBool::new(false);
    store.set(&0u32.to_le_bytes(), &[7; 64]);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            gate.wait();
            for i in 1u32..8192 {
                store.set(&i.to_le_bytes(), &[7; 64]);
                assert!(store.take(&(i - 1).to_le_bytes()).is_some());
            }
            done.store(true, Ordering::Release);
        });
        gate.wait();
        loop {
            let view = store.memory_usage();
            assert!((1..=2).contains(&view.keys), "{view:?}");
            assert!((68..=136).contains(&view.payload_bytes), "{view:?}");
            if done.load(Ordering::Acquire) {
                break;
            }
        }
    });
    check(&store);
    assert_eq!(store.memory_usage().keys, 1);
}

#[test]
fn alternating_getdel_owners_preserve_physical_peak_with_shared_lanes() {
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    // Establish a real peak above the later live population. Hash tables may
    // legitimately grow while recycling tombstones, so do not require their
    // final capacity to equal the pre-loop capacity. Reconcile actual physical
    // tables after every run and keep the independently established peak exact.
    // More workers than lanes exercise shared balances, with/without queries.
    for observe in [false, true] {
        let store = ByteStore::new(32);
        for size in [64, 4096] {
            for worker in 0u32..16 {
                for item in 0u32..128 {
                    let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                    store.set(&key, &vec![7; size]);
                }
            }
        }
        check(&store);
        let high = store.memory_usage();
        for worker in 0u32..16 {
            for item in 32u32..128 {
                let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                assert_eq!(store.take(&key).unwrap(), vec![7; 4096]);
            }
        }
        check(&store);
        let before = store.memory_usage();
        assert_eq!(before.peak_bytes, high.peak_bytes);
        let gate = Barrier::new(17);
        let completed = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for worker in 0u32..16 {
                let (store, gate, completed) = (&store, &gate, &completed);
                scope.spawn(move || {
                    let native = crate::native::Native::new(store);
                    gate.wait();
                    for round in 0..128 {
                        let (old, new) = if round % 2 == 0 {
                            (4096, 64)
                        } else {
                            (64, 4096)
                        };
                        for item in 0u32..32 {
                            let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                            let value = native.getdel(&key).unwrap().unwrap();
                            assert_eq!(value.len(), old);
                            assert!(value.iter().all(|&b| b == 7));
                            drop(value);
                            native.set(&key, &vec![7; new]).unwrap();
                        }
                    }
                    completed.fetch_add(1, Ordering::Release);
                });
            }
            gate.wait();
            if observe {
                while completed.load(Ordering::Acquire) != 16 {
                    let view = store.memory_usage();
                    assert!(view.allocated_bytes <= high.allocated_bytes, "{view:?}");
                    assert_eq!(view.peak_bytes, high.peak_bytes);
                }
            }
        });
        check(&store);
        let final_usage = store.memory_usage();
        assert_eq!(final_usage.keys, before.keys);
        assert_eq!(final_usage.payload_bytes, before.payload_bytes);
        assert!(final_usage.allocated_bytes <= high.allocated_bytes);
        assert_eq!(final_usage.peak_bytes, high.peak_bytes);
        for worker in 0u32..16 {
            for item in 0u32..32 {
                let key = [worker.to_le_bytes(), item.to_le_bytes()].concat();
                assert_eq!(store.get_owned(&key).unwrap(), vec![7; 4096]);
            }
        }
    }
}

#[test]
fn widening_preserves_rows_across_target_growth() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lrm))?;
    let native = crate::native::Native::new(&store);
    let until = Instant::now() + Duration::from_secs(300);
    for i in 0..12_u8 {
        store.set(&[i], &[i; 3]);
        store.put(&[i], &[i; 3], Some(until))?;
        native.set_no_evict(&[i], i % 2 == 0)?;
        stamp(&store, &[i], 1000 + u32::from(i));
    }
    for (j, len) in [30, 48, 65, 97].into_iter().enumerate() {
        store.set(&[24 + j as u8], &vec![5; len]);
        check(&store);
        let table = store.shards[0].table.read();
        assert_eq!(table.short.len(), 13 + j);
        for i in 0..12_u8 {
            let hash = store.hash.hash_bytes(&[i]);
            let bucket = table.find(hash, &[i]).unwrap();
            assert_eq!(table.access_word(bucket), 1000 + u32::from(i));
            let row = table.entry(bucket, Instant::now).unwrap();
            assert_eq!(row.value, &[i; 3]);
            assert_eq!(row.expires_at, Some(until));
            assert_eq!(row.no_evict, i % 2 == 0);
        }
    }
    Ok(())
}

#[test]
fn local_charges_follow_owners_and_structural_fallbacks() -> std::io::Result<()> {
    for mode in [AccessMode::Disabled, AccessMode::Lfu] {
        let store = ByteStore::new(1);
        store.configure_access(config(mode))?;
        let key = b"a";
        store.set(b"seed", &[1; 64]);
        store.update_borrowed(key, |old| {
            assert!(old.is_none());
            (Change::set(b"".as_slice()), ())
        })?;
        check(&store);
        for len in [1, 64, 0, 16, 66, 67, 106, 107, 4096, 3] {
            let value = vec![7; len];
            let old = store.get_owned(key);
            assert_eq!(store.insert(key, &value), old);
            check(&store);
            assert!(store.replace_if_present(key, &[8; 64]));
            check(&store);
        }
        let future = Instant::now() + Duration::from_secs(60);
        assert!(store.expire(key, Some(future))?);
        assert!(!store.expire_if(key, None, |_| false)?);
        check(&store);
        // Resize before a growth, then overwrite again on the same guard.
        store.replace_many_slice(&[
            (key, b"q"),
            (b"b", &[1; 4096]),
            (key, b"last"),
            (b"b", &[9; 4096]),
        ])?;
        check(&store);
        assert_eq!(store.take(key).as_deref(), Some(b"last".as_slice()));
        assert!(store.delete(b"b")?);
        check(&store);
        for key in [
            b"".as_slice(),
            b"k",
            b"0123456789abcdef",
            b"0123456789abcdefg",
        ] {
            for len in [0, 8, 64, 4096] {
                store.set(key, &vec![4; len]);
                assert!(store.expire(key, Some(future))?);
                check(&store);
                assert_eq!(store.take(key).unwrap(), vec![4; len]);
                check(&store);
                store.put(key, &vec![5; len], Some(Instant::now()))?;
                assert!(!store.delete(key)?);
                check(&store);
            }
        }
    }
    Ok(())
}

#[test]
fn fixed_pair_and_following_growth_publish_under_the_same_guard() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    store.set(b"a", b"init");
    #[cfg(feature = "key-watch")]
    let watch = store.watch_keys(&[b"a"])?;
    store.try_transaction(&[b"a", b"b"], |entries| {
        assert_eq!(entries[0].unwrap().value, b"init");
        Ok(([Change::set(*b"next"), Change::set(*b"more")], ()))
    })?;
    #[cfg(feature = "key-watch")]
    assert!(!watch[0].unchanged_at(Instant::now()));
    assert_eq!(store.get_owned(b"a").unwrap(), b"next");
    assert_eq!(store.get_owned(b"b").unwrap(), b"more");
    check(&store);
    Ok(())
}

#[test]
fn exchanging_boxed_bytes_clears_the_recycled_deadline() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    for deadline in [Instant::now() + Duration::from_secs(60), Instant::now()] {
        store.set(b"k", &[2; 64]);
        let live = deadline > Instant::now();
        store.expire(b"k", Some(deadline))?;
        assert_eq!(store.insert(b"k", &[3; 64]), live.then(|| vec![2; 64]));
        assert_eq!(store.get_owned(b"k"), Some(vec![3; 64]));
        assert_eq!(store.key_memory(b"k").unwrap().expires_at, None);
        check(&store);
    }
    Ok(())
}

#[test]
fn heap_slot_layout_inline_access_and_no_evict_across_ttl_and_growth() {
    #[cfg(target_pointer_width = "64")]
    assert_eq!(size_of::<Heap>(), 48);
    #[cfg(target_pointer_width = "64")]
    assert_eq!(size_of::<Row<Heap, ()>>(), 48);
    let db = ByteStore::new(1);
    db.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        ..Default::default()
    })
    .unwrap();
    let future = Instant::now() + Duration::from_secs(3600);
    db.put(b"h0", &[1; 300], Some(future)).unwrap();
    let h0 = db.hash.hash_bytes(b"h0");
    {
        let mut t = db.shards[0].table.write();
        let b = t.find(h0, b"h0").unwrap();
        assert!(matches!(b, Bucket::Heap(_)));
        t.set_no_evict(b, true);
        t.set_access_word(b, 0x0012_3419);
    }
    // Grow Heap table across rehashes, then shrink back.
    for i in 1..256u32 {
        let k = format!("h{i}");
        db.put(k.as_bytes(), &[2; 300], None).unwrap();
    }
    check(&db);
    {
        let t = db.shards[0].table.read();
        let b = t.find(h0, b"h0").unwrap();
        assert_eq!(t.access_word(b), 0x0012_3419);
        assert!(t.physical_entry(b).no_evict);
        assert_eq!(t.physical_entry(b).expires_at, Some(future));
    }
    // Live overwrite preserves no_evict; expired overwrite clears no_evict.
    db.put(b"h0", &[3; 320], Some(future)).unwrap();
    assert!(db.key_memory(b"h0").unwrap().no_evict);
    db.expire(b"h0", Some(Instant::now())).unwrap();
    db.put(b"h0", &[4; 320], None).unwrap();
    assert!(!db.key_memory(b"h0").unwrap().no_evict);
    assert_eq!(db.key_memory(b"h0").unwrap().expires_at, None);
    for i in 1..256u32 {
        let k = format!("h{i}");
        db.delete(k.as_bytes()).unwrap();
    }
    db.shrink_to_fit();
    check(&db);
}

#[test]
fn heap_sparse_ttl_directory_compacts_after_mass_delete_of_long_deadlines() {
    let db = ByteStore::new(1);
    let far = Instant::now() + Duration::from_secs(3600);
    for i in 0..1024u32 {
        let k = format!("ttl{i:04}");
        db.put(k.as_bytes(), &[7; 300], Some(far)).unwrap();
    }
    check(&db);
    let peak_deadlines = db.shards[0].table.read().deadline_bytes();
    assert!(peak_deadlines >= 1024 * size_of::<compact::DeadlineSlot>());
    for i in 64..1024u32 {
        let k = format!("ttl{i:04}");
        db.delete(k.as_bytes()).unwrap();
    }
    check(&db);
    assert!(
        db.shards[0]
            .table
            .read()
            .heap_deadlines
            .as_ref()
            .unwrap()
            .time
            .sparse()
    );
    // First sweep detects the sparse arena and schedules reclamation; second
    // sweep compacts it without waiting 1 hour; third sweep does no extra work.
    db.sweep().unwrap();
    db.sweep().unwrap();
    check(&db);
    let after_deadlines = db.shards[0].table.read().deadline_bytes();
    assert!(
        after_deadlines < peak_deadlines / 4,
        "expected sparse Heap TTL directory compaction: {peak_deadlines} -> {after_deadlines}"
    );
    assert!(
        !db.shards[0]
            .table
            .read()
            .heap_deadlines
            .as_ref()
            .unwrap()
            .time
            .sparse()
    );
    assert!(!db.shards[0].table.write().reclaim_idle_deadlines());
    assert_eq!(db.sweep_budget(1).examined, 0);
    for i in 0..64u32 {
        let k = format!("ttl{i:04}");
        assert_eq!(db.key_memory(k.as_bytes()).unwrap().expires_at, Some(far));
    }
}

#[test]
fn dense_tier_boundaries_and_compact_to_heap_spill_keep_exact_accounting() {
    for len in [20, 36, 52, 60, 61, 76, 77, 108, 109, 140, 141, 204, 205] {
        let db = ByteStore::new(1);
        let key = b"k00000000001";
        let val = vec![0x5a; len];
        db.set(key, &val);
        check(&db);
        let km = db.key_memory(key).unwrap();
        if len <= compact::MAX_VALUE {
            assert_eq!(km.encoding, "compact", "len={len} should stay in compact");
        } else {
            assert_eq!(km.encoding, "heap", "len={len} should spill to heap");
        }
        assert_eq!(db.get_owned(key).unwrap(), val);
    }
}

#[test]
fn heap_hysteretic_demotion_across_put_upsert_put_owned_and_empty_short() {
    // 1. Populated short bank: single small write stays in Heap (no oscillation),
    //    second consecutive small write demotes back to Compact.
    let db = ByteStore::new(1);
    db.configure_access(AccessConfig {
        mode: AccessMode::Lru,
        ..Default::default()
    })
    .unwrap();
    db.set(b"anchor", &[1; 64]);
    db.set(b"big", &[2; 512]);
    assert_eq!(db.key_memory(b"big").unwrap().encoding, "heap");
    let h_big = db.hash.hash_bytes(b"big");
    let ttl = Instant::now() + Duration::from_secs(600);
    db.expire(b"big", Some(ttl)).unwrap();
    {
        let mut t = db.shards[0].table.write();
        let b = t.find(h_big, b"big").unwrap();
        t.set_no_evict(b, true);
    }
    // 1st small write stays in Heap; rebounding to large resets hysteresis.
    db.put(b"big", &[3; 64], None).unwrap();
    assert_eq!(db.key_memory(b"big").unwrap().encoding, "heap");
    db.put(b"big", &[4; 512], None).unwrap();
    assert_eq!(db.key_memory(b"big").unwrap().encoding, "heap");
    // Two consecutive permanent small writes demote cleanly while preserving no_evict.
    db.put(b"big", &[5; 64], None).unwrap();
    assert_eq!(db.key_memory(b"big").unwrap().encoding, "heap");
    db.put(b"big", &[6; 64], None).unwrap();
    let km = db.key_memory(b"big").unwrap();
    assert_eq!(km.encoding, "compact");
    assert!(km.no_evict);
    assert_eq!(km.expires_at, None);
    assert_eq!(db.get_owned(b"big").unwrap(), vec![6; 64]);
    let _ = ttl;
    check(&db);

    // 2. Empty short bank: upsert & put_owned must also respect hysteretic demotion.
    let db2 = ByteStore::new(1);
    db2.set(b"only", &[9; 512]);
    assert_eq!(db2.key_memory(b"only").unwrap().encoding, "heap");
    {
        let mut t = db2.shards[0].table.write();
        let h = db2.hash.hash_bytes(b"only");
        t.upsert(&db2.hash, h, b"only", &[1; 64], None);
        assert!(matches!(t.find(h, b"only"), Some(Bucket::Heap(_))));
        t.upsert(&db2.hash, h, b"only", &[2; 64], None);
        assert!(matches!(t.find(h, b"only"), Some(Bucket::Short(_))));
    }
    check(&db2);

    // 3. put_owned path also respects hysteretic demotion.
    let db3 = ByteStore::new(1);
    db3.set(b"owned_k", &[9; 512]);
    {
        let mut t = db3.shards[0].table.write();
        let h = db3.hash.hash_bytes(b"owned_k");
        let b = t.find(h, b"owned_k");
        t.put_owned(&db3.hash, h, b, b"owned_k", vec![1; 64], None);
        assert!(matches!(t.find(h, b"owned_k"), Some(Bucket::Heap(_))));
        let b = t.find(h, b"owned_k");
        t.put_owned(&db3.hash, h, b, b"owned_k", vec![2; 64], None);
        assert!(matches!(t.find(h, b"owned_k"), Some(Bucket::Short(_))));
        t.reclaim_sparse_short(&db3.hash);
        assert_eq!(t.heap.rows.allocation_size(), 0);
    }
    check(&db3);
}

#[test]
fn heap_small_seen_resets_across_ttl_and_upsert_interleaving() {
    let ttl = Instant::now() + Duration::from_secs(600);

    // 1. put: small (permanent) -> small (with TTL) -> small (permanent) must NOT demote on 1st post-TTL small write.
    let db = ByteStore::new(1);
    db.set(b"anchor", &[1; 64]);
    db.set(b"k", &[9; 512]);
    assert_eq!(db.key_memory(b"k").unwrap().encoding, "heap");
    db.put(b"k", &[1; 64], None).unwrap();
    assert_eq!(db.key_memory(b"k").unwrap().encoding, "heap");
    db.put(b"k", &[2; 64], Some(ttl)).unwrap();
    assert_eq!(db.key_memory(b"k").unwrap().encoding, "heap");
    // 1st permanent small write after TTL write: must stay in Heap (hysteresis reset!).
    db.put(b"k", &[3; 64], None).unwrap();
    assert_eq!(db.key_memory(b"k").unwrap().encoding, "heap");
    // 2nd consecutive permanent small write: now demotes to Compact.
    db.put(b"k", &[4; 64], None).unwrap();
    assert_eq!(db.key_memory(b"k").unwrap().encoding, "compact");
    check(&db);

    // 2. upsert on empty short bank: small -> small-with-TTL -> small must reset small_seen.
    let db2 = ByteStore::new(1);
    db2.set(b"k", &[9; 512]);
    {
        let mut t = db2.shards[0].table.write();
        let h = db2.hash.hash_bytes(b"k");
        t.upsert(&db2.hash, h, b"k", &[1; 64], None);
        assert!(matches!(t.find(h, b"k"), Some(Bucket::Heap(_))));
        t.upsert(&db2.hash, h, b"k", &[2; 64], Some(ttl));
        assert!(matches!(t.find(h, b"k"), Some(Bucket::Heap(_))));
        t.upsert(&db2.hash, h, b"k", &[3; 64], None);
        assert!(matches!(t.find(h, b"k"), Some(Bucket::Heap(_))));
        t.upsert(&db2.hash, h, b"k", &[4; 64], None);
        assert!(matches!(t.find(h, b"k"), Some(Bucket::Short(_))));
    }
    check(&db2);

    // 3. expire() between two permanent small writes must also reset small_seen.
    let db3 = ByteStore::new(1);
    db3.set(b"anchor", &[1; 64]);
    db3.set(b"k", &[9; 512]);
    db3.put(b"k", &[1; 64], None).unwrap();
    db3.expire(b"k", Some(ttl)).unwrap();
    db3.put(b"k", &[2; 64], None).unwrap();
    assert_eq!(db3.key_memory(b"k").unwrap().encoding, "heap");
    db3.put(b"k", &[3; 64], None).unwrap();
    assert_eq!(db3.key_memory(b"k").unwrap().encoding, "compact");
    check(&db3);
}

#[cfg(feature = "vector")]
#[test]
fn vector_read_holds_the_transaction_guard_and_expiry_is_scheduled() -> std::io::Result<()> {
    use crate::native::{Native, Quantization, vector::diskann_store::NativeVector};
    let store = ByteStore::new(1);
    let key = b"guard";
    let (hash, shard) = store.write_route(key);
    let table = &store.shards[shard].table;
    Native::new(&store).vadd(key, b"a", &[1., 0.])?;
    store
        .with_vector(key, None, |v| {
            // EXEC cannot change the borrowed row until the reader has finished.
            assert!(table.try_write().is_none());
            assert!(v.vismember(b"a"));
            Ok(())
        })?
        .unwrap();
    assert!(table.try_write().is_some());
    let replacement = NativeVector::new(2, 2, 16, 64, Quantization::Q8, &[1., 0.], None)?;
    replacement.vadd(b"b", &[1., 0.], None)?;
    let at = Instant::now();
    let mut guard = table.write();
    let retired = store.install_vector_locked(&mut guard, hash, key, replacement, Some(at), false);
    drop(guard);
    drop(retired);
    assert_eq!(store.sweep_budget(1).removed, 1);
    assert!(table.read().find(hash, key).is_none());
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn expired_vector_edits_respect_paused_reclamation() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    let db = crate::native::Native::new(&store);
    let key = b"v";
    db.vadd(key, b"a", &[1., 0.])?;
    let (hash, shard) = store.write_route(key);
    let table = &store.shards[shard].table;
    let bucket = table.read().find(hash, key).unwrap();
    store.set_expiry_pause(u64::MAX);
    table.write().set_deadline(bucket, Some(Instant::now()));
    assert!(!db.vrem(key, b"a")?);
    assert!(!db.vsetattr(key, b"a", b"{}")?);
    assert!(table.read().find(hash, key).is_some());
    store.set_expiry_pause(0);
    assert!(!db.vrem(key, b"a")?);
    assert!(table.read().find(hash, key).is_none());
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn scoped_vector_read_emits_inline_access_without_container_delta() -> std::io::Result<()> {
    let store = ByteStore::new(1);
    store.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let db = crate::native::Native::new(&store);
    let key = b"v";
    db.vadd(key, b"a", &[1., 0.])?;
    assert_eq!(store.key_memory(key).unwrap().frequency, 5);

    // Read-only scoped VSIM emits inline TransactionEdit::Access (no Box<ContainerDelta>).
    let mut emitted_access = false;
    store.transaction_scope(|read| {
        let entry = read.scope_entry(key);
        let mut sets = crate::native::ScopedSets::new(|_| {});
        assert!(sets.bind(key, entry, 0, 1));
        let vec_db = sets.backend().unwrap().vector_backend().unwrap();
        let hits = vec_db
            .vec_vsearch(
                key,
                crate::native::VectorQuery::Element(b"a"),
                &crate::native::VectorSearch::default(),
            )?
            .unwrap()
            .unwrap();
        assert_eq!(hits.len(), 1);
        let mut edits = Vec::new();
        sets.finish(|_, edit| {
            assert!(
                matches!(edit, crate::TransactionEdit::Access(_)),
                "expected inline Access edit, got {edit:?}"
            );
            emitted_access = true;
            edits.push((key.to_vec(), edit));
        })?;
        Ok((edits, ()))
    })?;
    assert!(emitted_access);
    assert_eq!(store.key_memory(key).unwrap().frequency, 6);

    // Under NO-TOUCH, unchanged access emits no edit at all.
    let mut emitted_any = false;
    store.transaction_scope(|read| {
        let _no_touch = crate::AccessNoTouch::enter();
        let entry = read.scope_entry(key);
        let mut sets = crate::native::ScopedSets::new(|_| {});
        assert!(sets.bind(key, entry, 0, 1));
        let vec_db = sets.backend().unwrap().vector_backend().unwrap();
        let _ = vec_db.vec_vcard(key)?;
        let mut edits = Vec::new();
        sets.finish(|_, edit| {
            emitted_any = true;
            edits.push((key.to_vec(), edit));
        })?;
        Ok((edits, ()))
    })?;
    assert!(!emitted_any);
    assert_eq!(store.key_memory(key).unwrap().frequency, 6);
    Ok(())
}
