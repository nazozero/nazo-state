use super::*;
use crate::native::search::{Field, FieldKind};
use crate::{DurableStore, WriteStore, native::Native};
use std::{path::PathBuf, time::SystemTime};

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
    let schema = Schema {
        identity: b"index".to_vec(),
        language: "english".into(),
        stopwords: Vec::new(),
        models: BTreeMap::new(),
        synonyms: Vec::new(),
        source: DocumentKind::Hash,
        prefixes: vec![b"d:".to_vec()],
        fields: vec![Field {
            source: b"a".to_vec(),
            name: b"a".to_vec(),
            kind: FieldKind::Text,
            options: Default::default(),
        }],
    };
    let image = serde_json::to_vec(&(
        vec![(b"index".to_vec(), schema)],
        Vec::<(Vec<u8>, Vec<u8>)>::new(),
        Vec::<(Vec<u8>, Vec<Vec<u8>>)>::new(),
    ))
    .unwrap();
    backend
        .native_search_scope(|read| Ok((catalog_changes(read, Some(&image))?, ())))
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
                        (b"d:right".to_vec(), Change::set(raw.clone()).into()),
                    ],
                    store.native_time_millis(),
                )?;
                Ok((changes, ()))
            })
            .unwrap();
        assert_eq!(sequence(&store, b"d:left"), Some(1));
        assert_eq!(sequence(&store, b"d:right"), None);
    }
    let store = DurableStore::open_with_shards(&path.0, 8).unwrap();
    assert_eq!(sequence(&store, b"d:left"), Some(1));
    assert_eq!(sequence(&store, b"d:right"), None);
    assert!(store.read(b"d:left", |raw| raw.is_none()).unwrap());
    assert!(store.read(b"d:right", |raw| raw.is_some()).unwrap());
}
