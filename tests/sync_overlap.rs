//! Native ownership and forward progress while overlapping durable puts finish.
#![cfg(all(target_os = "linux", feature = "persistence"))]
struct TestDir(std::path::PathBuf);
impl TestDir {
    fn new(label: &str) -> Self {
        let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = parent.join(format!(
            "nazo-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
use nazo_state::DurableStore;
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

#[test]
fn overlapping_bytes_return_exact_predecessors_through_checkpoints_and_reopen() {
    for ordinary_wal in [false, true] {
        check_overlapping_bytes(ordinary_wal);
    }
}

fn check_overlapping_bytes(ordinary_wal: bool) {
    let directory = TestDir::new("overlap-bytes");
    // A fresh Linux Sync store chooses extents. Seed the other format using
    // the public Write opener, then run the same history through both formats.
    if ordinary_wal {
        drop(nazo_state::WriteStore::open_with_shards(&directory.0, 1).unwrap());
    }
    let s = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    // Distinct keys share the same lane. Equal keys share predecessor chains.
    let key = |n: usize| [n as u8];
    let bytes = |n: usize| n.to_le_bytes().repeat(2048);
    let read_id = |value: &[u8]| {
        let n = usize::from_le_bytes(value[..size_of::<usize>()].try_into().unwrap());
        assert_eq!(value, bytes(n));
        n
    };
    s.insert_until(
        key(1).to_vec(),
        bytes(9999),
        Instant::now() - Duration::from_secs(1),
    )
    .unwrap();
    for n in 0..2 {
        assert!(s.insert(key(n).to_vec(), bytes(n)).unwrap().is_none());
    }
    let edges = Mutex::new(Vec::new());
    let start = Barrier::new(5);
    std::thread::scope(|sc| {
        for worker in 0..4 {
            let (db, edges, start, bytes, read_id) = (&s, &edges, &start, &bytes, &read_id);
            sc.spawn(move || {
                start.wait();
                // Each of four writers touches both keys and uses distinct payloads.
                for seq in 0..64 {
                    let id = 2 + worker * 64 + seq;
                    let prev = db.insert(key(id % 2).to_vec(), bytes(id)).unwrap().unwrap();
                    edges.lock().unwrap().push((id, read_id(&prev)));
                }
            });
        }
        start.wait();
        for _ in 0..3 {
            s.checkpoint().unwrap();
        }
    });
    let mut next = [None; 258];
    for (new, old) in edges.into_inner().unwrap() {
        assert_eq!(new % 2, old % 2);
        assert!(next[old].replace(new).is_none());
    }
    let mut ends = Vec::new();
    for first in 0..2 {
        let mut at = first;
        let mut n = 0;
        while let Some(id) = next[at] {
            at = id;
            n += 1;
            assert!(n <= 128);
        }
        assert_eq!(n, 128);
        assert_eq!(s.read(&key(first), |v| v.map(read_id)).unwrap(), Some(at));
        ends.push(at);
    }
    drop(s);
    let reopened = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    for (k, last) in ends.into_iter().enumerate() {
        assert_eq!(
            reopened.read(&key(k), |v| v.map(read_id)).unwrap(),
            Some(last)
        );
    }
}

#[test]
fn borrowed_puts_and_owned_exchange_share_one_key_order() {
    let directory = TestDir::new("mixed-ordinary");
    drop(nazo_state::WriteStore::open_with_shards(&directory.0, 1).unwrap());
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    let mut last = 0;
    for _ in 0..16 {
        store.put(b"k", &[0], None).unwrap();
        let start = Barrier::new(3);
        let previous = std::thread::scope(|s| {
            for value in [1, 2] {
                let (store, start) = (&store, &start);
                s.spawn(move || {
                    start.wait();
                    store.put(b"k", &[value], None).unwrap();
                });
            }
            start.wait();
            store.insert(b"k".to_vec(), vec![3]).unwrap().unwrap()
        });
        last = store.read(b"k", |value| value.unwrap()[0]).unwrap();
        // The owned exchange can follow the seed or either borrowed put.
        // Its predecessor cannot also be the final value. If the exchange
        // finishes last, its predecessor must be one of the borrowed values.
        assert_eq!(previous.len(), 1);
        assert!(matches!(
            (previous[0], last),
            (0, 1 | 2) | (1, 2 | 3) | (2, 1 | 3)
        ));
    }
    drop(store);
    let reopened = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    assert!(reopened.read(b"k", |v| v == Some(&[last])).unwrap());
}
