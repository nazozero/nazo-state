#![cfg(feature = "persistence")]

use nazo_state::DurableStore;
use serde::Deserialize;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = parent.join(format!(
            "owned-many-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        if self.0.exists() {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
}
#[derive(Debug, Deserialize, PartialEq)]
enum Operation {
    Put {
        key: Vec<u8>,
        value: Vec<u8>,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: Vec<u8>,
    },
}

fn frames(path: &Path) -> Vec<Vec<Operation>> {
    let wal = fs::read(path.join("state.wal")).unwrap();
    assert_eq!(&wal[..8], b"NZSTATE1");
    let mut at = 8;
    let mut result = vec![];
    while at < wal.len() {
        let len = u64::from_le_bytes(wal[at..at + 8].try_into().unwrap());
        assert_eq!(
            !len,
            u64::from_le_bytes(wal[at + 8..at + 16].try_into().unwrap())
        );
        let crc = u32::from_le_bytes(wal[at + 16..at + 20].try_into().unwrap());
        at += 20;
        let payload = &wal[at..at + len as usize];
        assert_eq!(crc32fast::hash(payload), crc);
        result.push(postcard::from_bytes(payload).unwrap());
        at += len as usize;
    }
    result
}

fn snapshot(store: &DurableStore) -> Vec<Option<u8>> {
    store
        .read_many_dyn(&[&[0], &[1], &[2], &[3]], |entries| {
            entries.iter().map(|v| v.map(|b| b[0])).collect()
        })
        .unwrap()
}

#[test]
fn old_format_one_frame_per_operation_and_expired_resident_receives_a_tombstone() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    let store = DurableStore::open_with_shards(&dir.0, 4).unwrap();
    let expires = Instant::now() + Duration::from_millis(200);
    store.insert_until(vec![0], vec![10], expires).unwrap();
    store.insert_until(vec![1], vec![11], expires).unwrap();
    let seed_count = frames(&dir.0).len();
    store
        .replace_many_owned(vec![
            (vec![0], vec![12]),
            (vec![2], vec![20]),
            (vec![0], vec![13]),
        ])
        .unwrap();
    std::thread::sleep(
        expires.saturating_duration_since(Instant::now()) + Duration::from_millis(5),
    );
    assert_eq!(snapshot(&store), [Some(13), None, Some(20), None]);
    assert_eq!(
        store
            .remove_many_owned(vec![vec![1], vec![2], vec![2], vec![3]])
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .remove_many_owned(vec![vec![1], vec![2], vec![3]])
            .unwrap(),
        0
    );
    store.replace_many_owned(vec![]).unwrap();
    assert_eq!(store.remove_many_owned(vec![]).unwrap(), 0);
    assert_eq!(
        store
            .replace_many_owned(vec![(vec![0], vec![1]); 65])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        store
            .remove_many_owned(vec![vec![0]; 65])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    let data = frames(&dir.0);
    assert_eq!(data.len(), seed_count + 3);
    let mut puts = data[seed_count]
        .iter()
        .map(|op| match op {
            Operation::Put {
                key,
                value,
                expires_at: None,
            } => (key[0], value[0]),
            other => panic!("unexpected replacement record {other:?}"),
        })
        .collect::<Vec<_>>();
    puts.sort_unstable();
    assert_eq!(puts, [(0, 13), (2, 20)]);
    let mut deletes = data[seed_count + 1]
        .iter()
        .map(|op| match op {
            Operation::Delete { key } => key[0],
            other => panic!("unexpected deletion record {other:?}"),
        })
        .collect::<Vec<_>>();
    deletes.sort_unstable();
    assert_eq!(deletes, [1, 2, 3]);
    let mut all_missing = data[seed_count + 2]
        .iter()
        .map(|op| match op {
            Operation::Delete { key } => key[0],
            other => panic!("unexpected record for all missing delete {other:?}"),
        })
        .collect::<Vec<_>>();
    all_missing.sort_unstable();
    assert_eq!(all_missing, [1, 2, 3]);
    drop(store);
    let reopened = DurableStore::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(snapshot(&reopened), [Some(13), None, None, None]);
}

#[test]
fn borrowed_replacements_match_owned_frames_and_outlive_input() {
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0).unwrap();
    let key = vec![0xf1; 16384];
    {
        let value = vec![0x91; 32768];
        let entries = vec![
            (key.as_slice(), b"old".as_slice()),
            (b"", b""),
            (&key, &value),
        ];
        store
            .replace_many_owned(
                entries
                    .iter()
                    .map(|(k, v)| (k.to_vec(), v.to_vec()))
                    .collect(),
            )
            .unwrap();
        store.replace_many_borrowed(entries).unwrap();
    }
    assert!(
        store
            .read(&key, |v| v.unwrap().iter().all(|&b| b == 0x91))
            .unwrap()
    );
    assert!(store.replace_many_borrowed(vec![]).is_ok());
    assert_eq!(
        store
            .replace_many_borrowed(vec![(b"", b""); 65])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    drop(store);
    let journal = frames(&dir.0);
    assert_eq!(journal.len(), 2);
    assert_eq!(journal[0], journal[1]);
    let store = DurableStore::open(&dir.0).unwrap();
    assert!(
        store
            .read(&key, |v| v == Some(&vec![0x91; 32768][..]))
            .unwrap()
    );
    assert!(store.read(b"", |v| v == Some(&[][..])).unwrap());
}

#[test]
fn borrowed_delete_matches_owned_tombstones_and_counts() {
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0).unwrap();
    let key = vec![0xff; 16 * 1024];
    let views = vec![key.as_slice(), b"", key.as_slice(), b"absent"];
    for borrowed in [false, true] {
        store.put(&key, b"value", None).unwrap();
        store.put(b"", b"other", None).unwrap();
        let removed = if borrowed {
            store.remove_many_borrowed(views.clone()).unwrap()
        } else {
            store
                .remove_many_owned(views.iter().map(|k| k.to_vec()).collect())
                .unwrap()
        };
        assert_eq!(removed, 2);
    }
    let journal = frames(&dir.0);
    assert_eq!(journal.len(), 6);
    assert_eq!(journal[2], journal[5]);
    assert_eq!(journal[5].len(), 3);
    assert_eq!(store.remove_many_borrowed(vec![]).unwrap(), 0);
    assert_eq!(
        store
            .remove_many_borrowed(vec![b""; 65])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    drop(store);
    let reopened = DurableStore::open(&dir.0).unwrap();
    for key in views {
        assert!(reopened.read(key, |v| v.is_none()).unwrap());
    }
}

#[test]
#[ignore]
fn owned_many_fault_worker() {
    let dir = PathBuf::from(std::env::var_os("NAZO_OWNED_FAULT_DIR").unwrap());
    let op = std::env::var("NAZO_OWNED_OP").unwrap();
    let phase = std::env::var("NAZO_OWNED_PHASE").unwrap();
    if phase != "reopen" {
        drop(nazo_state::WriteStore::open(&dir).unwrap());
    }
    let store = DurableStore::open_with_shards(&dir, 4).unwrap();
    if phase == "reopen" {
        let expected = match std::env::var("NAZO_OWNED_STATE").unwrap().as_str() {
            "old" => vec![Some(10), Some(11), Some(12), None],
            "put" => vec![Some(20), Some(21), Some(22), None],
            "delete" => vec![None, None, None, None],
            a => panic!("state {a}"),
        };
        assert_eq!(snapshot(&store), expected);
        let recovered = frames(&dir);
        let n = if expected[0] == Some(10) { 1 } else { 2 };
        assert_eq!(recovered.len(), n);
        assert!(recovered.iter().all(|f| f.len() == 3));
        println!("RECOVERED {n} complete frame(s) {expected:?}");
        return;
    }
    store
        .replace_many_owned(vec![
            (vec![0], vec![10]),
            (vec![1], vec![11]),
            (vec![2], vec![12]),
        ])
        .unwrap();
    assert_eq!(snapshot(&store), [Some(10), Some(11), Some(12), None]);
    fs::write(dir.join("armed"), b"").unwrap();
    let result = if op == "put" {
        store.replace_many_owned(vec![
            (vec![1], vec![21]),
            (vec![0], vec![19]),
            (vec![2], vec![22]),
            (vec![0], vec![20]),
        ])
    } else {
        store
            .remove_many_owned(vec![vec![1], vec![0], vec![2], vec![0]])
            .map(|count| assert_eq!(count, 3))
    };
    if phase == "ack" {
        result.unwrap();
        println!("OWNED-ACK");
        io::stdout().flush().unwrap();
        fs::write(dir.join("ack"), b"acknowledged").unwrap();
        loop {
            std::thread::park();
        }
    }
    let expected_errno: i32 = std::env::var("NAZO_OWNED_ERRNO").unwrap().parse().unwrap();
    assert_eq!(result.unwrap_err().raw_os_error(), Some(expected_errno));
    assert!(
        store
            .read(&[0], |_| panic!("poison admitted reader"))
            .is_err()
    );
    assert!(store.replace_many_owned(vec![(vec![9], vec![99])]).is_err());
    assert!(store.remove_many_owned(vec![vec![0], vec![1]]).is_err());
    println!("POISON {expected_errno}");
}
