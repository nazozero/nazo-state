//! Shared parent/candidate oracles. Fixture rows were emitted by a real full
//! Search seed; their origin and raw-observation hash accompany the byte image.
use super::{Native, NativeBackend, WriteIntent};
#[cfg(feature = "persistence")]
use crate::SnapshotEntry;
use crate::{ByteEdit, BytePatch, ByteStore, Change};
#[cfg(feature = "persistence")]
use std::path::PathBuf;
use std::{
    io,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) const SEARCH: &[u8] = b"\xffFT";
pub(crate) const DOCUMENT: &[u8] = b"d:changed";
pub(crate) const WAIT: Duration = Duration::from_secs(20);

pub(crate) fn rows() -> Vec<(Vec<u8>, Vec<u8>)> {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("reduced_search_fixture.json")).unwrap();
    serde_json::from_value(fixture["rows"].clone()).unwrap()
}
pub(crate) fn catalog() -> Vec<u8> {
    rows().into_iter().find(|(key, _)| key == SEARCH).unwrap().1
}
pub(crate) fn document() -> Vec<u8> {
    rows()
        .into_iter()
        .find(|(key, _)| key == DOCUMENT)
        .unwrap()
        .1
}
#[cfg(feature = "persistence")]
pub(crate) fn image(with_catalog: bool) -> Vec<SnapshotEntry> {
    let mut entries = rows()
        .into_iter()
        .filter(|(key, _)| with_catalog || key == DOCUMENT)
        .map(|(key, value)| SnapshotEntry {
            no_evict: key == DOCUMENT,
            expires_at: (key == DOCUMENT).then(|| Instant::now() + Duration::from_secs(600)),
            key,
            value,
        })
        .collect::<Vec<_>>();
    entries.push(SnapshotEntry {
        key: b"ordinary".to_vec(),
        value: b"original".to_vec(),
        expires_at: None,
        no_evict: false,
    });
    entries
}
#[cfg(feature = "persistence")]
pub(crate) struct Directory(pub(crate) PathBuf);
#[cfg(feature = "persistence")]
impl Directory {
    pub(crate) fn new(name: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "nazo-reduced-search-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
#[cfg(feature = "persistence")]
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn unsupported<T: std::fmt::Debug>(result: io::Result<T>) {
    let error = match result {
        Ok(value) => panic!("reduced Search admission accepted protected mutation: {value:?}"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}
fn seed(store: &ByteStore) {
    for (key, value) in rows() {
        store.set(&key, &value);
    }
}

#[test]
fn reduced_search_admission_keeps_unrelated_keys_noops_and_metadata() -> io::Result<()> {
    for shards in [1, 8] {
        let store = ByteStore::new(shards);
        seed(&store);
        let db = Native::new(&store);
        assert_eq!(db.set_no_evict(DOCUMENT, true)?, Some(true));
        assert!(!db.set_nx(DOCUMENT, b"unused")?);
        assert_eq!(store.native_update(DOCUMENT, |_| (Change::Keep, 71))?, 71);
        unsupported(db.hset(DOCUMENT, b"a", b"newtoken"));
        unsupported(db.hset(b"d:new", b"a", b"newtoken"));
        unsupported(db.set(DOCUMENT, b"replacement"));
        assert_eq!(
            db.hget(DOCUMENT, b"a")?.as_deref(),
            Some(b"oldtoken".as_slice())
        );
        assert_eq!(db.hset(b"free:hash", b"a", b"newtoken")?, 1);
        db.set(b"d:plain", b"plain")?;
        db.set(b"d:plain", b"next")?;
        assert!(store.native_expire(DOCUMENT, Some(Instant::now() + Duration::from_secs(600)))?);
        assert_eq!(db.set_no_evict(DOCUMENT, false)?, Some(true));
        assert_eq!(db.no_evict(DOCUMENT)?, Some(false));
        assert_eq!(store.get_owned(SEARCH).unwrap(), catalog());
    }
    Ok(())
}

#[test]
fn reduced_search_admission_atomic_batches_encoded_puts_and_patches() -> io::Result<()> {
    let store = ByteStore::new(8);
    seed(&store);
    let db = Native::new(&store);
    db.set(b"free", b"before")?;
    unsupported(store.native_transaction(&[b"free", DOCUMENT], |_| {
        Ok((
            vec![Change::set(b"after".to_vec()).into(), Change::Delete.into()],
            (),
        ))
    }));
    assert_eq!(db.get(b"free")?.as_deref(), Some(b"before".as_slice()));
    unsupported(store.native_put_many(&[(b"free", b"after"), (DOCUMENT, b"other")]));
    assert_eq!(db.get(b"free")?.as_deref(), Some(b"before".as_slice()));
    unsupported(store.native_put(b"d:import", &document()));
    store.native_put(b"free:import", &document())?;
    let mut patch = BytePatch::new(document().len());
    patch.replace(document().len() - 8, b"newtoken")?;
    unsupported(store.native_byte_edit(DOCUMENT, WriteIntent::All, |_| {
        Ok((ByteEdit::Patch(patch), ()))
    }));
    // A fixed-length edit must classify the resulting tag as well as the old one.
    store.set(b"d:retyped", b"zzxx");
    let mut patch = BytePatch::new(4);
    patch.replace(0, &[0xff, b'h'])?;
    unsupported(store.native_byte_edit(b"d:retyped", WriteIntent::All, |_| {
        Ok((ByteEdit::Patch(patch), ()))
    }));
    assert_eq!(
        store.get_owned(b"d:retyped").as_deref(),
        Some(b"zzxx".as_slice())
    );
    Ok(())
}

#[test]
fn reduced_search_admission_filter_bytes_remain_opaque_and_routing_stays_strict() -> io::Result<()>
{
    for filter in [b"@a == 'oldtoken'".as_slice(), b"@a == (".as_slice()] {
        let store = ByteStore::new(4);
        let mut encoded: serde_json::Value = serde_json::from_slice(&catalog()).unwrap();
        encoded[0][0][1]["options"]["filter"] = serde_json::to_value(filter).unwrap();
        let raw = serde_json::to_vec(&encoded).unwrap();
        store.set(SEARCH, &raw);
        store.set(DOCUMENT, &document());
        let db = Native::new(&store);
        unsupported(db.hset(DOCUMENT, b"a", b"newtoken"));
        assert_eq!(db.hset(b"free:hash", b"a", b"newtoken")?, 1);
        assert_eq!(store.get_owned(SEARCH).as_deref(), Some(raw.as_slice()));
    }
    let store = ByteStore::new(4);
    let mut encoded: serde_json::Value = serde_json::from_slice(&catalog()).unwrap();
    encoded[0][0][1]["fields"][0]["options"]["weight"] = serde_json::json!("not a number");
    let raw = serde_json::to_vec(&encoded).unwrap();
    store.set(SEARCH, &raw);
    assert_eq!(
        Native::new(&store)
            .hset(b"free:hash", b"a", b"value")
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(store.get_owned(SEARCH).as_deref(), Some(raw.as_slice()));
    store.set(b"raw", b"opaque writes remain available");
    store.delete(SEARCH)?;
    Native::new(&store).hset(b"free:hash", b"a", b"value")?;
    Ok(())
}

#[test]
fn reduced_search_admission_moved_and_orphan_bindings_survive_catalog_drop() -> io::Result<()> {
    let store = ByteStore::new(8);
    let mut fixture = rows();
    let (posting_key, posting) = fixture
        .iter_mut()
        .find(|(key, _)| key.starts_with(b"\xffFD"))
        .unwrap();
    let posting_key = posting_key.clone();
    // Exact FO2 framing from the fixture: replace only the physical attachment.
    let index_len = u32::from_le_bytes(posting[3..7].try_into().unwrap()) as usize;
    let source_len = u32::from_le_bytes(posting[7..11].try_into().unwrap()) as usize;
    let offset = 27 + index_len;
    assert_eq!(&posting[offset..offset + source_len], DOCUMENT);
    assert_eq!(b"outside:x".len(), source_len);
    posting[offset..offset + source_len].copy_from_slice(b"outside:x");
    for (key, value) in fixture {
        store.set(&key, &value);
    }
    store.set(b"outside:x", &document());
    unsupported(Native::new(&store).hset(b"outside:x", b"a", b"newtoken"));
    store.delete(SEARCH)?;
    unsupported(Native::new(&store).hset(b"outside:x", b"a", b"newtoken"));
    Native::new(&store).hset(b"free", b"a", b"newtoken")?;
    store.delete(&posting_key)?;
    assert_eq!(
        Native::new(&store).hset(b"outside:x", b"a", b"newtoken")?,
        0
    );
    Ok(())
}

#[test]
fn reduced_search_admission_raw_metadata_update_patch_and_exchange_invalidate() -> io::Result<()> {
    for mode in 0..5 {
        let store = ByteStore::new(4);
        let db = Native::new(&store);
        db.hset(b"warm", b"a", b"value")?;
        let raw = catalog();
        match mode {
            0 => {
                store.set(SEARCH, &raw);
            }
            1 => {
                store.insert_bytes(SEARCH, raw.clone());
            }
            2 => {
                store.update(SEARCH, |_| (Change::set(raw.clone()), ()))?;
            }
            3 => {
                store.set(SEARCH, &vec![b' '; raw.len()]);
                store.edit_bytes(SEARCH, |_| {
                    let mut patch = BytePatch::new(raw.len());
                    patch.replace(0, &raw)?;
                    Ok((ByteEdit::Patch(patch), ()))
                })?;
            }
            _ => {
                store.replace_many_slice(&[(b"raw", b"plain"), (SEARCH, &raw)])?;
            }
        }
        unsupported(db.hset(b"d:new", b"a", b"value"));
        db.hset(b"free", b"a", b"value")?;
        assert_eq!(store.get_owned(SEARCH).as_deref(), Some(raw.as_slice()));
    }
    Ok(())
}

#[test]
fn reduced_search_admission_catalog_publication_orders_against_final_source_guard() -> io::Result<()>
{
    // Source already held: a disjoint opaque catalog import overlaps it, so
    // the source mutation may linearize before that import. Later writes refuse.
    let store = ByteStore::new(8);
    let target = (0..1000)
        .map(|n| format!("d:{n}").into_bytes())
        .find(|key| store.write_route(key).1 != store.write_route(SEARCH).1)
        .unwrap();
    Native::new(&store).hset(&target, b"a", b"oldtoken")?;
    thread::scope(|scope| {
        let (entered, wait) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let shared = &store;
        let key = &target;
        let writer = scope.spawn(move || {
            shared.native_indexed_update(key, WriteIntent::All, |row| {
                entered.send(()).unwrap();
                go.recv_timeout(WAIT).unwrap();
                (Change::set(row.unwrap().value.to_vec()), ())
            })
        });
        wait.recv_timeout(WAIT).unwrap();
        store.set(SEARCH, &catalog());
        resume.send(()).unwrap();
        writer.join().unwrap().unwrap();
    });
    unsupported(Native::new(&store).hset(&target, b"a", b"newtoken"));
    // Catalog published while a writer still awaits its source guard.
    let store = ByteStore::new(8);
    let target = (0..1000)
        .map(|n| format!("d:{n}").into_bytes())
        .find(|key| store.write_route(key).1 != store.write_route(SEARCH).1)
        .unwrap();
    Native::new(&store).hset(&target, b"a", b"oldtoken")?;
    thread::scope(|scope| {
        let (locked, held) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let shared = &store;
        let key = &target;
        let holder = scope.spawn(move || {
            shared.update(key, |_| {
                locked.send(()).unwrap();
                go.recv_timeout(WAIT).unwrap();
                (Change::Keep, ())
            })
        });
        held.recv_timeout(WAIT).unwrap();
        let (started, wait) = mpsc::channel();
        let writer = scope.spawn(move || {
            started.send(()).unwrap();
            Native::new(shared).hset(key, b"a", b"newtoken")
        });
        wait.recv_timeout(WAIT).unwrap();
        store.set(SEARCH, &catalog());
        resume.send(()).unwrap();
        holder.join().unwrap().unwrap();
        unsupported(writer.join().unwrap());
    });
    Ok(())
}

#[test]
fn reduced_search_admission_same_shard_import_and_catalog_drop_ordering() -> io::Result<()> {
    // A raw catalog publisher cannot pass a source callback owning that shard.
    let store = ByteStore::new(1);
    Native::new(&store).hset(DOCUMENT, b"a", b"oldtoken")?;
    thread::scope(|scope| {
        let (entered, wait) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let shared = &store;
        let writer = scope.spawn(move || {
            shared.native_update(DOCUMENT, |row| {
                entered.send(()).unwrap();
                go.recv_timeout(WAIT).unwrap();
                (Change::set(row.unwrap().value.to_vec()), ())
            })
        });
        wait.recv_timeout(WAIT).unwrap();
        let (started, wait) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let importer = scope.spawn(move || {
            started.send(()).unwrap();
            shared.set(SEARCH, &catalog());
            done.send(()).unwrap();
        });
        wait.recv_timeout(WAIT).unwrap();
        assert!(matches!(
            finished.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        resume.send(()).unwrap();
        writer.join().unwrap().unwrap();
        importer.join().unwrap();
        finished.recv_timeout(WAIT).unwrap();
    });
    unsupported(Native::new(&store).hset(DOCUMENT, b"a", b"newtoken"));

    // Conversely, publication under the common shard precedes a waiting source.
    let store = ByteStore::new(1);
    Native::new(&store).hset(DOCUMENT, b"a", b"oldtoken")?;
    thread::scope(|scope| {
        let (entered, wait) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let shared = &store;
        let importer = scope.spawn(move || {
            shared.update(SEARCH, |_| {
                entered.send(()).unwrap();
                go.recv_timeout(WAIT).unwrap();
                (Change::set(catalog()), ())
            })
        });
        wait.recv_timeout(WAIT).unwrap();
        let (started, wait) = mpsc::channel();
        let writer = scope.spawn(move || {
            started.send(()).unwrap();
            Native::new(shared).hset(DOCUMENT, b"a", b"newtoken")
        });
        wait.recv_timeout(WAIT).unwrap();
        resume.send(()).unwrap();
        importer.join().unwrap().unwrap();
        unsupported(writer.join().unwrap());
    });

    // A source admitted against a present catalog stays protected while a
    // disjoint raw catalog deletion overlaps its callback. The next operation
    // can use the catalog-free state; this fixture deliberately has no bindings.
    let store = ByteStore::new(8);
    let target = (0..1000)
        .map(|n| format!("d:drop-{n}").into_bytes())
        .find(|key| store.write_route(key).1 != store.write_route(SEARCH).1)
        .unwrap();
    store.set(&target, &document());
    store.set(SEARCH, &catalog());
    Native::new(&store).hset(b"free", b"a", b"value")?;
    thread::scope(|scope| {
        let (entered, wait) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let shared = &store;
        let key = &target;
        let writer = scope.spawn(move || {
            shared.native_update(key, |row| {
                entered.send(()).unwrap();
                go.recv_timeout(WAIT).unwrap();
                (Change::set(row.unwrap().value.to_vec()), ())
            })
        });
        wait.recv_timeout(WAIT).unwrap();
        store.delete(SEARCH).unwrap();
        resume.send(()).unwrap();
        unsupported(writer.join().unwrap());
    });
    assert_eq!(Native::new(&store).hset(&target, b"a", b"newtoken")?, 0);
    Ok(())
}

#[test]
fn reduced_search_admission_expired_keep_and_lookup_preserve_their_existing_contracts()
-> io::Result<()> {
    fn expired(store: &ByteStore) -> io::Result<()> {
        store.set(SEARCH, &catalog());
        store.update(DOCUMENT, |_| {
            (
                Change::Put {
                    value: document(),
                    expires_at: Some(Instant::now() - Duration::from_secs(1)),
                },
                (),
            )
        })
    }
    for operation in 0..3 {
        let store = ByteStore::new(4);
        expired(&store)?;
        let calls = AtomicUsize::new(0);
        let result = match operation {
            0 => store.native_update(DOCUMENT, |row| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert!(row.is_none());
                (Change::Keep, 71)
            })?,
            1 => store.native_transaction(&[DOCUMENT], |rows| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert!(rows[0].is_none());
                Ok((vec![Change::Keep.into()], 71))
            })?,
            _ => store.native_byte_edit(DOCUMENT, WriteIntent::All, |row| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert!(row.is_none());
                Ok((ByteEdit::Value(Change::Keep), 71))
            })?,
        };
        assert_eq!(result, 71);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        store.transaction_replay_scope_with_publish(
            |read| {
                assert!(read.entry(DOCUMENT).is_none());
                Ok((Vec::new(), ()))
            },
            || {},
        )?;
    }
    let store = ByteStore::new(4);
    expired(&store)?;
    let calls = AtomicUsize::new(0);
    store.native_transaction_lookup(&[DOCUMENT], |rows, is_expired| {
        calls.fetch_add(1, Ordering::Relaxed);
        assert!(rows[0].is_none());
        assert!(is_expired(0));
        Ok((vec![Change::Keep.into()], ()))
    })?;
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    store.transaction_replay_scope_with_publish(
        |read| {
            assert_eq!(read.entry(DOCUMENT).unwrap().value, document());
            Ok((Vec::new(), ()))
        },
        || {},
    )?;
    Ok(())
}

#[test]
fn reduced_search_admission_raw_replay_and_logical_database_first_mutations() -> io::Result<()> {
    let store = ByteStore::new(4);
    Native::new(&store).set(b"warm", b"plain")?;
    store.transaction_replay_scope_with_publish(
        |_| {
            Ok((
                rows()
                    .into_iter()
                    .map(|(key, value)| (key, Change::set(value).into()))
                    .collect(),
                (),
            ))
        },
        || {},
    )?;
    unsupported(Native::new(&store).hset(DOCUMENT, b"a", b"newtoken"));
    let logical = crate::Keyspace::select(&store, 7);
    unsupported(logical.hset(b"d:new", b"a", b"newtoken"));
    assert_eq!(logical.hset(b"free", b"a", b"newtoken")?, 1);
    let escaped = crate::Keyspace::select(&store, 0);
    escaped.set(SEARCH, b"an ordinary escaped user key")?;
    assert_eq!(store.get_owned(SEARCH).unwrap(), catalog());
    Ok(())
}

#[test]
fn reduced_search_admission_expiry_preserves_source_operations_and_protects_metadata()
-> io::Result<()> {
    let store = ByteStore::new(4);
    seed(&store);
    let future = Some(Instant::now() + Duration::from_secs(600));
    unsupported(store.native_expire(SEARCH, future));
    unsupported(store.native_expire_if(SEARCH, future, |_| Ok(true)));
    assert!(!store.native_expire_if(SEARCH, future, |_| Ok(false))?);
    assert!(!store.native_expire(SEARCH, None)?);
    assert!(store.native_expire_if(SEARCH, None, |_| Ok(true))?);
    assert_eq!(store.get_owned(SEARCH).unwrap(), catalog());
    assert!(store.native_expire(DOCUMENT, future)?);
    assert!(store.native_expire_if(DOCUMENT, Some(Instant::now()), |_| Ok(true))?);
    assert_eq!(Native::new(&store).hget(DOCUMENT, b"a")?, None);
    unsupported(Native::new(&store).hset(DOCUMENT, b"a", b"newtoken"));
    // The raw metadata contract remains opaque, including its deadline.
    assert!(store.expire(SEARCH, future)?);
    assert!(store.expire(SEARCH, None)?);
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn reduced_search_admission_publish_first_expired_callback_errors_write_nothing() -> io::Result<()>
{
    fn check<const SYNC: bool>(byte_edit: bool) -> io::Result<()> {
        let directory = Directory::new("published-expired-error");
        let store = crate::PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 4)?;
        store.ordered_batch(&[SEARCH, DOCUMENT], |batch| {
            batch.set(0, Change::set(catalog()))?;
            batch.set(
                1,
                Change::Put {
                    value: document(),
                    expires_at: Some(Instant::now() - Duration::from_secs(1)),
                },
            )?;
            batch.finish_command()
        })?;
        let before = std::fs::read(directory.0.join("state.wal"))?;
        let calls = AtomicUsize::new(0);
        let error = if byte_edit {
            store.native_byte_edit::<()>(DOCUMENT, WriteIntent::All, |row| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert!(row.is_none());
                Err(io::ErrorKind::InvalidInput.into())
            })
        } else {
            store.native_transaction::<()>(&[DOCUMENT], |rows| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert!(rows[0].is_none());
                Err(io::ErrorKind::InvalidInput.into())
            })
        }
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(std::fs::read(directory.0.join("state.wal"))?, before);
        // No error-path publication may erase the observed physical expiry.
        store.ordered_batch(&[DOCUMENT], |batch| {
            let (row, expired) = batch.observed_entry(0);
            assert!(row.is_none());
            assert!(expired);
            batch.finish_command()
        })?;
        assert_eq!(std::fs::read(directory.0.join("state.wal"))?, before);
        Native::new(&store).set(b"free", b"still writable")?;
        Ok(())
    }
    for byte_edit in [false, true] {
        check::<false>(byte_edit)?;
        check::<true>(byte_edit)?;
    }
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn reduced_search_admission_snapshot_replacement_and_clear_are_atomic() -> io::Result<()> {
    let store = ByteStore::new(4);
    let db = Native::new(&store);
    db.set(b"warm", b"value")?;
    store.replace_snapshot(image(true))?;
    unsupported(db.hset(DOCUMENT, b"a", b"newtoken"));
    assert_eq!(db.no_evict(DOCUMENT)?, Some(true));
    assert!(store.ttl(DOCUMENT).flatten().is_some());
    store.replace_snapshot(image(false))?;
    assert_eq!(db.hset(DOCUMENT, b"a", b"newtoken")?, 0);
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn reduced_search_admission_write_sync_reopen_checkpoint_and_raw_contract() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new(if SYNC { "sync" } else { "write" });
        {
            let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
            store.replace_snapshot(image(true))?;
            let before = std::fs::read(directory.0.join("state.wal"))?;
            unsupported(Native::new(&store).hset(DOCUMENT, b"a", b"newtoken"));
            let future = Some(Instant::now() + Duration::from_secs(600));
            unsupported(store.native_expire(SEARCH, future));
            unsupported(store.native_expire_if(SEARCH, future, |_| Ok(true)));
            assert!(!store.native_expire_if(SEARCH, future, |_| Ok(false))?);
            assert_eq!(std::fs::read(directory.0.join("state.wal"))?, before);
            assert_eq!(
                Native::new(&store).hset(b"free:hash", b"a", b"newtoken")?,
                1
            );
            store.checkpoint()?;
        }
        {
            let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
            unsupported(Native::new(&store).set(DOCUMENT, b"new"));
            assert_eq!(
                Native::new(&store).hget(DOCUMENT, b"a")?.as_deref(),
                Some(b"oldtoken".as_slice())
            );
            assert_eq!(Native::new(&store).no_evict(DOCUMENT)?, Some(true));
            assert!(store.ttl(DOCUMENT)?.flatten().is_some());
            // Deliberately opaque caller data remains writable through raw APIs.
            store.put(DOCUMENT, b"raw replacement", None)?;
        }
        let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
        assert_eq!(
            store.read(DOCUMENT, |v| v.map(<[u8]>::to_vec))?.as_deref(),
            Some(b"raw replacement".as_slice())
        );
        Ok(())
    }
    check::<false>()?;
    check::<true>()
}

#[cfg(feature = "persistence")]
#[test]
fn reduced_search_admission_publish_first_refuses_before_publication() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new(if SYNC {
            "published-sync"
        } else {
            "published-write"
        });
        // PFS accepts only an ordinary WAL. Establish that family through its
        // public opener before the generic Sync opener can select extents.
        drop(crate::PublishFirstStore::<SYNC>::open_with_shards(
            &directory.0,
            4,
        )?);
        {
            let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
            store.replace_snapshot(image(true))?;
        }
        {
            let store = crate::PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 4)?;
            unsupported(Native::new(&store).hset(DOCUMENT, b"a", b"newtoken"));
            let future = Some(Instant::now() + Duration::from_secs(600));
            unsupported(store.native_expire(SEARCH, future));
            unsupported(store.native_expire_if(SEARCH, future, |_| Ok(true)));
            assert!(!store.native_expire_if(SEARCH, future, |_| Ok(false))?);
            unsupported(
                store.native_put_many(&[(b"free", b"partial"), (DOCUMENT, b"replacement")]),
            );
            assert_eq!(Native::new(&store).get(b"free")?, None);
            Native::new(&store).set(b"free", b"accepted")?;
        }
        let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
        assert_eq!(
            Native::new(&store).hget(DOCUMENT, b"a")?.as_deref(),
            Some(b"oldtoken".as_slice())
        );
        assert_eq!(
            Native::new(&store).get(b"free")?.as_deref(),
            Some(b"accepted".as_slice())
        );
        Ok(())
    }
    check::<false>()?;
    check::<true>()
}
