//! Public Native operations scheduled across an atomic physical replacement.
//! The parent and candidate run these exact oracles. Only the scheduling hooks
//! inspect a private boundary; the mutation, restore and observations are real.
use super::{Native, NativeBackend, admission_test_hook as hook, catalog::SEARCH};
use crate::{
    ByteStore, Change, PersistentStore, PublishFirstStore, SnapshotEntry, TransactionEdit,
};
use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub(crate) const CATALOG: &[u8] = b"opaque index catalog restored at a publication boundary";
pub(crate) const WAIT: Duration = Duration::from_secs(20);

static DIRECTORY: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Directory(pub(crate) PathBuf);

impl Directory {
    pub(crate) fn new(name: &str) -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-opaque-admission-{name}-{}-{}",
            std::process::id(),
            DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn document() -> Vec<u8> {
    let store = ByteStore::new(1);
    Native::new(&store)
        .hset(b"doc", b"field", b"before")
        .unwrap();
    store.get_owned(b"doc").unwrap()
}

pub(crate) fn image(catalog: bool) -> Vec<SnapshotEntry> {
    let mut entries = vec![
        SnapshotEntry {
            key: b"doc".to_vec(),
            value: document(),
            expires_at: Some(Instant::now() + Duration::from_secs(3600)),
            no_evict: true,
        },
        SnapshotEntry {
            key: b"ordinary".to_vec(),
            value: b"original".to_vec(),
            expires_at: None,
            no_evict: false,
        },
    ];
    if catalog {
        entries.push(SnapshotEntry {
            key: SEARCH.to_vec(),
            value: CATALOG.to_vec(),
            expires_at: None,
            no_evict: false,
        });
    }
    entries
}

type Row = Option<(Vec<u8>, Option<Instant>, bool)>;

fn rows(backend: &impl NativeBackend) -> io::Result<Vec<Row>> {
    // Physical read views include the exact deadline and protection bit.
    backend.native_transaction(&[b"doc", b"ordinary", SEARCH], |rows| {
        Ok((
            rows.iter().map(|_| Change::Keep.into()).collect(),
            rows.iter()
                .map(|row| row.map(|row| (row.value.to_vec(), row.expires_at, row.no_evict)))
                .collect(),
        ))
    })
}

fn during<R: Send>(
    point: hook::Point,
    write: impl FnOnce() -> R + Send,
    publish: impl FnOnce(),
) -> R {
    thread::scope(|scope| {
        let (ready_tx, ready_rx) = mpsc::sync_channel(0);
        let (resume_tx, resume_rx) = mpsc::sync_channel(0);
        let writer = scope.spawn(move || {
            hook::with(
                vec![(
                    point,
                    Box::new(move || {
                        ready_tx.send(()).unwrap();
                        resume_rx
                            .recv_timeout(WAIT)
                            .expect("restore did not release writer");
                    }),
                )],
                write,
            )
        });
        ready_rx
            .recv_timeout(WAIT)
            .expect("writer did not reach its admission boundary");
        publish();
        resume_tx.send(()).unwrap();
        writer.join().unwrap()
    })
}

fn transitions(
    backend: &(impl NativeBackend + Sync),
    replace: impl Fn(Vec<SnapshotEntry>) -> io::Result<()>,
) -> io::Result<()> {
    for operation in 0..3 {
        replace(vec![])?;
        assert!(!backend.native_opaque_search_catalog());
        let entries = image(true);
        let expected: Vec<Row> = entries
            .iter()
            .map(|row| Some((row.value.clone(), row.expires_at, row.no_evict)))
            .collect();
        let result = during(
            if operation == 0 {
                hook::Point::BeforePut
            } else {
                hook::Point::BeforeMany
            },
            || match operation {
                0 => Native::new(backend).set(b"doc", b"must not replace restored document"),
                1 => Native::new(backend).mset(&[(b"doc", b"must not replace restored document")]),
                _ => Native::new(backend).mset(&[
                    (b"ordinary", b"first"),
                    (b"doc", b"must not replace restored document"),
                    (b"ordinary", b"last"),
                ]),
            },
            || replace(entries).unwrap(),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(
            rows(backend)?,
            expected,
            "rejected Native write must not publish any row or metadata"
        );
        assert!(backend.native_opaque_search_catalog());

        // The guarded policy still admits unrelated strings and last-value
        // MSET semantics; it does not freeze an entire opaque database.
        let native = Native::new(backend);
        native.set(b"ordinary", b"allowed")?;
        native.mset(&[(b"ordinary", b"first"), (b"ordinary", b"last")])?;
        assert_eq!(
            native.get(b"ordinary")?.as_deref(),
            Some(b"last".as_slice())
        );
        assert_eq!(
            native.hget(b"doc", b"field")?.as_deref(),
            Some(b"before".as_slice())
        );

        // Removal is another real restore publication. An old positive hint
        // must not permanently reject a later, now legal Native replacement.
        during(
            hook::Point::BeforePut,
            || native.set(b"doc", b"allowed after catalog removal"),
            || replace(image(false)).unwrap(),
        )?;
        assert!(!backend.native_opaque_search_catalog());
        assert_eq!(
            native.get(b"doc")?.as_deref(),
            Some(b"allowed after catalog removal".as_slice())
        );
        assert_eq!(native.no_evict(b"doc")?, Some(true));
        assert_eq!(backend.native_ttl(b"doc")?, Some(None));
    }
    replace(image(true))?;
    Ok(())
}

#[test]
fn opaque_admission_memory_snapshot_transition_covers_set_and_atomic_mset() -> io::Result<()> {
    for shards in [1, 8] {
        let store = ByteStore::new(shards);
        transitions(&store, |entries| store.replace_snapshot(entries))?;
        // The physical API remains authoritative, including opaque documents.
        store.set(b"doc", b"raw replacement");
        assert_eq!(
            store.get_owned(b"doc").as_deref(),
            Some(b"raw replacement".as_slice())
        );
    }
    Ok(())
}

fn recovered(backend: &impl NativeBackend) -> io::Result<()> {
    let native = Native::new(backend);
    assert_eq!(
        native.hget(b"doc", b"field")?.as_deref(),
        Some(b"before".as_slice())
    );
    assert_eq!(native.no_evict(b"doc")?, Some(true));
    assert!(backend.native_ttl(b"doc")?.flatten().is_some());
    assert_eq!(
        backend.native_read(SEARCH, |raw| raw.unwrap().to_vec())?,
        CATALOG
    );
    assert_eq!(
        native.set(b"doc", b"still rejected").unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    Ok(())
}

#[test]
fn opaque_admission_wal_snapshot_transition_survives_reopen_and_checkpoint() -> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        for shards in [1, 8] {
            let directory = Directory::new(if SYNC { "sync" } else { "write" });
            {
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, shards)?;
                transitions(&store, |entries| store.replace_snapshot(entries))?;
            }
            {
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, shards)?;
                recovered(&store)?;
                store.checkpoint()?;
            }
            {
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, shards)?;
                recovered(&store)?;
                // Rejecting a semantic request must not alter the raw API.
                store.put(b"doc", b"raw replacement", None)?;
                assert_eq!(
                    store
                        .read(b"doc", |raw| raw.map(<[u8]>::to_vec))?
                        .as_deref(),
                    Some(b"raw replacement".as_slice())
                );
            }
        }
        Ok(())
    }
    run::<false>()?;
    run::<true>()
}

#[test]
fn opaque_admission_publish_first_restore_transition_rejects_before_any_batch_edit()
-> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        for shards in [1, 8] {
            let directory = Directory::new(if SYNC {
                "published-sync"
            } else {
                "published-write"
            });
            {
                let store = PublishFirstStore::<SYNC>::open_with_shards(&directory.0, shards)?;
                transitions(&store, |entries| {
                    // This public physical import holds every affected source
                    // guard. Each row keeps its explicit deadline/protection.
                    store.native_transaction(&[b"doc", b"ordinary", SEARCH], |_| {
                        let edits = [b"doc".as_slice(), b"ordinary".as_slice(), SEARCH]
                            .iter()
                            .map(|key| match entries.iter().find(|row| row.key == *key) {
                                Some(row) => TransactionEdit::Put {
                                    value: row.value.clone(),
                                    expires_at: row.expires_at,
                                    no_evict: row.no_evict,
                                    access: crate::AccessMetadata::Preserve,
                                },
                                None => Change::Delete.into(),
                            })
                            .collect();
                        Ok((edits, ()))
                    })
                })?;
            }
            let store = PublishFirstStore::<SYNC>::open_with_shards(&directory.0, shards)?;
            recovered(&store)?;
        }
        Ok(())
    }
    run::<false>()?;
    run::<true>()
}

pub(crate) fn expired_set() -> io::Result<Vec<u8>> {
    let members = std::collections::BTreeMap::from([(b"member".as_slice(), 1)]);
    let Change::Put { value, .. } = super::encode_set_expirations(&members)? else {
        panic!("nonempty expiring set must have an encoded value")
    };
    assert!(super::has_subexpiry(&value));
    Ok(value)
}

#[test]
fn opaque_admission_native_encoded_puts_retain_active_subexpiry_on_catalog_transition()
-> io::Result<()> {
    fn check(backend: &(impl NativeBackend + Sync)) -> io::Result<()> {
        let restore = |present| {
            let entries = image(present);
            backend.native_transaction(&[b"doc", b"ordinary", SEARCH], |_| {
                let edits = [b"doc".as_slice(), b"ordinary".as_slice(), SEARCH]
                    .iter()
                    .map(|key| match entries.iter().find(|row| row.key == *key) {
                        Some(row) => TransactionEdit::Put {
                            value: row.value.clone(),
                            expires_at: row.expires_at,
                            no_evict: row.no_evict,
                            access: crate::AccessMetadata::Preserve,
                        },
                        None => Change::Delete.into(),
                    })
                    .collect();
                Ok((edits, ()))
            })
        };
        let encoded = expired_set()?;
        assert!(backend.native_time_millis() > 1);
        for multiple in [false, true] {
            for already_present in [false, true] {
                restore(already_present)?;
                // Complete recovery discovery before the import. The later
                // sweep must depend on this Native write's advisory note,
                // not a startup scan or a passive member read.
                assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 0);
                during(
                    if multiple {
                        hook::Point::BeforeMany
                    } else {
                        hook::Point::BeforePut
                    },
                    || {
                        if multiple {
                            backend.native_put_many(&[
                                (b"ordinary", b"overwritten duplicate"),
                                (b"ordinary", encoded.as_slice()),
                            ])
                        } else {
                            backend.native_put(b"ordinary", &encoded)
                        }
                    },
                    || {
                        restore(true).unwrap();
                        assert_eq!(
                            backend
                                .native_sweep_subexpiry(crate::MAX_WRITE_KEYS)
                                .unwrap(),
                            0
                        );
                    },
                )?;
                assert_eq!(
                    backend.native_read(b"ordinary", |raw| raw.unwrap().to_vec())?,
                    encoded
                );
                assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 1);
                assert!(backend.native_read(b"ordinary", |raw| raw.is_none())?);
                assert_eq!(
                    Native::new(backend).hget(b"doc", b"field")?.as_deref(),
                    Some(b"before".as_slice())
                );
                assert_eq!(
                    backend.native_read(SEARCH, |raw| raw.unwrap().to_vec())?,
                    CATALOG
                );
            }
        }
        Ok(())
    }
    check(&ByteStore::new(4))?;
    fn persistent<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new(if SYNC {
            "subexpiry-sync"
        } else {
            "subexpiry-write"
        });
        let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
        check(&store)?;
        let published_directory = Directory::new(if SYNC {
            "subexpiry-published-sync"
        } else {
            "subexpiry-published-write"
        });
        let published = PublishFirstStore::<SYNC>::open_with_shards(&published_directory.0, 4)?;
        check(&published)
    }
    persistent::<false>()?;
    persistent::<true>()
}

#[derive(Clone, Copy)]
enum EncodedKind {
    Set,
    Stream,
}

impl EncodedKind {
    fn image(self) -> io::Result<Vec<u8>> {
        match self {
            Self::Set => expired_set(),
            Self::Stream => {
                let source = ByteStore::new(1);
                let native = Native::new(&source);
                native.xadd(b"stream", b"1-0", &[(b"field", b"message")])?;
                native.xcfgset(b"stream", Some(1), Some(8))?;
                native.xidmprecord(b"stream", b"producer", b"token", b"1-0")?;
                let encoded = source.get_owned(b"stream").unwrap();
                assert!(super::has_subexpiry(&encoded));
                Ok(encoded)
            }
        }
    }

    fn verify_after(
        self,
        backend: &impl NativeBackend,
        expected: &Option<Vec<u8>>,
    ) -> io::Result<()> {
        assert!(!backend.native_opaque_search_catalog());
        assert_eq!(
            &backend.native_read(b"live", |row| row.map(<[u8]>::to_vec))?,
            expected
        );
        let native = Native::new(backend);
        assert_eq!(
            native.get(b"discarded")?.as_deref(),
            Some(b"ordinary".as_slice())
        );
        match self {
            Self::Set => assert!(expected.is_none()),
            Self::Stream => {
                native.visit_xinfo_stream(b"live", |info| {
                    assert_eq!(info.length, 1);
                    assert_eq!(info.producer.entries, 0);
                    assert_eq!(info.producer.added, 1);
                    Ok(())
                })?;
                assert_eq!(native.no_evict(b"live")?, Some(true));
                assert_eq!(backend.native_ttl(b"live")?, Some(None));
            }
        }
        Ok(())
    }
}

fn no_catalog_import(
    backend: &impl NativeBackend,
    kind: EncodedKind,
    multiple: bool,
) -> io::Result<Option<Vec<u8>>> {
    let encoded = kind.image()?;
    let native = Native::new(backend);
    native.set(b"live", b"previous string")?;
    native.set(b"discarded", b"ordinary")?;
    native.set_no_evict(b"live", true)?;
    backend.native_expire(b"live", Some(Instant::now() + Duration::from_secs(3600)))?;
    assert!(!backend.native_opaque_search_catalog());
    assert!(backend.native_time_millis() > 1001);
    // In persistent stores this consumes recovery discovery before the import.
    assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 0);
    if multiple {
        backend.native_put_many(&[
            (b"discarded", encoded.as_slice()),
            (b"live", encoded.as_slice()),
            (b"discarded", b"ordinary"),
        ])?;
    } else {
        backend.native_put(b"live", &encoded)?;
    }
    assert_eq!(
        backend.native_read(b"live", |raw| raw.unwrap().to_vec())?,
        encoded
    );
    assert_eq!(native.no_evict(b"live")?, Some(true));
    assert_eq!(backend.native_ttl(b"live")?, Some(None));
    // Only the final value for each MSET key may register maintenance. A note
    // for the overwritten intermediate encoded value adds a spurious visit.
    assert_eq!(
        hook::due_idmp(|| backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS))?,
        1
    );
    let after = backend.native_read(b"live", |raw| raw.map(<[u8]>::to_vec))?;
    kind.verify_after(backend, &after)?;
    Ok(after)
}

#[test]
fn opaque_admission_memory_encoded_without_catalog_registers_only_final_values() -> io::Result<()> {
    for kind in [EncodedKind::Set, EncodedKind::Stream] {
        for multiple in [false, true] {
            no_catalog_import(&ByteStore::new(4), kind, multiple)?;
        }
    }
    Ok(())
}

#[test]
fn opaque_admission_wal_encoded_without_catalog_cleanup_survives_reopen_and_checkpoint()
-> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        for kind in [EncodedKind::Set, EncodedKind::Stream] {
            for multiple in [false, true] {
                let directory = Directory::new("no-catalog-encoded");
                let after = {
                    let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
                    no_catalog_import(&store, kind, multiple)?
                };
                {
                    let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
                    kind.verify_after(&store, &after)?;
                    store.checkpoint()?;
                }
                {
                    let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?;
                    kind.verify_after(&store, &after)?;
                }
                let directory = Directory::new("no-catalog-published-encoded");
                let after = {
                    let store = PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 4)?;
                    no_catalog_import(&store, kind, multiple)?
                };
                let store = PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 4)?;
                kind.verify_after(&store, &after)?;
            }
        }
        Ok(())
    }
    run::<false>()?;
    run::<true>()
}

#[test]
fn opaque_admission_native_mset_distinct_limit_and_last_value_maintenance() -> io::Result<()> {
    enum BeyondOrderedLimit {
        Accepted,
        InvalidInput,
    }

    fn check(backend: &impl NativeBackend, beyond_limit: BeyondOrderedLimit) -> io::Result<()> {
        let encoded = expired_set()?;
        let keys: Vec<_> = (0..=crate::MAX_WRITE_KEYS)
            .map(|i| format!("bound:{i:02}").into_bytes())
            .collect();
        assert!(!backend.native_opaque_search_catalog());
        assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 0);

        // Deduplication precedes each backend's transaction boundary. More
        // positions than the ordered limit may still name just one key.
        let mut duplicates =
            vec![(keys[0].as_slice(), b"discarded".as_slice()); crate::MAX_WRITE_KEYS];
        duplicates.push((keys[0].as_slice(), encoded.as_slice()));
        backend.native_put_many(&duplicates)?;
        assert_eq!(
            backend.native_read(&keys[0], |raw| raw.unwrap().to_vec())?,
            encoded
        );
        assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 1);
        assert!(backend.native_read(&keys[0], |raw| raw.is_none())?);

        // Exercise the final position of the bounded path, including inherited
        // protection bit and the unconditional write's cleared key deadline.
        let last = crate::MAX_WRITE_KEYS - 1;
        let native = Native::new(backend);
        native.set(&keys[last], b"previous")?;
        native.set_no_evict(&keys[last], true)?;
        backend.native_expire(
            &keys[last],
            Some(Instant::now() + Duration::from_secs(3600)),
        )?;
        let mut bounded: Vec<_> = keys[..crate::MAX_WRITE_KEYS]
            .iter()
            .map(|key| (key.as_slice(), b"ordinary".as_slice()))
            .collect();
        bounded[last].1 = &encoded;
        backend.native_put_many(&bounded)?;
        assert_eq!(
            backend.native_read(&keys[last], |raw| raw.unwrap().to_vec())?,
            encoded
        );
        assert_eq!(native.no_evict(&keys[last])?, Some(true));
        assert_eq!(backend.native_ttl(&keys[last])?, Some(None));
        assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 1);
        assert!(backend.native_read(&keys[last], |raw| raw.is_none())?);

        let deadline = Instant::now() + Duration::from_secs(3600);
        for (index, key) in keys.iter().enumerate() {
            native.set(key, key)?;
            native.set_no_evict(key, index % 2 == 0)?;
            backend.native_expire(key, Some(deadline + Duration::from_millis(index as u64)))?;
        }
        let read_rows = || -> io::Result<Vec<Row>> {
            keys.iter()
                .map(|key| {
                    backend.native_entry(key, |row| {
                        row.map(|row| (row.value.to_vec(), row.expires_at, row.no_evict))
                    })
                })
                .collect()
        };
        let before = read_rows()?;
        for (index, row) in before.iter().enumerate() {
            let (value, expires_at, no_evict) = row.as_ref().unwrap();
            assert_eq!(value, &keys[index]);
            assert!(expires_at.is_some());
            assert_eq!(*no_evict, index % 2 == 0);
        }
        assert_eq!(backend.native_sweep_subexpiry(keys.len())?, 0);

        let oversized: Vec<_> = keys
            .iter()
            .map(|key| (key.as_slice(), encoded.as_slice()))
            .collect();
        let result = backend.native_put_many(&oversized);
        match beyond_limit {
            BeyondOrderedLimit::Accepted => {
                result?;
                for (index, row) in read_rows()?.into_iter().enumerate() {
                    assert_eq!(row, Some((encoded.clone(), None, index % 2 == 0)));
                }
                // The scheduler honors this budget directly and expires each
                // key through a single-key update, so one pass must visit 65.
                assert_eq!(backend.native_sweep_subexpiry(keys.len())?, keys.len());
                assert_eq!(read_rows()?, vec![None; keys.len()]);
            }
            BeyondOrderedLimit::InvalidInput => {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
                assert_eq!(read_rows()?, before);
            }
        }
        assert_eq!(backend.native_sweep_subexpiry(keys.len())?, 0);
        Ok(())
    }

    check(&ByteStore::new(4), BeyondOrderedLimit::Accepted)?;
    fn persistent<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new("bounded-native-mset");
        check(
            &PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?,
            BeyondOrderedLimit::Accepted,
        )?;
        let directory = Directory::new("bounded-published-mset");
        check(
            &PublishFirstStore::<SYNC>::open_with_shards(&directory.0, 4)?,
            BeyondOrderedLimit::InvalidInput,
        )
    }
    persistent::<false>()?;
    persistent::<true>()
}

#[test]
fn opaque_admission_rejected_native_mset_never_registers_encoded_values() -> io::Result<()> {
    fn check(backend: &(impl NativeBackend + Sync)) -> io::Result<()> {
        assert!(!backend.native_opaque_search_catalog());
        assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 0);
        let encoded = expired_set()?;
        let entries = image(true);
        let expected: Vec<Row> = entries
            .iter()
            .map(|row| Some((row.value.clone(), row.expires_at, row.no_evict)))
            .collect();
        let result = during(
            hook::Point::BeforeMany,
            || {
                backend.native_put_many(&[
                    (b"ordinary", encoded.as_slice()),
                    (b"doc", b"rejected document replacement"),
                ])
            },
            || {
                backend
                    .native_transaction(&[b"doc", b"ordinary", SEARCH], |_| {
                        Ok((
                            entries
                                .iter()
                                .map(|row| TransactionEdit::Put {
                                    value: row.value.clone(),
                                    expires_at: row.expires_at,
                                    no_evict: row.no_evict,
                                    access: crate::AccessMetadata::Preserve,
                                })
                                .collect(),
                            (),
                        ))
                    })
                    .unwrap();
                // Remove discovery as a possible substitute for an admitted
                // command's note before letting the semantic batch continue.
                assert_eq!(
                    backend
                        .native_sweep_subexpiry(crate::MAX_WRITE_KEYS)
                        .unwrap(),
                    0
                );
            },
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(rows(backend)?, expected);
        // Ordinary is still a plain string. A premature note would make the
        // real scheduler visit it even though the logical MSET was rejected.
        assert_eq!(backend.native_sweep_subexpiry(crate::MAX_WRITE_KEYS)?, 0);
        Ok(())
    }
    check(&ByteStore::new(4))?;
    fn persistent<const SYNC: bool>() -> io::Result<()> {
        let directory = Directory::new("rejected-encoded-mset");
        check(&PersistentStore::<SYNC>::open_with_shards(&directory.0, 4)?)?;
        let directory = Directory::new("rejected-published-encoded-mset");
        check(&PublishFirstStore::<SYNC>::open_with_shards(
            &directory.0,
            4,
        )?)
    }
    persistent::<false>()?;
    persistent::<true>()
}
