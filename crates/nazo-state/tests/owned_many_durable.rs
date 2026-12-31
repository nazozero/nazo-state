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
        no_evict: bool,
    },
    Delete {
        key: Vec<u8>,
    },
}

fn frames(path: &Path) -> Vec<Vec<Operation>> {
    let wal = fs::read(path.join("state.wal")).unwrap();
    assert_eq!(&wal[..8], b"NZSTLOG1");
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
        let (operations, remaining) = postcard::take_from_bytes(payload).unwrap();
        assert!(remaining.is_empty(), "unconsumed WAL payload bytes");
        result.push(operations);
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
                no_evict: false,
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

#[test]
fn ordered_commands_keep_independent_frames_and_recover_every_complete_prefix() {
    use nazo_state::Change;
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0).unwrap();
    store.put(b"seed", b"old", None).unwrap();
    store
        .ordered_batch(&[b"seed", b"other"], |batch| {
            assert_eq!(batch.entry(0).unwrap().value, b"old");
            batch.set(0, Change::set(b"one".to_vec()))?;
            batch.finish_command()?;
            let first = batch.staged_bytes();
            batch.set(0, Change::Keep)?;
            batch.finish_command()?;
            assert_eq!(batch.staged_bytes(), first);
            batch.set(1, Change::set(b"two".to_vec()))?;
            batch.set(0, Change::Delete)?;
            batch.finish_command()?;
            assert!(batch.entry(0).is_none());
            assert_eq!(batch.entry(1).unwrap().value, b"two");
            batch.set(1, Change::set(b"last".to_vec()))?;
            batch.finish_command()
        })
        .unwrap();
    assert_eq!(store.written_prefix().unwrap().sequence(), 4);
    store.sync().unwrap();
    drop(store);
    let data = frames(&dir.0);
    let counts: Vec<_> = data.iter().map(Vec::len).collect();
    assert_eq!(counts, [1, 1, 2, 1]);
    let image = fs::read(dir.0.join("state.wal")).unwrap();
    let mut boundaries = vec![8];
    while *boundaries.last().unwrap() < image.len() {
        let at = *boundaries.last().unwrap();
        let n = u64::from_le_bytes(image[at..at + 8].try_into().unwrap()) as usize;
        boundaries.push(at + 20 + n);
    }
    let expected = [
        (None, None),
        (Some(b"old".as_slice()), None),
        (Some(b"one"), None),
        (None, Some(b"two".as_slice())),
        (None, Some(b"last")),
    ];
    for (i, &end) in boundaries.iter().enumerate() {
        for cut in [end, (end + 9).min(image.len())] {
            fs::write(dir.0.join("state.wal"), &image[..cut]).unwrap();
            let reopened = DurableStore::open_with_shards(&dir.0, 2).unwrap();
            reopened
                .read(b"seed", |v| assert_eq!(v, expected[i].0))
                .unwrap();
            reopened
                .read(b"other", |v| assert_eq!(v, expected[i].1))
                .unwrap();
        }
    }
}

#[test]
fn typed_presence_observes_live_keys_without_encoding_resident_values() -> io::Result<()> {
    use nazo_state::{AccessConfig, AccessMode, MemoryIntrospection, WriteStore};
    use std::sync::Arc;

    let dir = Directory::new();
    let store = Arc::new(WriteStore::open_with_shards(&dir.0, 1)?);
    store.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        ..Default::default()
    })?;
    let typed = store.typed::<[u8], [u8]>();
    assert!(!typed.contains_key(b"missing")?);
    store.put(b"raw", b"bytes", None)?;
    let before = store.key_memory(b"raw")?.unwrap().frequency;
    assert!(typed.contains_key(b"raw")?);
    assert_eq!(store.key_memory(b"raw")?.unwrap().frequency, before + 1);
    store.put(b"raw", b"bytes", Some(Instant::now()))?;
    assert!(!typed.contains_key(b"raw")?);

    #[cfg(feature = "vector")]
    {
        store.track_memory_limit(true);
        nazo_state::native::Native::new(store.as_ref()).vadd(b"v", b"member", &[1., 0.])?;
        let before = store.memory_allocated()?;
        assert!(typed.contains_key(b"v")?);
        assert_eq!(store.memory_allocated()?, before);
        store.read(b"v", |v| assert!(v.is_some()))?;
        assert!(store.memory_allocated()? > before);
    }
    Ok(())
}

#[test]
fn ordered_byte_patches_validate_the_latest_view_before_any_publication() -> io::Result<()> {
    use nazo_state::{ByteEdit, BytePatch, Change, WriteStore};

    fn patch(len: usize, offset: usize, bytes: &[u8]) -> io::Result<ByteEdit> {
        let mut patch = BytePatch::new(len);
        patch.replace(offset, bytes)?;
        Ok(ByteEdit::Patch(patch))
    }

    let dir = Directory::new();
    let store = WriteStore::open(&dir.0)?;
    store.put(b"key", b"old", None)?;
    for bytes in [b"".as_slice(), b"x"] {
        let error = store
            .ordered_batch(&[b"key"], |batch| {
                batch.set(0, Change::set(b"longer".to_vec()))?;
                batch.finish_command()?;
                batch.edit_bytes(0, patch(3, 0, bytes)?)
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(store.written_prefix()?.sequence(), 1);
        store.read(b"key", |v| assert_eq!(v, Some(b"old".as_slice())))?;
    }

    store.ordered_batch(&[b"key"], |batch| {
        batch.edit_bytes(0, patch(3, 0, b"")?)?;
        batch.finish_command()?;
        assert_eq!(batch.staged_bytes(), 0);
        batch.representation(0, b"first".to_vec(), None)?;
        batch.edit_bytes(0, patch(5, 0, b"F")?)?;
        batch.finish_command()?;
        assert_eq!(batch.entry(0).unwrap().value, b"First");
        batch.edit_bytes(0, patch(5, 4, b"T")?)?;
        batch.finish_command()
    })?;
    store.ordered_batch(&[b"key"], |batch| {
        batch.edit_bytes(0, patch(5, 1, b"I")?)?;
        batch.finish_command()
    })?;
    assert_eq!(store.written_prefix()?.sequence(), 4);
    store.sync()?;
    drop(store);
    let reopened = WriteStore::open(&dir.0)?;
    reopened.read(b"key", |v| assert_eq!(v, Some(b"FIrsT".as_slice())))
}

#[test]
fn ordered_callback_errors_panic_and_unfinished_commands_leave_no_trace() {
    use nazo_state::Change;
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0).unwrap();
    let error = store
        .ordered_batch(&[b"x"], |batch| {
            batch.set(0, Change::set(vec![1]))?;
            batch.finish_command()?;
            batch.set(1, Change::Delete)
        })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(
        store
            .ordered_batch(&[b"x"], |batch| batch.set(0, Change::Delete))
            .is_err()
    );
    assert!(
        store
            .ordered_batch(&[b"x", b"x"], |_| -> io::Result<()> {
                panic!("duplicate keys admitted")
            })
            .is_err()
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            store.ordered_batch(&[b"x"], |batch| -> io::Result<()> {
                batch.set(0, Change::set(vec![1]))?;
                batch.finish_command()?;
                panic!("test abort");
            })
        }))
        .is_err()
    );
    assert_eq!(store.written_prefix().unwrap().sequence(), 0);
    assert!(store.read(b"x", |v| v.is_none()).unwrap());
    assert!(frames(&dir.0).is_empty());
}

#[test]
fn ordered_deadline_is_shared_within_a_command_and_renewed_at_next_command() {
    use nazo_state::Change;
    let dir = Directory::new();
    let store = DurableStore::open_with_shards(&dir.0, 2).unwrap();
    store
        .ordered_batch(&[b"a", b"b"], |batch| {
            let expires = Instant::now() + Duration::from_millis(150);
            batch.set(0, Change::until(vec![1], expires))?;
            batch.set(1, Change::until(vec![2], expires))?;
            batch.finish_command()?;
            assert_eq!(batch.entry(0).unwrap().value, &[1]);
            std::thread::sleep(
                expires.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
            );
            assert_eq!(batch.entry(1).unwrap().value, &[2]);
            batch.finish_command()?;
            assert!(batch.entry(0).is_none());
            assert!(batch.entry(1).is_none());
            batch.set(0, Change::set(vec![3]))?;
            batch.finish_command()
        })
        .unwrap();
    drop(store);
    let reopened = DurableStore::open(&dir.0).unwrap();
    reopened
        .read(b"a", |v| assert_eq!(v, Some(&[3][..])))
        .unwrap();
    reopened.read(b"b", |v| assert!(v.is_none())).unwrap();
}

#[test]
fn immediately_due_ordered_expiration_removes_the_resident_value_and_logs_delete() {
    let dir = Directory::new();
    let db = nazo_state::WriteStore::open(&dir.0).unwrap();
    let value = vec![0xa5; 512 * 1024];
    db.put(b"large", &value, None).unwrap();
    assert_eq!(db.resident_len().unwrap(), 1);
    db.ordered_batch(&[b"large"], |batch| {
        assert_eq!(batch.entry(0).unwrap().value, value);
        batch.expire(0, Some(Instant::now()))?;
        batch.finish_command()?;
        assert!(batch.entry(0).is_none());
        Ok(())
    })
    .unwrap();
    assert_eq!(db.resident_len().unwrap(), 0);
    assert_eq!(
        frames(&dir.0).last().unwrap(),
        &[Operation::Delete {
            key: b"large".to_vec()
        }]
    );
    drop(db);
    assert_eq!(
        DurableStore::open(&dir.0).unwrap().resident_len().unwrap(),
        0
    );
}

#[test]
fn mset_logs_one_atomic_frame_with_final_values_and_live_metadata() -> io::Result<()> {
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open_with_shards(&dir.0, 8)?;
    store.ordered_batch(&[b"k"], |batch| {
        batch.put_object(
            0,
            b"old".to_vec(),
            Some(Instant::now() + Duration::from_secs(60)),
            true,
        )?;
        batch.finish_command()
    })?;
    #[cfg(feature = "key-watch")]
    let watch = store.watch_keys(&[b"k"])?;
    let before = frames(&dir.0).len();
    let large = vec![42; 16384];
    let keys: Vec<_> = (0..62u8).map(|n| [n]).collect();
    let mut pairs = vec![(b"k".as_slice(), b"ignored".as_slice())];
    pairs.extend(keys.iter().map(|k| (k.as_slice(), &large[..128])));
    pairs.push((b"k", &large));
    nazo_state::native::Native::new(&store).mset(&pairs)?;
    #[cfg(feature = "key-watch")]
    assert!(!watch[0].unchanged_at(Instant::now()));
    let wal = frames(&dir.0);
    assert_eq!(wal.len(), before + 1);
    let batch = &wal[before];
    assert_eq!(batch.len(), 63);
    assert!(batch.contains(&Operation::Put {
        key: b"k".to_vec(),
        value: large.clone(),
        expires_at: None,
        no_evict: true,
    }));
    let check = |db: &nazo_state::WriteStore| -> io::Result<()> {
        db.ordered_batch(&[b"k"], |b| {
            let entry = b.entry(0).unwrap();
            assert!(entry.no_evict && entry.expires_at.is_none());
            assert_eq!(entry.value, large);
            Ok(())
        })?;
        for key in &keys {
            db.read(key, |v| assert_eq!(v, Some(&large[..128])))?;
        }
        Ok(())
    };
    check(&store)?;
    drop(store);
    check(&nazo_state::WriteStore::open_with_shards(&dir.0, 8)?)
}
