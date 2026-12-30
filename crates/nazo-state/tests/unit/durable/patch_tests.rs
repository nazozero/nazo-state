use super::*;
use crate::{AccessMetadata, BytePatch, TransactionEdit};

fn patch(length: usize, offset: usize, bytes: &[u8]) -> BytePatch {
    let mut patch = BytePatch::new(length);
    patch.replace(offset, bytes).unwrap();
    patch
}
fn edit(patch: BytePatch) -> TransactionEdit {
    TransactionEdit::Patch {
        patch,
        access: AccessMetadata::Preserve,
    }
}

#[test]
fn atomic_patches_recover_together_at_every_torn_frame_boundary() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let root =
            std::env::temp_dir().join(format!("nazo-atomic-patches-{SYNC}-{}", std::process::id()));
        let dir = root.join("source");
        drop(WriteStore::open_with_shards(&dir, 2)?);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        let original = vec![0x35; 96 * 1024];
        for key in [b"a", b"b"] {
            store.put(key, &original, None)?;
        }
        store.transaction_edits(&[b"a"], |_| {
            Ok((
                vec![TransactionEdit::Metadata {
                    expires_at: None,
                    no_evict: true,
                }],
                (),
            ))
        })?;
        let before = std::fs::read(dir.join("state.wal"))?;
        let pointer = store.read(b"a", |value| value.unwrap().as_ptr() as usize)?;
        let mut first = patch(original.len(), 17, b"ABCD");
        assert!(first.append(&patch(original.len(), 19, b"xyz"), original.len())?);
        let second = patch(original.len(), original.len() - 2, b"OK");
        let published = std::cell::Cell::new(false);
        store.transaction_edits_with_publish(
            &[b"a", b"b", b"new"],
            |_| {
                Ok((
                    vec![
                        edit(first),
                        edit(second),
                        Change::set(b"created".to_vec()).into(),
                    ],
                    (),
                ))
            },
            || {
                assert!(
                    std::fs::metadata(dir.join("state.wal")).unwrap().len() > before.len() as u64
                );
                published.set(true);
            },
        )?;
        assert!(published.get());
        assert_eq!(
            store.read(b"a", |value| value.unwrap().as_ptr() as usize)?,
            pointer
        );
        let mut a = original.clone();
        a[17..22].copy_from_slice(b"ABxyz");
        let mut b = original.clone();
        b[original.len() - 2..].copy_from_slice(b"OK");
        let committed = std::fs::read(dir.join("state.wal"))?;
        assert!(committed.len() - before.len() < 512);
        store.read_entry(b"a", |row| {
            let row = row.unwrap();
            assert!(row.no_evict);
            assert_eq!(row.value, a);
        })?;
        drop(store);
        let recovery = root.join("recovery");
        std::fs::create_dir_all(&recovery)?;
        for end in before.len()..=committed.len() {
            std::fs::write(recovery.join("state.wal"), &committed[..end])?;
            let store = WriteStore::open_with_shards(&recovery, 2)?;
            let complete = end == committed.len();
            store.read(b"a", |row| {
                assert_eq!(row, Some(if complete { &a[..] } else { &original[..] }))
            })?;
            store.read(b"b", |row| {
                assert_eq!(row, Some(if complete { &b[..] } else { &original[..] }))
            })?;
            store.read(b"new", |row| {
                assert_eq!(row, complete.then_some(&b"created"[..]))
            })?;
            store.read_entry(b"a", |row| assert!(row.unwrap().no_evict))?;
        }
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        store.checkpoint()?;
        store.transaction_scope_with_publish(
            |read| {
                Ok((
                    vec![(
                        b"a".to_vec(),
                        edit(patch(read.entry(b"a").unwrap().value.len(), 1, b"suffix")),
                    )],
                    (),
                ))
            },
            || {},
        )?;
        a[1..7].copy_from_slice(b"suffix");
        drop(store);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        store.read_entry(b"a", |row| {
            let row = row.unwrap();
            assert_eq!(row.value, a);
            assert!(row.no_evict);
        })?;
        drop(store);
        std::fs::remove_dir_all(root)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn invalid_or_rejected_patch_sets_never_publish_any_row() {
    fn check<const SYNC: bool>(fail_wal: bool, scoped: bool) {
        let dir = std::env::temp_dir().join(format!(
            "nazo-patch-reject-{SYNC}-{fail_wal}-{scoped}-{}",
            std::process::id()
        ));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        if fail_wal {
            journal.fail_writes();
        }
        let store = tests::store_with_journal::<SYNC>(journal, 2);
        for key in [b"a", b"b"] {
            store.inner.set(key, b"original");
        }
        let before = std::fs::read(dir.join("state.wal")).unwrap();
        let first = edit(patch(8, 0, b"changed!"));
        let second = edit(patch(if fail_wal { 8 } else { 7 }, 0, b"other"));
        let result = if scoped {
            store.transaction_scope_with_publish(
                |_| Ok((vec![(b"a".to_vec(), first), (b"b".to_vec(), second)], ())),
                || panic!("rejected scope published"),
            )
        } else {
            store.transaction_edits_with_publish(
                &[b"a", b"b"],
                |_| Ok((vec![first, second], ())),
                || panic!("rejected transaction published"),
            )
        };
        assert!(result.is_err());
        for key in [b"a", b"b"] {
            assert_eq!(
                store.inner.get_owned(key).as_deref(),
                Some(&b"original"[..])
            );
        }
        assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), before);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
    for fail in [false, true] {
        for scoped in [false, true] {
            check::<false>(fail, scoped);
            check::<true>(fail, scoped);
        }
    }
}

#[test]
fn multi_span_edits_bound_repeated_keys_and_preserve_metadata() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("nazo-patch-spans-{SYNC}-{}", std::process::id()));
        for (key_len, value_len) in [(4, 1024), (4096, 4096)] {
            let key = vec![b'k'; key_len];
            let mut expected = vec![b'v'; value_len];
            let store = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
            store.put(&key, &expected, None)?;
            store.transaction_edits(&[&key], |_| {
                Ok((
                    vec![TransactionEdit::Metadata {
                        expires_at: None,
                        no_evict: true,
                    }],
                    (),
                ))
            })?;
            let wal = dir.join("state.wal");
            for ordered in [false, true] {
                let mut redo = BytePatch::new(value_len);
                for i in 0..64 {
                    let at = i * 11 + usize::from(ordered);
                    expected[at] = b'x';
                    redo.replace(at, b"x")?;
                }
                let before = std::fs::metadata(&wal)?.len();
                let change = crate::ByteEdit::Patch(redo);
                if ordered {
                    store.ordered_batch(&[&key], |batch| {
                        batch.edit_bytes(0, change)?;
                        batch.finish_command()
                    })?;
                } else {
                    store.edit_bytes(&key, |_| Ok((change, ())))?;
                }
                let bytes = std::fs::metadata(&wal)?.len() - before;
                // Short keys still use spans. Long ones must fit a single image.
                let limit = if key_len == 4 { 1024 } else { 8300 };
                assert!(
                    bytes < limit,
                    "ordered={ordered}, key_len={key_len}, WAL bytes={bytes}"
                );
            }
            drop(store);
            let reopened = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
            reopened.read_entry(&key, |row| {
                let row = row.unwrap();
                assert_eq!(row.value, expected);
                assert!(row.no_evict);
            })?;
        }
        std::fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn patch_redo_bounds_repeated_large_keys_and_relative_deadlines() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-patch-fallback-{}", std::process::id()));
    let store = WriteStore::open_at(
        &dir,
        2,
        SystemTime::now(),
        Instant::now(),
        #[cfg(feature = "fixed-clock")]
        None,
    )?;
    let key = vec![b'k'; 4096];
    let body = vec![b'v'; 4096];
    let deadline = Instant::now() + Duration::from_secs(3600);
    store.put(&key, &body, None)?;
    store.put(b"timed", &body, Some(deadline))?;
    let mut redo = patch(body.len(), 10, b"A");
    assert!(redo.append(&patch(body.len(), 20, b"B"), body.len())?);
    assert!(redo.append(&patch(body.len(), 30, b"C"), body.len())?);
    let before = std::fs::metadata(dir.join("state.wal"))?.len();
    store.transaction_edits(&[&key, b"timed"], |_| {
        Ok((vec![edit(redo), edit(patch(body.len(), 0, b"T"))], ()))
    })?;
    let bytes = std::fs::metadata(dir.join("state.wal"))?.len() - before;
    assert!(
        bytes < 13_000,
        "large key multiplied by each redo span: {bytes}"
    );
    drop(store);
    let store = WriteStore::open_with_shards(&dir, 2)?;
    store.read(&key, |row| {
        let row = row.unwrap();
        assert_eq!((row[10], row[20], row[30]), (b'A', b'B', b'C'));
    })?;
    store.read_entry(b"timed", |row| {
        let row = row.unwrap();
        assert_eq!(row.value[0], b'T');
        assert!(row.expires_at.is_some());
    })?;
    drop(store);
    std::fs::remove_dir_all(dir)
}

#[cfg(feature = "fixed-clock")]
#[test]
fn timed_transaction_patch_replays_at_the_exclusive_deadline() -> io::Result<()> {
    let dir = std::env::temp_dir().join(format!("nazo-timed-patch-{}", std::process::id()));
    let clock = crate::FixedClock::new();
    let wall = SystemTime::now() + Duration::from_secs(3600);
    let deadline = clock.to_instant(wall).unwrap();
    let store = WriteStore::open_with_shards_and_clock(&dir, 2, clock)?;
    let original = vec![0x51; 8192];
    store.put(b"k", &original, Some(deadline))?;
    let before = std::fs::metadata(dir.join("state.wal"))?.len();
    store.transaction_edits(&[b"k"], |_| {
        Ok((vec![edit(patch(original.len(), 7, b"updated"))], ()))
    })?;
    assert!(std::fs::metadata(dir.join("state.wal"))?.len() - before < 128);
    drop(store);
    let tick = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
    for (wall, live) in [(wall - tick, true), (wall, false), (wall + tick, false)] {
        let store = WriteStore::open_at(&dir, 2, wall, deadline + Duration::from_secs(3600), None)?;
        store.read(b"k", |row| {
            assert_eq!(row.is_some(), live);
            if let Some(row) = row {
                assert_eq!(&row[7..14], b"updated");
            }
        })?;
    }
    std::fs::remove_dir_all(dir)
}

#[test]
fn empty_patch_does_not_displace_a_timed_patch_image() -> io::Result<()> {
    fn check<const SYNC: bool>(empty_first: bool) -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "nazo-empty-patch-{SYNC}-{empty_first}-{}",
            std::process::id()
        ));
        let store = PersistentStore::<SYNC>::open_at(
            &dir,
            2,
            SystemTime::now(),
            Instant::now(),
            #[cfg(feature = "fixed-clock")]
            None,
        )?;
        let deadline = Instant::now() + Duration::from_secs(3600);
        let body = vec![b'A'; 4096];
        let keys = [b"one".as_slice(), b"two"];
        for key in keys {
            store.put(key, &body, Some(deadline))?;
        }
        let mut edits = vec![
            edit(BytePatch::new(body.len())),
            edit(patch(body.len(), 0, b"Z")),
        ];
        if !empty_first {
            edits.reverse();
        }
        let before = std::fs::metadata(dir.join("state.wal"))?.len();
        store.transaction_edits(&keys, |_| Ok((edits, ())))?;
        let written = std::fs::metadata(dir.join("state.wal"))?.len() - before;
        assert!(
            (4096..8192).contains(&written),
            "expected one complete image, got {written} bytes"
        );
        drop(store);
        let store = PersistentStore::<SYNC>::open_with_shards(&dir, 2)?;
        for (i, key) in keys.into_iter().enumerate() {
            store.read_entry(key, |row| {
                let row = row.unwrap();
                assert_eq!(
                    row.value[0],
                    if i == usize::from(empty_first) {
                        b'Z'
                    } else {
                        b'A'
                    }
                );
                assert_eq!(row.value[1..], body[1..]);
                assert!(row.expires_at.is_some_and(|at| at > Instant::now()));
            })?;
        }
        drop(store);
        std::fs::remove_dir_all(dir)
    }
    for first in [false, true] {
        check::<false>(first)?;
        check::<true>(first)?;
    }
    Ok(())
}
