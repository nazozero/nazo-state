use super::*;
use crate::{AccessConfig, AccessMode, AccessNoTouch, ByteStore, MemoryIntrospection};
use std::time::Duration;

// Expected values come from current owners, not from Footprint, cached totals,
// or the production memory_usage implementation.
fn physical_table(table: &Table) -> super::super::MemoryUsage {
    let mut expected = table.short.physical_usage();
    expected.allocated_bytes +=
        table.heap.rows.allocation_size() + table.long.rows.allocation_size();
    for access in [&table.heap.access, &table.long.access]
        .into_iter()
        .flatten()
    {
        expected.allocated_bytes += std::mem::size_of::<Access>()
            + access.physical_word_capacity() * std::mem::size_of::<u32>();
    }
    for row in &table.heap.rows {
        expected.allocated_bytes += row.body.data.capacity();
        expected.payload_bytes += usize::from(row.body.key_len & 31) + row.body.data.len();
        expected.keys += 1;
    }
    for row in &table.long.rows {
        expected.allocated_bytes += row.body.bytes.len();
        expected.payload_bytes += row.body.bytes.len();
        expected.keys += 1;
    }
    expected
}

// Reconcile the existing table MemoryUsage contract. Process RSS and control
// allocations outside that contract are measured separately.
fn check(store: &ByteStore) {
    let mut expected = super::super::MemoryUsage {
        allocated_bytes: std::mem::size_of::<ByteStore>()
            + store.shards.len() * std::mem::size_of::<super::super::Shard>()
            + std::mem::size_of::<super::super::usage::Totals>()
            + std::mem::size_of::<super::super::access::Settings>()
            + 4 * std::mem::size_of::<usize>(),
        ..Default::default()
    };
    for shard in &store.shards {
        let table = shard.table.read();
        let physical = physical_table(&table);
        assert_eq!(
            table.memory_usage(),
            physical,
            "table accounting differs from physical owners"
        );
        table.short.assert_accounting();
        table.heap.assert_accounting();
        table.long.assert_accounting();
        if let Some(access) = &table.heap.access {
            assert_eq!(access.buckets(), table.heap.rows.num_buckets());
        }
        if let Some(access) = &table.long.access {
            assert_eq!(access.buckets(), table.long.rows.num_buckets());
        }
        expected.allocated_bytes += physical.allocated_bytes;
        expected.payload_bytes += physical.payload_bytes;
        expected.keys += physical.keys;
    }
    let observed = store.memory_usage();
    assert_eq!(observed.keys, expected.keys);
    assert_eq!(observed.payload_bytes, expected.payload_bytes);
    assert_eq!(observed.allocated_bytes, expected.allocated_bytes);
    assert!(observed.peak_bytes >= expected.allocated_bytes);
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
    store.restore(key, Some(b"abcd"), None);
    check(&store);
    store.restore_no_evict(key, true).unwrap();
    check(&store);
    store.restore_suffix(key, 4, 2, b"XYZ", None, now).unwrap();
    check(&store);
    store.restore_field(key, 1, b"Q", None, now).unwrap();
    check(&store);
    store.restore_deadline(key, deadline, now).unwrap();
    check(&store);
    assert!(store.restore_renewal(key, 5, Some(None), now).unwrap());
    check(&store);
    let before = store.memory_usage();
    assert!(store.restore_no_evict(b"missing", true).is_err());
    assert!(store.restore_deadline(b"missing", deadline, now).is_err());
    assert!(store.restore_suffix(key, 99, 0, b"x", None, now).is_err());
    assert!(store.restore_field(key, 99, b"x", None, now).is_err());
    assert!(store.restore_renewal(key, 99, Some(None), now).is_err());
    assert!(!store.restore_renewal(b"missing", 5, None, now).unwrap());
    assert_eq!(store.memory_usage(), before);
    check(&store);
    assert!(store.restore_renewal(key, 5, None, now).unwrap());
    check(&store);
    store.restore(key, None, None);
    check(&store);
    store.put(key, &[9; 512], None).unwrap();
    check(&store);
    store
        .configure_access(config(AccessMode::Disabled))
        .unwrap();
    check(&store);
}

#[test]
fn publication_accounting_records_and_bounds_owner_layout() {
    use super::super::{Shard, TableLock, usage::Totals};
    use std::mem::{align_of, size_of};
    use std::sync::{Arc, atomic::AtomicU64};

    // The reviewed publication owner before the candidate. This common oracle
    // is present in both arms; a larger owner is a measured cost, not free padding.
    struct PreviousTableLock {
        _inner: parking_lot::RwLock<Table>,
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
    for key in &keys {
        store.put(key, b"x", None).unwrap();
        stamp(&store, key, old_word());
    }
    for key in &keys {
        assert_eq!(store.key_memory(key).unwrap().idle_seconds, 10);
        store
            .get(key, |value| assert_eq!(value, Some(b"x".as_slice())))
            .unwrap();
        assert_eq!(store.key_memory(key).unwrap().idle_seconds, 10);
    }
    store.shrink_to_fit();
    for key in &keys {
        assert_eq!(store.key_memory(key).unwrap().idle_seconds, 10);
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
    assert_eq!(store.key_memory(&keys[2]).unwrap().idle_seconds, 10);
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
fn component_accounting_records_physical_and_guard_layout() {
    use super::super::{
        Shard, TableLock,
        usage::{TableEdit, TableWrite},
    };
    use std::mem::{align_of, size_of};
    let [compact, deadlines, width, short_bank, wide_bank] = Compact::physical_layout();
    println!(
        "COMPONENT_LAYOUT {{\"table\":{},\"table_align\":{},\"compact\":{},\"deadlines\":{},\"width\":{},\"short_bank\":{},\"wide_bank\":{},\"rows_heap\":{},\"rows_packed\":{},\"table_lock\":{},\"shard\":{},\"store\":{},\"read_guard\":{},\"write_guard\":{},\"exclusive_guard\":{}}}",
        size_of::<Table>(),
        align_of::<Table>(),
        compact,
        deadlines,
        width,
        short_bank,
        wide_bank,
        size_of::<Rows<Heap>>(),
        size_of::<Rows<Packed>>(),
        size_of::<TableLock>(),
        size_of::<Shard>(),
        size_of::<ByteStore>(),
        size_of::<parking_lot::RwLockReadGuard<'_, Table>>(),
        size_of::<TableWrite<'_>>(),
        size_of::<TableEdit<'_>>(),
    );
}

#[test]
fn stable_writes_keep_and_nx_conditions_preserve_owned_bytes_and_peak() {
    for mode in [
        AccessMode::Disabled,
        AccessMode::Lru,
        AccessMode::Lfu,
        AccessMode::Lrm,
    ] {
        let store = ByteStore::new(1);
        store.configure_access(config(mode)).unwrap();
        for (key, length) in [
            (b"small".as_slice(), 8),
            (b"heap", 4096),
            (b"long:component:stable", 64),
        ] {
            let value = vec![11; length];
            store.set(key, &value);
            check(&store);
            let before = store.memory_usage();
            for _ in 0..16 {
                store.set(key, &value);
                let kept = store
                    .update_borrowed(key, |old| {
                        assert_eq!(old.unwrap().value, value);
                        (Change::Keep, true)
                    })
                    .unwrap();
                assert!(kept);
                assert!(
                    !crate::native::Native::new(&store)
                        .set_nx(key, b"not installed")
                        .unwrap()
                );
            }
            assert_eq!(store.get_owned(key), Some(value));
            assert_eq!(store.memory_usage(), before);
            check(&store);
        }
    }
}

#[cfg(feature = "persistence")]
#[test]
fn successful_restore_keeps_physical_owners_and_publication_exact() {
    let mut store = ByteStore::new(4);
    let empty = store.memory_usage().allocated_bytes;
    let now = Instant::now();
    let deadline = now + Duration::from_secs(3600);
    let key = b"long:component:restore";
    store.configure_access(config(AccessMode::Lru)).unwrap();
    store.restore(b"short", Some(b"value"), None);
    check(&store);
    store.restore(b"heap", Some(&[13; 512]), Some(deadline));
    check(&store);
    store.restore(key, Some(b"abcd"), None);
    check(&store);
    store.restore_no_evict(key, true).unwrap();
    store.restore_suffix(key, 4, 2, b"XYZ", None, now).unwrap();
    check(&store);
    store.restore_field(key, 1, b"Q", None, now).unwrap();
    check(&store);
    assert_eq!(store.get_owned(key).as_deref(), Some(b"aQXYZ".as_slice()));
    store.restore_deadline(key, deadline, now).unwrap();
    check(&store);
    assert!(store.restore_renewal(key, 5, Some(None), now).unwrap());
    check(&store);
    assert_eq!(store.expiration(key), Some(None));
    let peak = store.memory_usage().peak_bytes;
    for key in [b"short".as_slice(), b"heap", key] {
        store.restore(key, None, None);
        check(&store);
    }
    store
        .configure_access(config(AccessMode::Disabled))
        .unwrap();
    store.shrink_to_fit();
    check(&store);
    assert_eq!(store.memory_usage().allocated_bytes, empty);
    assert_eq!(store.memory_usage().peak_bytes, peak);
}

#[test]
fn whole_table_take_and_replace_publish_the_owner_contribution() {
    let mut store = ByteStore::new(1);
    let empty = store.memory_usage().allocated_bytes;
    store.set(b"long:usage:take", &[7; 4096]);
    store.set(b"small", b"value");
    let before = store.memory_usage();
    let detached = {
        let mut table = store.shards[0].table.write();
        let old = std::mem::take(&mut *table);
        assert_eq!(store.memory_usage(), before);
        old
    };
    check(&store);
    assert_eq!(store.memory_usage().allocated_bytes, empty);
    assert_eq!(store.memory_usage().keys, 0);
    assert_eq!(store.memory_usage().payload_bytes, 0);
    assert_eq!(store.memory_usage().peak_bytes, before.peak_bytes);
    assert!(physical_table(&detached).allocated_bytes > 0);
    drop(detached);
    check(&store);

    store.set(b"long:usage:write-replace", &[8; 8192]);
    let before = store.memory_usage();
    {
        let mut table = store.shards[0].table.write();
        *table = Table::default();
        assert_eq!(store.memory_usage(), before);
    }
    check(&store);
    assert_eq!(store.memory_usage().allocated_bytes, empty);
    assert_eq!(store.memory_usage().peak_bytes, before.peak_bytes);

    store.set(b"long:usage:exclusive-replace", &[9; 16384]);
    let before = store.memory_usage();
    let totals = store.totals.clone();
    {
        let mut table = store.shards[0].table.get_mut();
        *table = Table::default();
        assert_eq!(totals.read(), before);
    }
    check(&store);
    assert_eq!(store.memory_usage().allocated_bytes, empty);
    assert_eq!(store.memory_usage().peak_bytes, before.peak_bytes);
}

#[test]
fn whole_table_swap_keeps_contributions_with_distinct_publication_owners() {
    use super::super::{TableLock, usage::Totals};
    use std::sync::Arc;

    let hash = RandomState::new();
    let left_totals = Arc::new(Totals::default());
    let right_totals = Arc::new(Totals::default());
    let left = TableLock::new(left_totals.clone());
    let right = TableLock::new(right_totals.clone());
    let put = |lock: &TableLock, key: &[u8], value: &[u8]| {
        lock.write()
            .upsert(&hash, hash.hash_bytes(key), key, value, None);
    };
    put(&left, b"long:ledger:left", &[1; 64]);
    put(&right, b"long:ledger:right", &[2; 8192]);
    put(&right, b"extra", b"payload");
    let left_before = left_totals.read();
    let right_before = right_totals.read();
    let left_after = physical_table(&right.read());
    let right_after = physical_table(&left.read());
    let assert_contribution = |actual: crate::MemoryUsage, physical: crate::MemoryUsage| {
        assert_eq!(actual.allocated_bytes, physical.allocated_bytes);
        assert_eq!(actual.payload_bytes, physical.payload_bytes);
        assert_eq!(actual.keys, physical.keys);
        assert!(actual.peak_bytes >= actual.allocated_bytes);
    };

    let mut a = left.write();
    let mut b = right.write();
    std::mem::swap(&mut *a, &mut *b);
    assert_eq!(left_totals.read(), left_before);
    assert_eq!(right_totals.read(), right_before);
    drop(a);
    assert_contribution(left_totals.read(), left_after);
    assert_eq!(right_totals.read(), right_before);
    drop(b);
    assert_contribution(right_totals.read(), right_after);
    assert_eq!(
        left_totals.read().peak_bytes,
        left_before.peak_bytes.max(left_after.allocated_bytes)
    );
    assert_eq!(
        right_totals.read().peak_bytes,
        right_before.peak_bytes.max(right_after.allocated_bytes)
    );
}

#[test]
fn shared_totals_follow_explicit_guard_publication_and_peak_order() {
    use super::super::{TableLock, usage::Totals};
    use std::sync::Arc;

    let hash = RandomState::new();
    let totals = Arc::new(Totals::default());
    let left = TableLock::new(totals.clone());
    let right = TableLock::new(totals.clone());
    let put = |lock: &TableLock, key: &[u8], value: &[u8]| {
        lock.write()
            .upsert(&hash, hash.hash_bytes(key), key, value, None);
    };
    put(&left, b"long:ledger:small", &[1; 32]);
    put(&right, b"long:ledger:large", &[2; 8192]);
    put(&right, b"extra", b"value");
    let before = totals.read();
    let a_before = physical_table(&left.read());
    let b_before = physical_table(&right.read());
    assert!(b_before.allocated_bytes > a_before.allocated_bytes);
    let mut a = left.write();
    let mut b = right.write();
    std::mem::swap(&mut *a, &mut *b);
    assert_eq!(totals.read(), before);
    drop(a);
    let intermediate = totals.read();
    assert_eq!(
        intermediate.allocated_bytes,
        before.allocated_bytes - a_before.allocated_bytes + b_before.allocated_bytes
    );
    assert_eq!(
        intermediate.payload_bytes,
        before.payload_bytes - a_before.payload_bytes + b_before.payload_bytes
    );
    assert_eq!(
        intermediate.keys,
        before.keys - a_before.keys + b_before.keys
    );
    assert_eq!(
        intermediate.peak_bytes,
        before.peak_bytes.max(intermediate.allocated_bytes)
    );
    drop(b);
    let after = totals.read();
    assert_eq!(after.allocated_bytes, before.allocated_bytes);
    assert_eq!(after.payload_bytes, before.payload_bytes);
    assert_eq!(after.keys, before.keys);
    assert_eq!(after.peak_bytes, intermediate.peak_bytes);
}
