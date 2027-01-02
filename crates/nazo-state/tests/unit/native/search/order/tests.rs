use super::*;
use crate::native::search::{Field, FieldKind, test_support::single_index_catalog};
use crate::{DurableStore, WriteStore, native::Native};
use std::{path::PathBuf, time::SystemTime};

#[test]
fn plain_operations_leave_the_search_catalog_unallocated() {
    let store = crate::ByteStore::new(4);
    let cache = store.search_cache();
    store.set(b"plain", b"value");
    store
        .replace_many_slice(&[(b"plain", b"new"), (b"other", b"v")])
        .unwrap();
    assert!(!cache.matches(b"plain"));
    assert!(cache.instance(b"idx").is_none());
    assert_eq!(
        cache.indexing_options().min_stem,
        IndexingOptions::default().min_stem
    );
    assert!(cache.state.get().is_none());

    store.set(CATALOG, b"[[],[],[],1]");
    assert!(cache.has_catalog());
    let generation = cache.generation();
    store.delete(CATALOG).unwrap();
    assert!(!cache.has_catalog());
    assert_ne!(cache.generation(), generation);
    assert_ne!(cache.generation(), 0);
}

#[test]
fn raw_metadata_keep_and_rejected_callbacks_do_not_publish_a_new_generation() {
    let store = crate::ByteStore::new(4);
    store.set(CATALOG, b"[[],[],[],1]");
    let before = store.search_cache().generation();
    let rejected: io::Result<()> = store
        .update_borrowed(CATALOG, |_| {
            (
                Change::<&[u8]>::Keep,
                Err(io::Error::other("rejected callback")),
            )
        })
        .unwrap();
    assert!(rejected.is_err());
    assert!(
        store
            .try_take(CATALOG, |_| Err::<(), _>("rejected take"))
            .is_err()
    );
    assert!(
        store
            .edit_bytes(CATALOG, |_| {
                Err::<(crate::ByteEdit, ()), _>(io::Error::other("rejected byte edit"))
            })
            .is_err()
    );
    assert!(store.opaque_search_catalog());
    assert_eq!(store.search_cache().generation(), before);
    assert_eq!(
        store.get_owned(CATALOG).as_deref(),
        Some(b"[[],[],[],1]".as_slice())
    );
}

#[test]
fn raw_borrowed_pair_and_field_edit_publish_catalog_post_images() {
    let store = crate::ByteStore::new(4);
    let valid = b"[[],[],[],1]".as_slice();
    let invalid = [b'?'; b"[[],[],[],1]".len()];
    store.set(CATALOG, valid);
    store.set(b"ordinary", b"unchanged");
    assert!(!store.search_cache().matches(b"doc"));
    // The equal-length borrowed pair takes the in-place copy path instead of
    // apply_change. Compare the cache's semantic decision with the raw image.
    store
        .try_transaction(&[CATALOG, b"ordinary"], |_| {
            Ok(([Change::set(invalid), Change::Keep], ()))
        })
        .unwrap();
    assert_eq!(
        store.get_owned(CATALOG).as_deref(),
        Some(invalid.as_slice())
    );
    assert!(store.search_cache().matches(b"doc"));
    store
        .update_borrowed(CATALOG, |_| (Change::set(valid), ()))
        .unwrap();
    assert!(!store.search_cache().matches(b"doc"));
    assert!(
        store
            .edit_field::<1>(
                CATALOG,
                0,
                |field| {
                    field[0] = b'{';
                    Ok(())
                },
                |_, _, _| Ok(()),
            )
            .unwrap()
    );
    assert!(store.search_cache().matches(b"doc"));
    assert!(store.opaque_search_catalog());
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-index-admission-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn schema(backend: &impl NativeBackend) {
    schema_with(backend, FieldKind::Text)
}

fn schema_with(backend: &impl NativeBackend, kind: FieldKind) {
    let schema = Schema {
        options: Default::default(),
        identity: b"index".to_vec(),
        incarnation: 0,
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            source: b"a".to_vec(),
            name: b"a".to_vec(),
            kind,
            options: Default::default(),
        }],
    };
    let image = single_index_catalog(b"index", &schema, 1);
    backend
        .native_search_scope(|read| {
            Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
        })
        .unwrap();
}
fn sequence(backend: &impl NativeBackend, document: &[u8]) -> Option<u64> {
    backend
        .native_read(&bucket(DOCUMENT, b"index", document), |raw| {
            records(raw)
                .unwrap()
                .into_iter()
                .find(|record| record.index == b"index" && record.document == document)
                .map(|record| record.sequence)
        })
        .unwrap()
}
fn hash() -> Vec<u8> {
    let source = crate::ByteStore::new(4);
    Native::new(&source)
        .hset(b"source", b"a", b"value")
        .unwrap();
    source.read(b"source", |raw| raw.unwrap().to_vec())
}

fn indexed_expiry(backend: &impl NativeBackend, high_position: bool) {
    use crate::KeyPublication;
    use std::time::{Duration, Instant};
    schema(backend);
    if high_position {
        let template = loaded_index(backend).schema().clone();
        let definitions: Vec<_> = (0..40)
            .map(|n| {
                let name = if n == 0 {
                    b"index".to_vec()
                } else {
                    format!("index-{n}").into_bytes()
                };
                let mut schema = template.clone();
                schema.identity = name.clone();
                (name, schema)
            })
            .collect();
        let image = serde_json::to_vec(&(
            definitions,
            Vec::<(Vec<u8>, Vec<u8>)>::new(),
            Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
            1u64,
        ))
        .unwrap();
        backend
            .native_search_scope(|read| {
                Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
            })
            .unwrap();
    }
    let source =
        DatabaseId(if high_position { u64::MAX } else { 0 }).with_key(b"d:expired", <[u8]>::to_vec);
    let plan = backend
        .native_search_cache()
        .unwrap()
        .plan(&source)
        .unwrap();
    assert_eq!(plan.source_position >= 64, high_position);
    assert_eq!(plan.keys.len() > crate::MAX_WRITE_KEYS, high_position);
    let events = Arc::new(Mutex::new(Vec::new()));
    let output = events.clone();
    let observer: Arc<crate::KeyObserver> = Arc::new(move |key, kind| {
        output.lock().unwrap().push((key.to_vec(), kind));
    });
    backend.native_observe_keys(&observer).unwrap();
    let db = Native::new(backend);
    for case in 0..3 {
        db.hset(&source, b"a", b"value").unwrap();
        assert!(sequence(backend, &source).is_some());
        backend
            .native_update(&source, |row| {
                (
                    Change::until(
                        row.unwrap().value.to_vec(),
                        Instant::now() - Duration::from_secs(1),
                    ),
                    (),
                )
            })
            .unwrap();
        events.lock().unwrap().clear();
        #[cfg(feature = "replication")]
        {
            // Replica mode observes the same logical miss without reclaiming the
            // source or its index facts. Promotion re-enables that one lookup.
            backend.native_set_replica_mode(true);
            assert_eq!(db.hdel(&source, &[b"a"]).unwrap(), 0);
            assert!(events.lock().unwrap().is_empty());
            assert!(sequence(backend, &source).is_some());
            backend.native_set_replica_mode(false);
        }
        match case {
            0 => assert_eq!(db.hdel(&source, &[b"a"]).unwrap(), 0),
            1 => assert_eq!(db.lpush_exists(&source, &[b"unused"], true).unwrap(), 0),
            _ => {
                let reply: io::Result<()> = backend
                    .native_indexed_update(&source, Intent::All, |row| {
                        assert!(row.is_none());
                        (Change::Keep, Err(io::Error::other("business reply error")))
                    })
                    .unwrap();
                assert!(reply.is_err());
            }
        }
        assert_eq!(sequence(backend, &source), None);
        let source_events: Vec<_> = events
            .lock()
            .unwrap()
            .iter()
            .filter(|(key, _)| key == &source)
            .cloned()
            .collect();
        assert_eq!(source_events, [(source.clone(), KeyPublication::Write)]);
        events.lock().unwrap().clear();
        backend
            .native_search_scope(|read| {
                assert!(
                    !read.expired(&source),
                    "the physical source must be reclaimed"
                );
                assert!(read.entry(&source).is_none());
                Ok((vec![], ()))
            })
            .unwrap();
        assert_eq!(db.hdel(&source, &[b"a"]).unwrap(), 0);
        assert!(
            events.lock().unwrap().is_empty(),
            "a never-present miss must not publish"
        );
    }
}

fn indexed_expiry_backends(high_position: bool) {
    indexed_expiry(&crate::ByteStore::new(4), high_position);
    fn check<const SYNC: bool>(high_position: bool) {
        let path = Directory::new();
        indexed_expiry(
            &crate::PersistentStore::<SYNC>::open_with_shards(&path.0, 4).unwrap(),
            high_position,
        );
        let reopened = DurableStore::open_with_shards(&path.0, 8).unwrap();
        let source = DatabaseId(if high_position { u64::MAX } else { 0 })
            .with_key(b"d:expired", <[u8]>::to_vec);
        assert_eq!(sequence(&reopened, &source), None);
        assert!(reopened.read(&source, |row| row.is_none()).unwrap());
    }
    check::<false>(high_position);
    check::<true>(high_position);
}

#[test]
fn indexed_expired_misses_commit_the_source_and_postings_together() {
    indexed_expiry_backends(false);
}

#[test]
fn indexed_expired_source_beyond_the_mask_is_observed_without_truncation() {
    indexed_expiry_backends(true);
}

#[test]
fn indexed_expiry_observation_never_reclaims_declared_metadata_or_rejected_edits() {
    use std::time::{Duration, Instant};
    fn check(backend: &impl NativeBackend) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let output = events.clone();
        let observer: Arc<crate::KeyObserver> = Arc::new(move |key, _| {
            output.lock().unwrap().push(key.to_vec());
        });
        backend.native_observe_keys(&observer).unwrap();
        for count in [2, 65] {
            let keys: Vec<_> = (0..count)
                .map(|n| format!("observed-{n}").into_bytes())
                .collect();
            let keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
            let last = keys.len() - 1;
            backend
                .native_update(keys[0], |_| {
                    (
                        Change::until(
                            b"expired metadata".to_vec(),
                            Instant::now() - Duration::from_secs(1),
                        ),
                        (),
                    )
                })
                .unwrap();
            backend
                .native_update(keys[last], |_| (Change::set(b"business".to_vec()), ()))
                .unwrap();
            events.lock().unwrap().clear();
            backend
                .native_transaction_observed(&keys, last, |rows, expired| {
                    assert!(!expired);
                    assert!(rows[0].is_none());
                    assert!(rows[last].is_some());
                    Ok((keys.iter().map(|_| Change::Keep.into()).collect(), ()))
                })
                .unwrap();
            assert!(events.lock().unwrap().is_empty());
            backend
                .native_search_scope(|read| {
                    assert!(read.expired(keys[0]));
                    Ok((vec![], ()))
                })
                .unwrap();
            backend
                .native_update(keys[last], |_| {
                    (
                        Change::until(
                            b"expired business".to_vec(),
                            Instant::now() - Duration::from_secs(1),
                        ),
                        (),
                    )
                })
                .unwrap();
            events.lock().unwrap().clear();
            let rejected =
                backend.native_transaction_observed::<()>(&keys, last, |rows, expired| {
                    assert!(expired);
                    assert!(rows[last].is_none());
                    Err(io::Error::other("abort indexed mutation"))
                });
            assert!(rejected.is_err());
            assert!(events.lock().unwrap().is_empty());
            backend
                .native_transaction_observed(&keys, last, |_, expired| {
                    assert!(expired);
                    let mut edits: Vec<TransactionEdit> =
                        keys.iter().map(|_| Change::Keep.into()).collect();
                    edits[last] = Change::Delete.into();
                    Ok((edits, ()))
                })
                .unwrap();
            assert_eq!(*events.lock().unwrap(), [keys[last].to_vec()]);
            backend
                .native_search_scope(|read| {
                    assert!(read.expired(keys[0]));
                    assert!(!read.expired(keys[last]));
                    Ok((vec![], ()))
                })
                .unwrap();
        }
    }
    check(&crate::ByteStore::new(4));
    let path = Directory::new();
    check(&DurableStore::open_with_shards(&path.0, 4).unwrap());
    let path = Directory::new();
    check(&WriteStore::open_with_shards(&path.0, 4).unwrap());
}

#[test]
fn permanent_puts_and_bulk_replacements_commit_document_metadata() {
    for ordinary in [false, true] {
        let path = Directory::new();
        if ordinary {
            let store = WriteStore::open_with_shards(&path.0, 4).unwrap();
            store.put(b"seed", b"value", None).unwrap();
            store.durability_barrier().unwrap();
        }
        let raw = hash();
        {
            let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
            schema(&store);
            store.put(b"d:a", &raw, None).unwrap();
            assert_eq!(sequence(&store, b"d:a"), Some(1));
            store.put(b"d:a", &raw, None).unwrap();
            assert_eq!(sequence(&store, b"d:a"), Some(2));
            store
                .replace_many_owned(vec![
                    (b"d:a".to_vec(), b"string".to_vec()),
                    (b"d:b".to_vec(), raw.clone()),
                ])
                .unwrap();
            assert_eq!(sequence(&store, b"d:a"), None);
            assert_eq!(sequence(&store, b"d:b"), Some(3));
            #[cfg(feature = "fixed-clock")]
            if ordinary {
                store
                    .sync_independent_puts(
                        b"d:b".to_vec(),
                        vec![raw.clone(), raw.clone(), raw.clone()],
                    )
                    .unwrap();
                assert_eq!(sequence(&store, b"d:b"), Some(6));
            }
            assert_eq!(store.remove_many_borrowed(vec![b"d:a", b"d:b"]).unwrap(), 2);
            assert_eq!(sequence(&store, b"d:b"), None);
            store.put(b"d:c", &raw, None).unwrap();
        }
        let reopened = DurableStore::open_with_shards(&path.0, 8).unwrap();
        assert!(sequence(&reopened, b"d:c").is_some());
        reopened.put(b"d:c", b"plain", None).unwrap();
        assert_eq!(sequence(&reopened, b"d:c"), None);
    }
}

#[test]
fn queued_puts_observe_a_concurrently_published_schema() {
    let path = Directory::new();
    let seed = WriteStore::open_with_shards(&path.0, 4).unwrap();
    seed.put(b"seed", b"value", None).unwrap();
    seed.durability_barrier().unwrap();
    drop(seed);
    let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
    let raw = hash();
    std::thread::scope(|scope| {
        let (ready, held) = std::sync::mpsc::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let shared = &store;
        scope.spawn(move || {
            shared
                .update(b"d:key", |_| {
                    ready.send(()).unwrap();
                    resume.recv().unwrap();
                    (Change::Keep, ())
                })
                .unwrap()
        });
        held.recv().unwrap();
        scope.spawn(|| schema(&store));
        for _ in 0..8 {
            let raw = &raw;
            let store = &store;
            scope.spawn(move || store.put(b"d:key", raw, None).unwrap());
        }
        release.send(()).unwrap();
    });
    assert!(sequence(&store, b"d:key").is_some());
    store.put(b"d:key", b"string", None).unwrap();
    assert_eq!(sequence(&store, b"d:key"), None);
}

#[test]
fn scope_source_edits_extend_the_same_atomic_write_set() {
    let store = crate::ByteStore::new(4);
    schema(&store);
    let raw = hash();
    store
        .transaction_scope(|read| {
            let changes = scope_changes(
                read,
                vec![
                    (b"d:first".to_vec(), Change::set(raw.clone()).into()),
                    (b"d:second".to_vec(), Change::set(raw.clone()).into()),
                ],
                store.native_time_millis(),
                &[b"d:first", b"d:second"],
                Default::default(),
            )?;
            Ok((changes, ()))
        })
        .unwrap();
    assert_eq!(sequence(&store, b"d:first"), Some(1));
    assert_eq!(sequence(&store, b"d:second"), Some(2));
    store
        .transaction_scope(|read| {
            let changes = scope_changes(
                read,
                vec![
                    (b"d:first".to_vec(), Change::set(b"plain".to_vec()).into()),
                    (
                        b"d:second".to_vec(),
                        TransactionEdit::Representation {
                            value: raw.clone(),
                            expires_at: None,
                        },
                    ),
                ],
                store.native_time_millis(),
                &[b"d:first"],
                Default::default(),
            )?;
            Ok((changes, ()))
        })
        .unwrap();
    assert_eq!(sequence(&store, b"d:first"), None);
    assert_eq!(sequence(&store, b"d:second"), Some(2));
    store
        .transaction_scope(|read| {
            let changes = scope_changes(
                read,
                vec![(b"d:second".to_vec(), Change::set(raw.clone()).into())],
                store.native_time_millis(),
                &[],
                Default::default(),
            )?;
            assert!(matches!(
                changes.as_slice(),
                [(_, TransactionEdit::Value(Change::Put { .. }))]
            ));
            Ok((changes, ()))
        })
        .unwrap();
    assert_eq!(sequence(&store, b"d:second"), Some(2));
    store
        .transaction_scope(|read| {
            let changes = scope_changes(
                read,
                vec![(b"d:second".to_vec(), Change::Delete.into())],
                store.native_time_millis(),
                &[],
                Default::default(),
            )?;
            Ok((changes, ()))
        })
        .unwrap();
    assert_eq!(sequence(&store, b"d:second"), None);
}

#[test]
fn database_exchange_preserves_document_ids_without_reindexing() {
    let path = Directory::new();
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        let raw = hash();
        store.put(b"d:left", &raw, None).unwrap();
        assert_eq!(sequence(&store, b"d:left"), Some(1));
        store
            .native_search_scope(|read| {
                let changes = swap_changes(
                    read,
                    vec![
                        (b"d:left".to_vec(), Change::Delete.into()),
                        (
                            DatabaseId(1).with_key(b"d:left", <[u8]>::to_vec),
                            Change::set(raw.clone()).into(),
                        ),
                    ],
                    DatabaseId(0),
                    DatabaseId(1),
                )?;
                Ok((changes, ()))
            })
            .unwrap();
        assert_eq!(sequence(&store, b"d:left"), None);
        assert_eq!(
            DatabaseId(1).with_key(b"d:left", |key| sequence(&store, key)),
            Some(1)
        );
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert_eq!(sequence(&store, b"d:left"), None);
    assert_eq!(
        DatabaseId(1).with_key(b"d:left", |key| sequence(&store, key)),
        Some(1)
    );
    assert!(store.read(b"d:left", |raw| raw.is_none()).unwrap());
    assert!(DatabaseId(1).with_key(b"d:left", |key| {
        store.read(key, |raw| raw.is_some()).unwrap()
    }));
}

fn loaded_index(backend: &impl NativeBackend) -> crate::native::search::SearchIndex {
    let schema = backend
        .native_read(CATALOG, |raw| {
            Registry::parse(raw.unwrap(), 0)
                .unwrap()
                .indices
                .remove(0)
                .1
        })
        .unwrap();
    crate::native::search::SearchIndex::new(schema).unwrap()
}

#[test]
fn metadata_refresh_preserves_projection_and_uses_current_hash_after_recovery() {
    let store = crate::ByteStore::new(4);
    schema(&store);
    let mut schema = loaded_index(&store).schema().clone();
    schema.options.score_field = Some(b"score".to_vec());
    schema.options.payload_field = Some(b"body".to_vec());
    let Change::Put { value: timed, .. } = crate::native::encode_hash_expirations([
        (b"a".as_slice(), b"value".as_slice(), None),
        (b"score", b"0.5", Some(10)),
        (b"body", b"payload", Some(20)),
        (b"extra", b"unindexed", None),
    ])
    .unwrap() else {
        unreachable!()
    };
    // An old posting has no deadlines for score or payload. An ALTER with
    // SKIPINITIALSCAN must not start indexing an unrelated column on expiry.
    let raw = projection::posting(
        &schema,
        b"d:doc",
        projection::Source::Encoded(&timed),
        1,
        IndexingOptions::default(),
    )
    .unwrap();
    schema.fields.push(Field {
        name: b"extra".to_vec(),
        source: b"extra".to_vec(),
        kind: FieldKind::Text,
        options: Default::default(),
    });
    let observe =
        |hash: &[u8], now| projection::observe_hash(&raw, &schema, b"d:doc", hash, now).unwrap();
    assert_eq!(observe(&timed, 10), (None, Some(10)));
    let (partial, next) = observe(&timed, 11);
    assert_eq!(next, Some(20));
    let partial = partial.unwrap();
    let (_, columns) = projection::decode(&partial).unwrap();
    assert_eq!(columns.len(), 2);
    let metadata = projection::document_metadata(&columns).unwrap().unwrap();
    assert_eq!(metadata.score, 1.);
    assert_eq!(metadata.payload, Some(b"payload".as_slice()));
    // The old process may already have swept both expired fields.
    let (cleaned, next) = observe(&hash(), 21);
    assert_eq!(next, None);
    assert_eq!(cleaned, observe(&timed, 21).0);
    let cleaned = cleaned.unwrap();
    let (_, columns) = projection::decode(&cleaned).unwrap();
    assert_eq!(columns.len(), 1);
    assert_eq!(columns[0].value, b"value");
}

#[test]
fn raw_document_is_not_a_search_projection() {
    let store = crate::ByteStore::new(4);
    schema(&store);
    let index = loaded_index(&store);
    let raw = hash();
    assert!(projection::admitted(&raw).is_err());
    assert!(
        index
            .parse_document(0, b"d:key", b"d:key", raw.into(), 0)
            .is_err()
    );
}

#[test]
fn non_document_deques_keep_delta_publication_under_matching_document_prefixes() {
    use std::time::Instant;
    fn exercise(backend: &impl NativeBackend, wal: Option<&std::path::Path>) -> Vec<Vec<u8>> {
        schema(backend);
        let native = Native::new(backend);
        native.hset(b"d:document", b"a", b"visible").unwrap();
        let sequence_before = sequence(backend, b"d:document");
        let value = [7; 32];
        native
            .rpush(b"d:list", &vec![value.as_slice(); 4096])
            .unwrap();
        // Include the actual capacity growth, then check the steady delta path.
        native.lpush(b"d:list", &[&value]).unwrap();
        native.rpop(b"d:list").unwrap();
        native.set_no_evict(b"d:list", true).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(600);
        for expiry in [None, Some(deadline)] {
            if expiry.is_some() {
                backend.native_expire(b"d:list", expiry).unwrap();
            }
            let pointer = backend
                .native_entry(b"d:list", |row| row.unwrap().value.as_ptr())
                .unwrap();
            let before = wal.map(|path| std::fs::metadata(path).unwrap().len());
            for i in 0..64u8 {
                native.lpush(b"d:list", &[&[i]]).unwrap();
                native.rpop(b"d:list").unwrap();
                backend
                    .native_entry(b"d:list", |row| {
                        let row = row.unwrap();
                        assert_eq!(
                            row.value.as_ptr(),
                            pointer,
                            "unrelated index copied the live list"
                        );
                        assert_eq!(row.expires_at, expiry);
                        assert!(row.no_evict);
                    })
                    .unwrap();
            }
            if let Some(path) = wal {
                let growth = std::fs::metadata(path).unwrap().len() - before.unwrap();
                // Relative clocks cannot rely on a timed predecessor during replay.
                if expiry.is_some() && !cfg!(feature = "fixed-clock") {
                    assert!(growth >= 64 * 4096 * 32, "{growth}");
                } else {
                    assert!(growth < 40_000, "{growth}");
                }
            }
        }
        assert_eq!(sequence(backend, b"d:document"), sequence_before);
        assert_eq!(sequence(backend, b"d:list"), None);
        // A logical miss must not skip the former hash's index cleanup.
        for create in [false, true] {
            native.hset(b"d:expired", b"a", b"retired").unwrap();
            assert!(sequence(backend, b"d:expired").is_some());
            backend
                .native_update(b"d:expired", |row| {
                    (
                        Change::until(
                            row.unwrap().value.to_vec(),
                            Instant::now() - std::time::Duration::from_secs(1),
                        ),
                        (),
                    )
                })
                .unwrap();
            if create {
                assert_eq!(native.lpush(b"d:expired", &[b"new"]).unwrap(), 1);
                assert_eq!(native.lpop(b"d:expired").unwrap(), Some(b"new".to_vec()));
            } else {
                assert_eq!(
                    native
                        .lpush_exists(b"d:expired", &[b"unused"], true)
                        .unwrap(),
                    0
                );
            }
            assert_eq!(sequence(backend, b"d:expired"), None);
        }
        native.lrange(b"d:list", 0, -1).unwrap()
    }
    exercise(&crate::ByteStore::new(4), None);
    fn persistent<const SYNC: bool>() {
        let directory = Directory::new();
        let store = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
        let state = exercise(&store, Some(&directory.0.join("state.wal")));
        drop(store);
        let reopened = crate::PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
        assert_eq!(
            Native::new(&reopened).lrange(b"d:list", 0, -1).unwrap(),
            state
        );
        assert_eq!(
            Native::new(&reopened).no_evict(b"d:list").unwrap(),
            Some(true)
        );
        assert!(sequence(&reopened, b"d:document").is_some());
        assert_eq!(sequence(&reopened, b"d:expired"), None);
    }
    persistent::<false>();
    persistent::<true>();
}

#[test]
fn copy_probe_preserves_source_order_and_rechecks_catalog_before_edit() {
    let store = crate::ByteStore::new(4);
    let source = DatabaseId(2).with_key(b"d:z", <[u8]>::to_vec);
    let destination = DatabaseId(1).with_key(b"d:a", <[u8]>::to_vec);
    store.set(&source, b"source");
    store.set(&destination, b"destination");
    store.set(b"d:a", b"probe");
    schema(&store);
    let plan = BatchPlan::from_catalog(
        store.get_owned(CATALOG).as_deref(),
        &[&source, &destination],
        Default::default(),
    )
    .unwrap()
    .unwrap()
    .copying();
    let mut run = Some(|rows: &[Option<EntryRef<'_, [u8]>>]| {
        assert_eq!(rows[0].unwrap().value, b"source");
        assert_eq!(rows[1].unwrap().value, b"destination");
        Ok((vec![Change::Keep.into(), Change::Keep.into()], ()))
    });
    let stale = vec![None; plan.keys.len()];
    assert!(
        matches!(plan.apply(&stale, 0, &mut run), Err(error) if error.kind() == io::ErrorKind::WouldBlock)
    );
    assert!(run.is_some());
    store
        .native_transaction(&plan.keys(), |rows| plan.apply(rows, 0, &mut run))
        .unwrap();
    assert!(run.is_none());
}

#[test]
fn protected_object_transfers_keep_both_postings_and_explicit_metadata() {
    let store = crate::ByteStore::new(4);
    schema(&store);
    Native::new(&store)
        .hset(b"d:source", b"a", b"before")
        .unwrap();
    let id = sequence(&store, b"d:source");
    transaction(&store, &[b"d:source"], |rows| {
        Ok((
            vec![TransactionEdit::Metadata {
                expires_at: rows[0].unwrap().expires_at,
                no_evict: true,
            }],
            (),
        ))
    })
    .unwrap();
    assert_eq!(sequence(&store, b"d:source"), id);
    rename(&store, &[b"d:source", b"d:destination"], |rows| {
        let source = rows[0].unwrap();
        Ok((
            vec![
                Change::Delete.into(),
                TransactionEdit::Put {
                    value: source.value.to_vec(),
                    expires_at: source.expires_at,
                    no_evict: source.no_evict,
                    access: Default::default(),
                },
            ],
            (),
        ))
    })
    .unwrap();
    assert_eq!(sequence(&store, b"d:destination"), id);
    assert_eq!(sequence(&store, b"d:source"), None);
    assert!(
        store
            .native_entry(b"d:destination", |row| row.unwrap().no_evict)
            .unwrap()
    );
    transaction(&store, &[b"d:destination"], |rows| {
        Ok((
            vec![TransactionEdit::Put {
                value: rows[0].unwrap().value.to_vec(),
                expires_at: None,
                no_evict: false,
                access: Default::default(),
            }],
            (),
        ))
    })
    .unwrap();
    assert!(
        !store
            .native_entry(b"d:destination", |row| row.unwrap().no_evict)
            .unwrap()
    );
    assert_ne!(sequence(&store, b"d:destination"), id);
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(
        index
            .query(b"before", None)
            .unwrap()
            .iter()
            .map(|hit| hit.name)
            .collect::<Vec<_>>(),
        [b"d:destination".as_slice()]
    );
}

#[test]
fn tokenization_settings_are_instance_local_and_survive_in_document_projections() {
    let path = Directory::new();
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        Native::new(&store)
            .hset(b"d:before", b"a", b"cats")
            .unwrap();
        store
            .native_search_cache()
            .unwrap()
            .set_indexing_options(IndexingOptions {
                min_stem: 10,
                ..Default::default()
            })
            .unwrap();
        Native::new(&store).hset(b"d:after", b"a", b"cats").unwrap();
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert_eq!(
            index
                .query(b"cat", None)
                .unwrap()
                .iter()
                .map(|hit| hit.name)
                .collect::<Vec<_>>(),
            [b"d:before".as_slice()]
        );
        assert_eq!(index.query(b"cats", None).unwrap().len(), 2);
        let other = crate::ByteStore::new(4);
        assert_eq!(
            other
                .native_search_cache()
                .unwrap()
                .indexing_options()
                .min_stem,
            4
        );
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert_eq!(
        store
            .native_search_cache()
            .unwrap()
            .indexing_options()
            .min_stem,
        4
    );
    Native::new(&store)
        .hset(b"d:reopened", b"a", b"cats")
        .unwrap();
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(
        index
            .query(b"cat", None)
            .unwrap()
            .iter()
            .map(|hit| hit.name)
            .collect::<Vec<_>>(),
        [b"d:before".as_slice(), b"d:reopened".as_slice()]
    );
    assert_eq!(index.query(b"cats", None).unwrap().len(), 3);
}

#[test]
fn typed_json_keeps_wide_index_values_and_short_container_rendering_after_reopen() {
    use crate::native::search::document_fields;
    use crate::native::{DocumentPath, JsonFloatHint, JsonSetMode};
    let path = Directory::new();
    for reopened in [false, true] {
        let store = DurableStore::open_with_shards(&path.0, if reopened { 8 } else { 4 }).unwrap();
        if !reopened {
            schema(&store);
            let mut schema = loaded_index(&store).schema().clone();
            schema.source = DocumentKind::Json;
            schema.fields[0].source = b"$.a[0]".to_vec();
            schema.fields[0].kind = FieldKind::Numeric;
            let image = single_index_catalog(b"index", &schema, 17);
            store
                .native_search_scope(|read| {
                    Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
                })
                .unwrap();
            Native::new(&store)
                .json_set_with_hint(
                    b"d:j",
                    &DocumentPath::parse(b"$").unwrap(),
                    b"{\"a\":[0.3]}",
                    JsonSetMode::Set,
                    Some(JsonFloatHint::Fp16),
                )
                .unwrap();
        }
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert!(index.query(b"@a:[0.3 0.3]", None).unwrap().is_empty());
        let matches = index
            .query(b"@a:[0.300048828125 0.300048828125]", None)
            .unwrap();
        assert_eq!(matches.len(), 1);
        let content = store
            .native_read(b"d:j", |raw| {
                document_fields(DocumentKind::Json, raw.unwrap(), 0)
            })
            .unwrap()
            .unwrap()
            .unwrap();
        let loaded = matches[0].with_fields(&content);
        for (field, expected) in [
            (b"$".as_slice(), b"{\"a\":[0.3]}".as_slice()),
            (b"$.a", b"[0.3]"),
            (b"$.a[0]", b"0.300048828125"),
            (b"a", b"0.300048828125"),
        ] {
            assert_eq!(
                loaded.project(index.schema(), field).unwrap().as_deref(),
                Some(expected)
            );
        }
        assert_eq!(
            loaded.content_fields().unwrap().collect::<Vec<_>>(),
            vec![(b"$".as_slice(), b"{\"a\":[0.3]}".as_slice())]
        );
        assert_eq!(
            store.native_search_cache().unwrap().instance(b"index"),
            Some((0, 17))
        );
    }
}

#[test]
fn duplicate_names_and_moved_outside_bindings_survive_reopen() {
    let path = Directory::new();
    let outside = DatabaseId(1).with_key(b"outside", <[u8]>::to_vec);
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        let zero = Native::new(&store);
        let one = crate::Keyspace::select(&store, 1);
        zero.hset(b"d:same", b"a", b"zero").unwrap();
        one.hset(b"d:same", b"a", b"one").unwrap();
        one.hset(b"d:same", b"unindexed", &vec![b'x'; 100_000])
            .unwrap();
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        let hits = index.query(b"*", None).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].name, b"d:same");
        assert_eq!(hits[1].name, b"d:same");
        assert_ne!(hits[0].identity, hits[1].identity);
        assert_eq!(index.query(b"zero", None).unwrap().len(), 1);
        assert_eq!(index.query(b"one", None).unwrap().len(), 1);
        let source = DatabaseId(1).with_key(b"d:same", <[u8]>::to_vec);
        rename(&store, &[&source, &outside], |rows| {
            let row = rows[0].unwrap();
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::Put {
                        value: row.value.to_vec(),
                        expires_at: row.expires_at,
                    }
                    .into(),
                ],
                (),
            ))
        })
        .unwrap();
        assert!(store.native_search_cache().unwrap().matches(&outside));
        assert!(!store.native_search_cache().unwrap().matches(b"unrelated"));
        assert_eq!(
            store
                .put_many_borrowed_prefix(&[(b"unrelated", &hash()), (&outside, &hash())])
                .unwrap(),
            1
        );
        one.hset(b"outside", b"a", b"after").unwrap();
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert_eq!(index.query(b"one", None).unwrap().len(), 1);
        assert!(index.query(b"after", None).unwrap().is_empty());
        let key = bucket(DOCUMENT, b"index", &outside);
        store
            .native_read(&key, |raw| {
                let rows = records(raw).unwrap();
                assert_eq!(rows.len(), 1);
                assert!(
                    rows[0].projection.len() < 64,
                    "the index must not mirror unindexed source fields"
                );
                assert_eq!(rows[0].display, b"d:same");
            })
            .unwrap();
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert!(store.native_search_cache().unwrap().matches(&outside));
    assert!(!store.native_search_cache().unwrap().matches(b"unrelated"));
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(index.query(b"one", None).unwrap().len(), 1);
    assert!(index.query(b"after", None).unwrap().is_empty());
    crate::Keyspace::select(&store, 1).del(b"outside").unwrap();
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert!(index.query(b"one", None).unwrap().is_empty());
    assert_eq!(index.query(b"zero", None).unwrap().len(), 1);
    assert!(!store.native_search_cache().unwrap().matches(&outside));
}

#[test]
fn initial_scan_uses_db_zero_and_swap_moves_attachments() {
    let store = crate::ByteStore::new(4);
    Native::new(&store).hset(b"d:left", b"a", b"zero").unwrap();
    crate::Keyspace::select(&store, 1)
        .hset(b"d:right", b"a", b"one")
        .unwrap();
    schema(&store);
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(index.query(b"zero", None).unwrap().len(), 1);
    assert!(index.query(b"one", None).unwrap().is_empty());
    let moved = DatabaseId(1).with_key(b"d:left", <[u8]>::to_vec);
    store
        .native_search_scope(|read| {
            let row = read.entry(b"d:left").unwrap();
            let changes = swap_changes(
                read,
                vec![
                    (b"d:left".to_vec(), Change::Delete.into()),
                    (
                        moved.clone(),
                        Change::Put {
                            value: row.value.to_vec(),
                            expires_at: row.expires_at,
                        }
                        .into(),
                    ),
                ],
                DatabaseId(0),
                DatabaseId(1),
            )?;
            Ok((changes, ()))
        })
        .unwrap();
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    let hits = index.query(b"zero", None).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].identity, moved.as_slice());
    assert_eq!(hits[0].name, b"d:left");
    crate::Keyspace::select(&store, 1)
        .hset(b"d:left", b"a", b"after")
        .unwrap();
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert!(index.query(b"zero", None).unwrap().is_empty());
    assert_eq!(index.query(b"after", None).unwrap().len(), 1);
}

#[test]
fn escaped_names_survive_mutations_and_reopen() {
    let path = Directory::new();
    let logical = [
        b"\xffkeep".as_slice(),
        b"\xffrename",
        b"\xffdelete",
        b"\xffexpired",
    ];
    let sources: Vec<_> = logical
        .iter()
        .map(|key| DatabaseId(0).with_key(key, <[u8]>::to_vec))
        .collect();
    let renamed = DatabaseId(0).with_key(b"\xffrenamed", <[u8]>::to_vec);
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        let mut schema = loaded_index(&store).schema().clone();
        schema.prefixes = vec![vec![0xff]];
        let image = single_index_catalog(b"index", &schema, 1);
        store
            .native_search_scope(|read| {
                Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
            })
            .unwrap();
        for source in &sources {
            Native::new(&store).hset(source, b"a", b"value").unwrap();
        }
    }
    {
        let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert_eq!(index.query(b"value", None).unwrap().len(), 4);
        Native::new(&store)
            .hset(&sources[0], b"unindexed", b"changed")
            .unwrap();
        assert_eq!(sequence(&store, &sources[0]), Some(1));
        rename(&store, &[&sources[1], &renamed], |rows| {
            let row = rows[0].unwrap();
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::Put {
                        value: row.value.to_vec(),
                        expires_at: row.expires_at,
                    }
                    .into(),
                ],
                (),
            ))
        })
        .unwrap();
        assert_eq!(sequence(&store, &renamed), Some(2));
        Native::new(&store).del(&sources[2]).unwrap();
        store
            .native_search_scope(|_| Ok((vec![(sources[3].clone(), Change::Delete.into())], ())))
            .unwrap();
        store
            .native_search_scope(|read| {
                Ok((collect_garbage(read, &sources[3..], wall_millis())?, ()))
            })
            .unwrap();
        for key in logical {
            assert!(
                store
                    .native_read(&bucket(DOCUMENT, b"index", key), |raw| raw.is_none())
                    .unwrap()
            );
        }
    }
    let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    let hits = index.query(b"value", None).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].identity, sources[0]);
    assert_eq!(hits[1].identity, renamed);
    assert_eq!(hits[1].name, b"\xffrenamed");
    Native::new(&store)
        .hset(&sources[0], b"a", b"replacement")
        .unwrap();
    assert_eq!(sequence(&store, &sources[0]), Some(5));
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(index.query(b"replacement", None).unwrap().len(), 1);
    assert_eq!(index.query(b"value", None).unwrap().len(), 1);
}

#[test]
fn moving_retires_only_the_source_posting_and_recovery_keeps_the_destination_unindexed() {
    let path = Directory::new();
    let source = DatabaseId(1).with_key(b"d:moved", <[u8]>::to_vec);
    let destination = DatabaseId(2).with_key(b"d:moved", <[u8]>::to_vec);
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        Native::new(&store).hset(b"d:moved", b"a", b"base").unwrap();
        Native::new(&store).hset(&source, b"a", b"moved").unwrap();
        assert_eq!(sequence(&store, b"d:moved"), Some(1));
        assert_eq!(sequence(&store, &source), Some(2));
        move_between(&store, &[&source, &destination], |rows| {
            let row = rows[0].unwrap();
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::Put {
                        value: row.value.to_vec(),
                        expires_at: row.expires_at,
                    }
                    .into(),
                ],
                (),
            ))
        })
        .unwrap();
        assert_eq!(sequence(&store, &source), None);
        assert_eq!(sequence(&store, &destination), None);
        assert_eq!(sequence(&store, b"d:moved"), Some(1));
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert_eq!(sequence(&store, &source), None);
    assert_eq!(sequence(&store, &destination), None);
    assert_eq!(
        Native::new(&store).hget(&destination, b"a").unwrap(),
        Some(b"moved".to_vec())
    );
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(index.query(b"base", None).unwrap().len(), 1);
    assert!(index.query(b"moved", None).unwrap().is_empty());
    Native::new(&store)
        .hset(&destination, b"unindexed", b"write")
        .unwrap();
    assert_eq!(sequence(&store, &destination), Some(3));
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(index.query(b"moved", None).unwrap().len(), 1);
}

#[test]
fn catalog_publication_order_cannot_hide_a_moved_binding() {
    for (previous_prefix, prefix, display, logical) in [
        (
            None,
            b"d:".as_slice(),
            b"d:old".as_slice(),
            b"outside".as_slice(),
        ),
        (Some(b"outside".as_slice()), b"d:", b"d:old", b"outside"),
        (Some(b"d:".as_slice()), b"x:", b"x:old", b"d:outside"),
    ] {
        let store = crate::ByteStore::new(4);
        let template = crate::ByteStore::new(4);
        schema(&template);
        let mut definition = loaded_index(&template).schema().clone();
        if let Some(previous) = previous_prefix {
            definition.prefixes = vec![previous.to_vec()];
            let image = single_index_catalog(b"index", &definition, 1);
            store
                .native_search_scope(|read| {
                    Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
                })
                .unwrap();
        }
        definition.prefixes = vec![prefix.to_vec()];
        let image = single_index_catalog(b"index", &definition, 1);
        let source = DatabaseId(1).with_key(logical, <[u8]>::to_vec);
        let raw = hash();
        let record = Record {
            index: b"index".to_vec(),
            document: source.clone(),
            display: display.to_vec(),
            projection: projection::posting(
                &definition,
                &source,
                projection::Source::Encoded(&raw),
                wall_millis(),
                Default::default(),
            )
            .unwrap(),
            sequence: 1,
        };
        // A transaction may create/replace a schema and rename its new document
        // before one frame publishes both the catalog and its moved attachment.
        store
            .native_search_scope(|_| {
                Ok((
                    vec![
                        (source.clone(), Change::set(raw).into()),
                        (
                            bucket(DOCUMENT, b"index", &source).to_vec(),
                            encode(&[record])?.into(),
                        ),
                        (CATALOG.to_vec(), Change::set(image).into()),
                    ],
                    (),
                ))
            })
            .unwrap();
        assert!(store.search_cache().matches(&source));
        let db = Native::new(&store);
        db.set(&source, b"string").unwrap();
        db.del(&source).unwrap();
        db.hset(&source, b"a", b"replacement").unwrap();
        assert_eq!(sequence(&store, &source), None);
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert!(index.query(b"*", None).unwrap().is_empty());
    }
}

#[test]
fn phonetic_threshold_is_committed_with_each_projection_across_reopen() {
    let path = Directory::new();
    {
        let store = DurableStore::open_with_shards(&path.0, 4).unwrap();
        schema(&store);
        let mut definition = loaded_index(&store).schema().clone();
        definition.fields[0].options.phonetic = true;
        let image = single_index_catalog(b"index", &definition, 1);
        store
            .native_search_scope(|read| {
                Ok((catalog_changes(read, Some(&image), Default::default())?, ()))
            })
            .unwrap();
        Native::new(&store)
            .hset(b"d:before", b"a", b"john")
            .unwrap();
        store
            .native_search_cache()
            .unwrap()
            .set_indexing_options(IndexingOptions {
                min_phonetic: 10,
                ..Default::default()
            })
            .unwrap();
        Native::new(&store).hset(b"d:after", b"a", b"john").unwrap();
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert_eq!(
            index
                .query(b"jon", None)
                .unwrap()
                .iter()
                .map(|hit| hit.name)
                .collect::<Vec<_>>(),
            [b"d:before".as_slice()]
        );
        assert_eq!(index.query(b"john", None).unwrap().len(), 2);
        assert_eq!(
            crate::ByteStore::new(4)
                .native_search_cache()
                .unwrap()
                .indexing_options()
                .min_phonetic,
            3
        );
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert_eq!(
        store
            .native_search_cache()
            .unwrap()
            .indexing_options()
            .min_phonetic,
        3
    );
    Native::new(&store)
        .hset(b"d:reopened", b"a", b"john")
        .unwrap();
    let mut index = loaded_index(&store);
    index
        .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
        .unwrap();
    assert_eq!(
        index
            .query(b"jon", None)
            .unwrap()
            .iter()
            .map(|hit| hit.name)
            .collect::<Vec<_>>(),
        [b"d:before".as_slice(), b"d:reopened".as_slice()]
    );
    assert_eq!(index.query(b"john", None).unwrap().len(), 3);
}

#[test]
fn transaction_patch_updates_document_projections_and_type_transitions() {
    for scoped in [false, true] {
        let store = crate::ByteStore::new(4);
        schema(&store);
        let native = Native::new(&store);
        native.hset(b"d:patched", b"a", b"value").unwrap();
        native.set_no_evict(b"d:patched", true).unwrap();
        let apply = |offset: usize, bytes: &[u8]| {
            let prepare = |row: EntryRef<'_, [u8]>| {
                let mut patch = crate::BytePatch::new(row.value.len());
                patch.replace(offset, bytes).unwrap();
                TransactionEdit::Patch {
                    patch,
                    access: Default::default(),
                }
            };
            if scoped {
                store
                    .native_search_scope(|read| {
                        let changes = scope_changes(
                            read,
                            vec![(
                                b"d:patched".to_vec(),
                                prepare(read.entry(b"d:patched").unwrap()),
                            )],
                            store.native_time_millis(),
                            &[b"d:patched"],
                            Default::default(),
                        )?;
                        Ok((changes, ()))
                    })
                    .unwrap();
            } else {
                transaction(&store, &[b"d:patched"], |rows| {
                    Ok((vec![prepare(rows[0].unwrap())], ()))
                })
                .unwrap();
            }
        };
        let offset = store.read(b"d:patched", |row| {
            row.unwrap()
                .windows(5)
                .position(|value| value == b"value")
                .unwrap()
        });
        apply(offset, b"other");
        let mut index = loaded_index(&store);
        index
            .refresh(|stamps, visit| store.index_snapshot(stamps, visit))
            .unwrap();
        assert!(index.query(b"value", None).unwrap().is_empty());
        assert_eq!(index.query(b"other", None).unwrap().len(), 1);
        // A type prefix edit must remove and subsequently recreate projection
        // rows, even though the physical extent never changes.
        apply(0, b"P");
        assert_eq!(sequence(&store, b"d:patched"), None);
        apply(0, &[0xff]);
        assert!(sequence(&store, b"d:patched").is_some());
        assert_eq!(
            native.hget(b"d:patched", b"a").unwrap(),
            Some(b"other".to_vec())
        );
        assert_eq!(native.no_evict(b"d:patched").unwrap(), Some(true));
    }
}

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
#[test]
fn bulk_vectors_follow_sparse_commit_order_and_release_snapshot_memory() {
    use crate::native::search::{Algorithm, Knn, Metric, Precision, SearchIndex, VectorField};
    let store = crate::ByteStore::new(8);
    schema_with(
        &store,
        FieldKind::Vector(VectorField {
            algorithm: Algorithm::Hnsw,
            precision: Precision::Float32,
            metric: Metric::L2,
            dim: 2,
            m: 16,
            ef_search: 32,
            ef_build: 64,
            training: None,
        }),
    );
    // The sequence belongs to the posting, not to its position in a shard.
    let native = Native::new(&store);
    for (key, sequence, x) in [
        (b"d:a", u64::MAX, 3f32),
        (b"d:b", 32_768, 2.),
        (b"d:c", 32_767, 1.),
        (b"d:d", 32_769, 2.),
    ] {
        native
            .hset(key, b"a", &[x.to_le_bytes(), [0; 4]].concat())
            .unwrap();
        let posting = bucket(DOCUMENT, b"index", key);
        let mut rows = records(store.get_owned(&posting).as_deref()).unwrap();
        rows.iter_mut()
            .find(|r| r.document == key)
            .unwrap()
            .sequence = sequence;
        let Change::Put { value, .. } = encode(&rows).unwrap() else {
            unreachable!()
        };
        store.set(&posting, &value);
    }
    let mut index =
        SearchIndex::with_content_loader(loaded_index(&store).schema().clone()).unwrap();
    let base = store.memory_usage().allocated_bytes;
    index
        .refresh_in(Some(store.search_cache()), |s, visit| {
            store.index_snapshot(s, visit)
        })
        .unwrap();
    let hits = index
        .query(
            b"*",
            Some(Knn {
                field: b"a",
                blob: &[0; 8],
                count: 4,
                ef: None,
                range: None,
            }),
        )
        .unwrap();
    assert_eq!(
        hits.iter().map(|h| h.sequence).collect::<Vec<_>>(),
        [32_767, 32_768, 32_769, u64::MAX]
    );
    assert_eq!(
        store.memory_usage().allocated_bytes,
        base + index.data.memory.bytes
    );
    drop(index);
    assert_eq!(store.memory_usage().allocated_bytes, base);
}

#[cfg(all(feature = "disk", any(unix, windows), target_pointer_width = "64"))]
#[test]
fn disk_search_resolves_compact_vector_postings_after_reopen() -> io::Result<()> {
    use crate::native::search::{Algorithm, Knn, Metric, Precision, VectorField};

    let dir = Directory::new();
    let blob = [1f32.to_le_bytes(); 16].concat();
    let key = b"d:owner";
    {
        let store = crate::DiskStore::open(&dir.0)?;
        schema_with(
            &store,
            FieldKind::Vector(VectorField {
                algorithm: Algorithm::Flat,
                precision: Precision::Float32,
                metric: Metric::L2,
                dim: 16,
                m: 16,
                ef_search: 32,
                ef_build: 64,
                training: None,
            }),
        );
        Native::new(&store).hset(key, b"a", &blob)?;
        store.native_read(&bucket(DOCUMENT, b"index", key), |raw| {
            assert!(projection::is_reference(
                &records(raw).unwrap()[0].projection
            ));
        })?;
        store.compact()?;
    }
    let store = crate::DiskStore::open_tiered(&dir.0, 4096)?;
    let mut index = loaded_index(&store);
    let cached = store.cached_bytes();
    index.refresh(|stamps, visit| store.index_snapshot(stamps, visit))?;
    assert_eq!(store.cached_bytes(), cached);
    let hits = index.query(
        b"*",
        Some(Knn {
            field: b"a",
            blob: &blob,
            count: 1,
            ef: None,
            range: None,
        }),
    )?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, key);
    assert_eq!(hits[0].distance, Some(0.0));
    Ok(())
}

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
#[test]
fn single_vector_posting_borrows_only_the_committed_hash_field() {
    use crate::native::search::{Algorithm, Metric, Precision, SearchIndex, VectorField};
    let store = crate::ByteStore::new(8);
    let native = Native::new(&store);
    let key = b"d:owner";
    let vector = [1f32.to_le_bytes(); 100].concat();
    native.hset(key, b"a", &vector).unwrap();
    schema_with(
        &store,
        FieldKind::Vector(VectorField {
            algorithm: Algorithm::Hnsw,
            precision: Precision::Float32,
            metric: Metric::Cosine,
            dim: 100,
            m: 16,
            ef_search: 32,
            ef_build: 64,
            training: None,
        }),
    );
    let posting = bucket(DOCUMENT, b"index", key);
    let compact = store.get_owned(&posting).unwrap();
    assert!(compact.len() < vector.len());
    assert_eq!(
        compact
            .windows(key.len())
            .filter(|window| *window == key)
            .count(),
        1
    );
    let mut bindings = records(Some(&compact)).unwrap();
    assert_eq!(bindings[0].display, key);
    // An explicit empty alias must remain distinct from an omitted name.
    bindings[0].display.clear();
    let Change::Put { value, .. } = encode(&bindings).unwrap() else {
        panic!()
    };
    assert!(records(Some(&value)).unwrap()[0].display.is_empty());
    store
        .configure_access(crate::AccessConfig {
            mode: crate::AccessMode::Lfu,
            lfu_log_factor: 0,
            ..Default::default()
        })
        .unwrap();
    let frequency = store.key_memory(key).unwrap().frequency;
    let mut embedded = loaded_index(&store);
    let mut hosted = SearchIndex::with_content_loader(embedded.schema().clone()).unwrap();
    let refresh = |index: &mut SearchIndex| {
        index
            .refresh(|s, visit| store.index_snapshot(s, visit))
            .unwrap()
    };
    refresh(&mut embedded);
    refresh(&mut hosted);
    assert_eq!(store.key_memory(key).unwrap().frequency, frequency);
    assert!(store.get_owned(key).is_some());
    assert!(store.key_memory(key).unwrap().frequency > frequency);
    assert_eq!(embedded.query(b"*", None).unwrap()[0].fields[0].1, vector);
    assert!(hosted.query(b"*", None).unwrap()[0].fields.is_empty());
    assert!(hosted.statistics().document_bytes < embedded.statistics().document_bytes);
    hosted.enable_document_lookup().unwrap();
    let (identity, doc) = hosted.data.docs.get_key_value(key.as_slice()).unwrap();
    assert!(doc.extras.is_none());
    let id = doc.order;
    assert!(std::sync::Arc::ptr_eq(
        identity,
        &hosted.data.sequences.as_ref().unwrap()[&id]
    ));
    assert_eq!(hosted.document_by_sequence(id).unwrap().name, key);
    native.hset(key, b"other", b"unchanged").unwrap();
    assert_eq!(store.get_owned(&posting).unwrap(), compact);
    let changed = [2f32.to_le_bytes(); 100].concat();
    native.hset(key, b"a", &changed).unwrap();
    refresh(&mut embedded);
    assert_eq!(embedded.query(b"*", None).unwrap()[0].fields[0].1, changed);

    // Moving the binding out of the indexed database must freeze its
    // projection before DB 0 loses ownership of the HASH.
    let moved = DatabaseId(1).with_key(key, <[u8]>::to_vec);
    store
        .native_search_scope(|read| {
            let raw = read.entry(key).unwrap().value.to_vec();
            let edits = vec![
                (key.to_vec(), Change::Delete.into()),
                (moved.clone(), Change::set(raw).into()),
            ];
            Ok((swap_changes(read, edits, DatabaseId(0), DatabaseId(1))?, ()))
        })
        .unwrap();
    let frozen = store
        .get_owned(&bucket(DOCUMENT, b"index", &moved))
        .unwrap();
    assert!(frozen.windows(changed.len()).any(|bytes| bytes == changed));
    refresh(&mut embedded);
    let hits = embedded.query(b"*", None).unwrap();
    assert_eq!(hits[0].identity, moved);
    assert_eq!(hits[0].fields[0].1, changed);
    refresh(&mut hosted);
    assert!(hosted.document_by_sequence(id).is_none());
    let moved_hit = hosted.query(b"*", None).unwrap();
    assert_eq!(moved_hit[0].name, key);
    assert_eq!(moved_hit[0].identity, moved);
}

#[cfg(target_os = "linux")]
#[test]
fn first_catalog_published_while_a_prefix_waits_stops_the_raw_put() {
    let source = crate::ByteStore::new(1);
    schema(&source);
    let catalog = source.get_owned(CATALOG).unwrap();
    let store = crate::ByteStore::new(1);
    let table = store.write_table(0);
    let guard = table.read();
    let key = b"d:doc".as_slice();
    let value = hash();
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            store.put_many_borrowed_prefix(&[(key, &value)], |_, _| panic!("indexed put admitted"))
        });
        // A queued writer excludes new shared guards. Publish the same first
        // catalog image while this source is still inaccessible to that writer.
        let start = std::time::Instant::now();
        while table.try_read().is_some() {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::yield_now();
        }
        store.search_cache().publish(Some(&catalog));
        drop(guard);
        assert_eq!(writer.join().unwrap().unwrap(), 0);
        assert!(!store.contains_key(key));
    });

    let dir = Directory::new();
    let db = WriteStore::open_with_shards(&dir.0, 1).unwrap();
    schema(&db);
    assert_eq!(db.put_many_borrowed_prefix(&[(key, &value)]).unwrap(), 0);
    db.put(key, &value, None).unwrap();
    let id = sequence(&db, key).unwrap();
    drop(db);
    let db = WriteStore::open_with_shards(&dir.0, 1).unwrap();
    assert_eq!(sequence(&db, key), Some(id));
}
