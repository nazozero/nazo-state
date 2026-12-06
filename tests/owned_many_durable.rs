#![cfg(feature = "persistence")]

use nazo_state::DurableStore;
use serde::{Deserialize, Serialize, Serializer};
use std::cell::Cell;
use std::fs;
use std::hash::{Hash, Hasher};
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
        key: u64,
        value: u64,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: u64,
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

fn snapshot(store: &DurableStore<u64, u64>) -> Vec<Option<u64>> {
    store
        .read_many_dyn(&[&0, &1, &2, &3], |entries| {
            entries.iter().map(|v| v.copied()).collect()
        })
        .unwrap()
}

#[test]
fn old_format_one_frame_per_operation_and_expired_resident_receives_a_tombstone() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&dir.0).unwrap());
    let store = DurableStore::<u64, u64>::open_with_shards(&dir.0, 4).unwrap();
    let expires = Instant::now() + Duration::from_millis(200);
    store.insert_until(0, 10, expires).unwrap();
    store.insert_until(1, 11, expires).unwrap();
    let seed_count = frames(&dir.0).len();
    store
        .replace_many_owned(vec![(0, 12), (2, 20), (0, 13)])
        .unwrap();
    std::thread::sleep(
        expires.saturating_duration_since(Instant::now()) + Duration::from_millis(5),
    );
    assert_eq!(snapshot(&store), [Some(13), None, Some(20), None]);
    assert_eq!(store.remove_many_owned(vec![1, 2, 2, 3]).unwrap(), 1);
    assert_eq!(store.remove_many_owned(vec![1, 2, 3]).unwrap(), 0);
    store.replace_many_owned(vec![]).unwrap();
    assert_eq!(store.remove_many_owned(vec![]).unwrap(), 0);
    assert_eq!(
        store
            .replace_many_owned(vec![(0, 1); 65])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(
        store.remove_many_owned(vec![0; 65]).unwrap_err().kind(),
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
            } => (*key, *value),
            other => panic!("unexpected replacement record {other:?}"),
        })
        .collect::<Vec<_>>();
    puts.sort_unstable();
    assert_eq!(puts, [(0, 13), (2, 20)]);
    let mut deletes = data[seed_count + 1]
        .iter()
        .map(|op| match op {
            Operation::Delete { key } => *key,
            other => panic!("unexpected deletion record {other:?}"),
        })
        .collect::<Vec<_>>();
    deletes.sort_unstable();
    assert_eq!(deletes, [1, 2, 3]);
    let mut all_missing = data[seed_count + 2]
        .iter()
        .map(|op| match op {
            Operation::Delete { key } => *key,
            other => panic!("unexpected record for all missing delete {other:?}"),
        })
        .collect::<Vec<_>>();
    all_missing.sort_unstable();
    assert_eq!(all_missing, [1, 2, 3]);
    drop(store);
    let reopened = DurableStore::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(snapshot(&reopened), [Some(13), None, None, None]);
}

thread_local! { static FAULT: Cell<&'static str> = const { Cell::new("") }; }

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(transparent)]
struct Codec(u64);
impl Hash for Codec {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0_u64.hash(state)
    }
}
impl Serialize for Codec {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0 == 2 || self.0 == 22 {
            match FAULT.get() {
                "error" => return Err(serde::ser::Error::custom("designated codec failure")),
                "panic" => panic!("designated codec panic"),
                _ => {}
            }
        }
        s.serialize_u64(self.0)
    }
}

#[test]
fn serialization_error_or_unwind_of_put_or_delete_preserves_full_wal_and_healthy_handle() {
    for op in ["put", "delete"] {
        for fault in ["error", "panic"] {
            let dir = Directory::new();
            // This control inspects or faults the single WAL directly.
            drop(nazo_state::WriteStore::<u8, u8>::open(&dir.0).unwrap());
            let store = DurableStore::<Codec, Codec>::open_with_shards(&dir.0, 4).unwrap();
            store
                .replace_many_owned(vec![(Codec(1), Codec(11)), (Codec(2), Codec(12))])
                .unwrap();
            let wal = fs::read(dir.0.join("state.wal")).unwrap();
            FAULT.set(fault);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if op == "put" {
                    // Values 21/22 trigger a value encoding fault; keys 3/4 serialize normally.
                    store.replace_many_owned(vec![(Codec(3), Codec(21)), (Codec(4), Codec(22))])
                } else {
                    store
                        .remove_many_owned(vec![Codec(1), Codec(2)])
                        .map(|_| ())
                }
            }));
            FAULT.set("");
            if fault == "error" {
                assert!(result.unwrap().is_err());
            } else {
                assert!(result.is_err());
            }
            assert_eq!(fs::read(dir.0.join("state.wal")).unwrap(), wal);
            let check = |s: &DurableStore<Codec, Codec>| {
                s.read_many_dyn(&[&Codec(1), &Codec(2), &Codec(3), &Codec(4)], |entries| {
                    assert_eq!(
                        entries
                            .iter()
                            .map(|item| item.map(|v| v.0))
                            .collect::<Vec<_>>(),
                        [Some(11), Some(12), None, None]
                    )
                })
                .unwrap();
            };
            check(&store);
            store
                .replace_many_owned(vec![(Codec(8), Codec(18))])
                .unwrap();
            drop(store);
            let reopened = DurableStore::open(&dir.0).unwrap();
            check(&reopened);
            assert_eq!(
                reopened.read(&Codec(8), |e| e.map(|v| v.0)).unwrap(),
                Some(18)
            );
        }
    }
}

// Linux fault/recovery cases are executed in owned child processes by
// tools/acceptance/check_owned_many_faults.py. These helpers stay inert in ordinary test runs.
#[test]
#[ignore]
fn owned_many_fault_worker() {
    let dir = PathBuf::from(std::env::var_os("NAZO_OWNED_FAULT_DIR").unwrap());
    let op = std::env::var("NAZO_OWNED_OP").unwrap();
    let phase = std::env::var("NAZO_OWNED_PHASE").unwrap();
    if phase != "reopen" {
        drop(nazo_state::WriteStore::<u8, u8>::open(&dir).unwrap());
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
        .replace_many_owned(vec![(0, 10), (1, 11), (2, 12)])
        .unwrap();
    assert_eq!(snapshot(&store), [Some(10), Some(11), Some(12), None]);
    fs::write(dir.join("armed"), b"").unwrap();
    let result = if op == "put" {
        store.replace_many_owned(vec![(1, 21), (0, 19), (2, 22), (0, 20)])
    } else {
        store
            .remove_many_owned(vec![1, 0, 2, 0])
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
            .read(&0, |_| panic!("poison admitted reader"))
            .is_err()
    );
    assert!(store.replace_many_owned(vec![(9, 99)]).is_err());
    assert!(store.remove_many_owned(vec![0, 1]).is_err());
    println!("POISON {expected_errno}");
}

#[test]
fn rejected_values_and_keys_drop_after_unlock_on_serialization_error_or_panic() {
    use std::sync::{Mutex, mpsc};

    // Existing keys and unaffected values are inert. Only the owned argument with
    // id 17 blocks during Drop. Its resource exists solely in this instance.
    #[derive(Deserialize)]
    struct Owner {
        id: u64,
        #[serde(skip)]
        block: Option<Mutex<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
    }
    impl Owner {
        fn new(id: u64) -> Self {
            Self { id, block: None }
        }
    }
    impl Hash for Owner {
        fn hash<H: Hasher>(&self, h: &mut H) {
            self.id.hash(h);
        }
    }
    impl PartialEq for Owner {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
    impl Eq for Owner {}
    impl Serialize for Owner {
        fn serialize<S: Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
            if self.id == 17 {
                match FAULT.get() {
                    "error" => {
                        return Err(serde::ser::Error::custom("staged owner failed encoding"));
                    }
                    "panic" => panic!("staged owner unwound"),
                    _ => {}
                }
            }
            ser.serialize_u64(self.id)
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            if let Some(channels) = self.block.take() {
                let (start, release) = channels.into_inner().unwrap();
                start.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }
    }

    for op in ["put", "delete"] {
        for fault in ["error", "panic"] {
            let dir = Directory::new();
            // This control inspects or faults the single WAL directly.
            drop(nazo_state::WriteStore::<u8, u8>::open(&dir.0).unwrap());
            let store = DurableStore::<Owner, Owner>::open_with_shards(&dir.0, 1).unwrap();
            store
                .replace_many_owned(vec![
                    (Owner::new(17), Owner::new(1)),
                    (Owner::new(18), Owner::new(2)),
                ])
                .unwrap();
            let data = fs::read(dir.0.join("state.wal")).unwrap();
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let blocked = Owner {
                id: 17,
                block: Some(Mutex::new((entered_tx, release_rx))),
            };
            std::thread::scope(|s| {
                let store_ref = &store;
                let writer = s.spawn(move || {
                    FAULT.set(fault);
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if op == "put" {
                            store_ref.replace_many_owned(vec![(Owner::new(18), blocked)])
                        } else {
                            store_ref
                                .remove_many_owned(vec![Owner::new(18), blocked])
                                .map(|_| ())
                        }
                    }));
                    if fault == "panic" {
                        assert!(result.is_err());
                    } else {
                        assert!(result.unwrap().is_err());
                    }
                });
                entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                let (tx, rx) = mpsc::channel();
                s.spawn(move || {
                    let value = store_ref
                        .read_many_dyn(&[&Owner::new(17), &Owner::new(18)], |v| {
                            [v[0].map(|v| v.id), v[1].map(|v| v.id)]
                        })
                        .unwrap();
                    tx.send(value).unwrap();
                });
                let probe = rx.recv_timeout(Duration::from_secs(4));
                release_tx.send(()).unwrap();
                writer.join().unwrap();
                assert_eq!(
                    probe.expect("staged owner dropped under shard lock"),
                    [Some(1), Some(2)]
                );
            });
            assert_eq!(fs::read(dir.0.join("state.wal")).unwrap(), data);
        }
    }
}
