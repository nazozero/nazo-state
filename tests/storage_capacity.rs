#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore, MemoryIntrospection};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-storage-capacity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn payload(key: u64) -> Vec<u8> {
    (0..257)
        .map(|offset| key.wrapping_mul(31).wrapping_add(offset) as u8)
        .collect()
}

#[test]
fn shrink_leaves_wal_unchanged_and_allows_transactions_and_recovery() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&directory.0).unwrap());
    let wal = directory.0.join("state.wal");
    let final_wal;
    {
        let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
        for key in 0u64..128 {
            assert!(
                store
                    .insert(key.to_le_bytes().to_vec(), payload(key))
                    .unwrap()
                    .is_none()
            );
        }
        for key in 8u64..128 {
            assert_eq!(store.remove(key.to_le_bytes()).unwrap(), Some(payload(key)));
        }
        store
            .insert_until(
                1000u64.to_le_bytes().to_vec(),
                payload(1000),
                Instant::now() + Duration::from_secs(3600),
            )
            .unwrap();
        store
            .insert_until(
                1001u64.to_le_bytes().to_vec(),
                payload(1001),
                Instant::now() - Duration::from_secs(1),
            )
            .unwrap();
        let zero = 0u64.to_le_bytes();
        let prepared = store.prepare_read(&zero);
        let before = std::fs::read(&wal).unwrap();
        store.shrink_to_fit().unwrap();
        assert_eq!(std::fs::read(&wal).unwrap(), before);
        assert_eq!(store.resident_len().unwrap(), 10);
        assert_eq!(
            prepared.read(|value| value.map(<[u8]>::to_vec)).unwrap(),
            Some(payload(0))
        );
        assert_eq!(
            store
                .read(&1001u64.to_le_bytes(), |value| value.map(<[u8]>::to_vec))
                .unwrap(),
            None
        );
        for key in 0u64..8 {
            store
                .transaction([key.to_le_bytes(), (key + 128).to_le_bytes()], |entries| {
                    assert_eq!(entries[0].unwrap().value, &payload(key));
                    assert!(entries[1].is_none());
                    ([Change::Delete, Change::set(payload(key + 128))], ())
                })
                .unwrap();
        }
        for key in 200u64..216 {
            store
                .insert(key.to_le_bytes().to_vec(), payload(key))
                .unwrap();
        }
        assert_eq!(
            prepared.read(|value| value.map(<[u8]>::to_vec)).unwrap(),
            None
        );
        final_wal = std::fs::read(&wal).unwrap();
        assert!(final_wal.len() > before.len());
        assert!(final_wal.starts_with(&before));
        store.shrink_to_fit().unwrap();
        assert_eq!(std::fs::read(&wal).unwrap(), final_wal);
    }
    let recovered = DurableStore::open_with_shards(&directory.0, 4).unwrap();
    assert_eq!(std::fs::read(&wal).unwrap(), final_wal);
    assert_eq!(recovered.resident_len().unwrap(), 25);
    for key in 0u64..128 {
        assert_eq!(
            recovered
                .read(&key.to_le_bytes(), |value| value.map(<[u8]>::to_vec))
                .unwrap(),
            None
        );
    }
    for key in (128u64..136).chain(200u64..216).chain([1000]) {
        assert_eq!(
            recovered
                .read(&key.to_le_bytes(), |value| value.map(<[u8]>::to_vec))
                .unwrap(),
            Some(payload(key))
        );
    }
    assert_eq!(
        recovered
            .read(&1001u64.to_le_bytes(), |value| value.map(<[u8]>::to_vec))
            .unwrap(),
        None
    );
}

#[test]
fn shrink_rejects_a_failed_journal() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&directory.0).unwrap());
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    store.insert(vec![1], vec![7]).unwrap();
    std::fs::create_dir(directory.0.join("checkpoint.tmp")).unwrap();
    assert!(store.checkpoint().is_err());
    assert!(store.shrink_to_fit().is_err());
    assert!(store.memory_allocated().is_err());
    assert!(store.memory_usage().is_err());
}
