use super::*;
use crate::{AccessConfig, AccessMode, AccessNoTouch, ByteStore, MemoryIntrospection};
use std::time::Duration;

fn check(store: &ByteStore) {
    let (mut payload, mut keys) = (0, 0);
    for shard in &store.shards {
        let table = shard.table.read();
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
            assert_eq!(access.buckets(), table.heap.rows.num_buckets());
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
    assert!(store.memory_usage().allocated_bytes >= payload);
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
