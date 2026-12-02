#![cfg(feature = "persistence")]
use nazo_state::DurableStore;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::time::SystemTime;

#[derive(Debug, Serialize, Deserialize)]
struct Key {
    id: u64,
    owner: u64,
}
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Key {}
impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        h.write_u64(0);
    }
}

#[derive(Debug, Deserialize)]
enum Operation {
    Put {
        key: Key,
        value: u64,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: Key,
    },
}

fn check(path: &std::path::Path, expected: &[Vec<(u64, u64, Option<u64>)>]) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"NZSTATE1");
    let mut remain = &bytes[8..];
    for ops in expected {
        let len = u64::from_le_bytes(remain[..8].try_into().unwrap());
        assert_eq!(!len, u64::from_le_bytes(remain[8..16].try_into().unwrap()));
        let crc = u32::from_le_bytes(remain[16..20].try_into().unwrap());
        let (payload, tail) = remain[20..].split_at(len as usize);
        assert_eq!(crc32fast::hash(payload), crc);
        let decoded: Vec<Operation> = postcard::from_bytes(payload).unwrap();
        let actual = decoded
            .into_iter()
            .map(|op| match op {
                Operation::Put {
                    key,
                    value,
                    expires_at,
                } => {
                    assert!(expires_at.is_none());
                    (key.id, key.owner, Some(value))
                }
                Operation::Delete { key } => (key.id, key.owner, None),
            })
            .collect::<Vec<_>>();
        assert_eq!(&actual, ops);
        remain = tail;
    }
    assert!(remain.is_empty());
}

#[test]
fn maximum_width_wal_preserves_first_order_and_last_submitted_owner() {
    let dir = std::path::PathBuf::from(std::env::var_os("NAZO_INDEX_QA_DATA").unwrap());
    let path = dir.join("state.wal");
    assert!(!path.exists());
    let store = DurableStore::<Key, u64>::open_with_shards(&dir, 16).unwrap();
    let mut expected = Vec::new();
    let mut state = BTreeMap::new();
    for (epoch, fixed) in [(0, true), (1, false), (2, false)] {
        let mut ids = if fixed {
            (0..64).rev().collect::<Vec<u64>>()
        } else {
            (0..64)
                .map(|n| match n % 4 {
                    0 | 1 => 63 - n / 4,
                    2 => n + 32,
                    _ => n % 9,
                })
                .collect()
        };
        if epoch == 2 {
            ids.rotate_left(17);
        }
        let mut seen = BTreeSet::new();
        let mut order = Vec::new();
        let mut last = BTreeMap::new();
        for (i, &id) in ids.iter().enumerate() {
            if seen.insert(id) {
                order.push(id);
            }
            last.insert(id, epoch * 64 + i as u64);
        }
        let inputs = ids.into_iter().enumerate().map(|(i, id)| {
            let owner = epoch * 64 + i as u64;
            (Key { id, owner }, owner + 1000)
        });
        if epoch < 2 {
            expected.push(
                order
                    .iter()
                    .map(|&id| (id, last[&id], Some(last[&id] + 1000)))
                    .collect(),
            );
            store.replace_many_owned(inputs.collect()).unwrap();
            state.extend(last.into_iter().map(|(id, owner)| (id, owner + 1000)));
        } else {
            expected.push(order.iter().map(|&id| (id, last[&id], None)).collect());
            let removed = order.iter().filter(|id| state.remove(id).is_some()).count();
            assert_eq!(
                store
                    .remove_many_owned(inputs.map(|(k, _)| k).collect())
                    .unwrap(),
                removed
            );
        }
        check(&path, &expected);
    }
    drop(store);
    let bytes = std::fs::read(&path).unwrap();
    let store = DurableStore::<Key, u64>::open_with_shards(&dir, 1).unwrap();
    for id in 0..96 {
        store
            .read(&Key { id, owner: 0 }, |v| assert_eq!(v, state.get(&id)))
            .unwrap();
    }
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    println!(
        "frames={} bytes={} replay_keys={}",
        expected.len(),
        bytes.len(),
        state.len()
    );
}
