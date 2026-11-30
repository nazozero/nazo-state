use crate::config::{Data, Key};
use kevy_hash::KevyHash;
use kevy_store::{SetCondition, Store};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

// This reproduces the published embedded router without changing it. The
// official keyspace object and its public walk_page API supply the placement.
// It intentionally omits the facade's locks: these are structural counts,
// never an alternative performance implementation.
pub fn count_placement(data: &Data, shards: usize) {
    let mut stores: Vec<_> = (0..shards).map(|_| Store::new()).collect();
    for (i, key) in data.keys.iter().enumerate() {
        let id = key.as_slice().kevy_hash() as usize & (shards - 1);
        stores[id].set(key, data.value(i, 0).to_vec(), None, SetCondition::Always);
    }
    let mut seen = vec![false; data.keys.len()];
    let mut capacities = BTreeMap::<usize, usize>::new();
    let mut starts_hist = BTreeMap::<usize, usize>::new();
    let mut bound_hist = BTreeMap::<usize, usize>::new();
    let mut probe_hist = BTreeMap::<usize, usize>::new();
    let mut eq_hist = BTreeMap::<usize, usize>::new();
    let mut all_groups = 0usize;
    let mut all_equalities = 0usize;
    for (id, store) in stores.iter().enumerate() {
        let (first, _) = store.walk_page(0, 1, None);
        assert_ne!(first, 0, "diagnostic expects populated multi-slot shards");
        let capacity = 1usize.checked_shl((first >> 56) as u32).unwrap();
        let mask = capacity - 1;
        *capacities.entry(capacity).or_default() += 1;
        let mut slots = vec![None::<Key>; capacity];
        let mut cursor = 0;
        for (slot, entry) in slots.iter_mut().enumerate() {
            let (next, rows) = store.walk_page(cursor, 1, None);
            assert!(rows.len() <= 1);
            if let Some(bytes) = rows.first() {
                let key: Key = bytes.as_slice().try_into().unwrap();
                let index = u64::from_le_bytes(key[8..].try_into().unwrap()) as usize;
                assert_eq!(key, data.keys[index]);
                assert!(!seen[index]);
                seen[index] = true;
                assert_eq!(key.as_slice().kevy_hash() as usize & (shards - 1), id);
                store.get_shared_with(&key, |value| assert_eq!(value, Some(data.value(index, 0)))).unwrap();
                *entry = Some(key);
            }
            if slot + 1 == capacity {
                assert_eq!(next, 0);
            } else {
                assert_eq!((next & ((1u64 << 56) - 1)) as usize, slot + 1);
            }
            cursor = next;
        }
        let mut starts = BTreeSet::new();
        for (expected_slot, query) in slots.iter().enumerate().filter_map(|(i,k)| k.as_ref().map(|k|(i,k))) {
            let hash = query.as_slice().kevy_hash();
            let tag = (hash >> 57) as u8;
            let start = hash as usize & mask;
            starts.insert(start);
            let mut group_start = start;
            let mut groups = 0;
            let mut equalities = 0;
            'probe: loop {
                groups += 1;
                assert!(groups <= capacity / 16 + 1);
                let mut empty = false;
                for offset in 0..16 {
                    let slot = (group_start + offset) & mask;
                    if let Some(key) = &slots[slot] {
                        if (key.as_slice().kevy_hash() >> 57) as u8 == tag {
                            equalities += 1;
                            if key == query {
                                assert_eq!(slot, expected_slot);
                                break 'probe;
                            }
                        }
                    } else {
                        empty = true;
                    }
                }
                assert!(!empty, "published probe would stop before the resident key");
                group_start = (group_start + 16) & mask;
            }
            assert_eq!(groups, ((expected_slot + capacity - start) & mask) / 16 + 1);
            *probe_hist.entry(groups).or_default() += 1;
            *eq_hist.entry(equalities).or_default() += 1;
            all_groups += groups;
            all_equalities += equalities;
        }
        // Low shard bits are fixed. If bucket capacity C >= shard count S,
        // there are at most C/S starts; if C < S there is exactly one.
        let upper = (capacity / shards).max(1);
        assert!(starts.len() <= upper);
        *starts_hist.entry(starts.len()).or_default() += 1;
        *bound_hist.entry(upper).or_default() += 1;
    }
    assert!(seen.iter().all(|v| *v));
    println!("{}", json!({"diagnostic":"official_kevy_physical_placement", "shards":shards,
        "keys":data.keys.len(), "capacity_histogram":capacities,
        "distinct_starts_histogram":starts_hist, "conditional_start_upper_bound_histogram":bound_hist,
        "probe_groups_histogram":probe_hist, "equality_candidates_histogram":eq_hist,
        "mean_probe_groups":all_groups as f64 / data.keys.len() as f64,
        "mean_equality_candidates":all_equalities as f64 / data.keys.len() as f64,
        "all_full_values_checked":true, "timed":false,
        "layout_source":"kevy-store 7.0.0 public walk_page, one physical slot per call",
        "facade_locks_omitted_for_structural_diagnostic":true}));
}
