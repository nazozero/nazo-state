//! Independent wire fixtures exercise codec absence before physical publication.
//! Neither the incoming RDB nor its native null value needs the JSON library.
use super::*;
use crate::engine::{Engine, Persisted};
use crate::replication::primary::State;
use nazo_state::{ByteStore, SnapshotEntry, native::NativeBackend};
use std::{
    cell::Cell,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const NATIVE_NULL: &[u8] = b"\xffjnull";
const MODULE: u64 = 0x45e2_5238_df91_2c00;
const CATALOG: &[u8] = b"opaque catalog must survive a rejected import";
static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-json-rdb-capability-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn null_object(version: u64) -> Vec<u8> {
    let mut out = vec![7];
    len(&mut out, MODULE | version);
    match version {
        0 => {
            len(&mut out, 2);
            len(&mut out, 1);
        }
        2 | 3 => {
            len(&mut out, 5);
            string_out(&mut out, b"null");
            if version == 2 {
                len(&mut out, 2);
                len(&mut out, 0);
            }
        }
        4 => {
            len(&mut out, 5);
            string_out(&mut out, &[0xf6]);
        }
        _ => unreachable!(),
    }
    len(&mut out, 0);
    out
}

fn image(version: u64, malformed_tail: bool) -> Vec<u8> {
    let mut raw = b"REDIS0017".to_vec();
    // Successfully decode an ordinary row first. A later unsupported module
    // must still reject the complete image without replacing any live key.
    raw.push(0);
    string_out(&mut raw, b"ordinary");
    string_out(&mut raw, b"incoming");
    let object = null_object(version);
    raw.push(object[0]);
    string_out(&mut raw, b"document");
    raw.extend_from_slice(&object[1..]);
    raw.push(if malformed_tail { 241 } else { 255 });
    raw.extend_from_slice(&crc64(&raw).to_le_bytes());
    raw
}

#[test]
fn json_capability_rdb_legacy_and_cbor_families_share_the_same_compile_boundary() {
    for version in [0, 2, 3, 4] {
        let decoded = restored_object(
            &null_object(version),
            17,
            Default::default(),
            Default::default(),
        );
        if cfg!(feature = "json") {
            assert_eq!(decoded.unwrap(), NATIVE_NULL);
        } else {
            assert!(
                decoded.is_err(),
                "uncompiled JSON codec accepted RDB version {version}"
            );
        }
    }
    let encoded = object(NATIVE_NULL);
    if cfg!(feature = "json") {
        let encoded = encoded.unwrap();
        assert_eq!(encoded, null_object(4));
        assert_eq!(
            restored_object(&encoded, 17, Default::default(), Default::default()).unwrap(),
            NATIVE_NULL
        );
    } else {
        assert!(
            encoded
                .unwrap_err()
                .to_string()
                .contains("RDB encoding of ReJSON-RL is unavailable")
        );
    }
}

type Row = Option<(Vec<u8>, Option<Instant>, bool)>;
fn rows(store: &impl NativeBackend) -> Vec<Row> {
    store
        .native_transaction(
            &[
                b"old",
                nazo_state::native::catalog::SEARCH,
                b"ordinary",
                b"document",
            ],
            |rows| {
                Ok((
                    rows.iter().map(|_| Change::Keep.into()).collect(),
                    rows.iter()
                        .map(|row| {
                            row.map(|entry| {
                                (entry.value.to_vec(), entry.expires_at, entry.no_evict)
                            })
                        })
                        .collect(),
                ))
            },
        )
        .unwrap()
}

fn installation(store: &impl NativeBackend, engine: &impl Engine) {
    for version in [0, 2, 3, 4] {
        engine
            .replace_snapshot_with_publish(
                vec![
                    SnapshotEntry {
                        key: b"old".to_vec(),
                        value: b"unchanged".to_vec(),
                        expires_at: Some(Instant::now() + Duration::from_secs(3600)),
                        no_evict: true,
                    },
                    SnapshotEntry {
                        key: nazo_state::native::catalog::SEARCH.to_vec(),
                        value: CATALOG.to_vec(),
                        expires_at: None,
                        no_evict: false,
                    },
                ],
                || {},
            )
            .unwrap();
        let before = rows(store);
        let called = Cell::new(0);
        let publish = || called.set(called.get() + 1);
        assert!(install(engine, &image(version, true), Default::default(), publish).is_err());
        assert_eq!(called.get(), 0);
        assert_eq!(rows(store), before);
        let result = install(engine, &image(version, false), Default::default(), publish);
        if cfg!(feature = "json") {
            assert_eq!(result.unwrap(), 0);
            assert_eq!(called.get(), 1);
            assert_eq!(
                rows(store),
                vec![
                    None,
                    None,
                    Some((b"incoming".to_vec(), None, false)),
                    Some((NATIVE_NULL.to_vec(), None, false))
                ]
            );
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("Unsupported Redis module data type")
            );
            assert_eq!(called.get(), 0);
            assert_eq!(
                rows(store),
                before,
                "failed import changed bytes, exact deadline, NOEVICT or catalog"
            );
        }
    }
}

fn recovered(store: &impl NativeBackend) {
    let rows = rows(store);
    if cfg!(feature = "json") {
        assert_eq!(
            rows,
            vec![
                None,
                None,
                Some((b"incoming".to_vec(), None, false)),
                Some((NATIVE_NULL.to_vec(), None, false))
            ]
        );
    } else {
        let old = rows[0].as_ref().unwrap();
        assert_eq!(old.0, b"unchanged");
        assert!(old.1.is_some_and(|deadline| deadline > Instant::now()));
        assert!(old.2);
        assert_eq!(rows[1], Some((CATALOG.to_vec(), None, false)));
        assert!(rows[2].is_none() && rows[3].is_none());
    }
}

#[test]
fn json_capability_whole_image_validation_precedes_memory_and_wal_publication() {
    let memory = ByteStore::new(4);
    installation(&memory, &memory);
    macro_rules! durable {
        ($sync:literal) => {{
            let directory = Directory::new();
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
                installation(&store, &Persisted::borrowed(&store));
            }
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
                recovered(&store);
                store.checkpoint().unwrap();
            }
            let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
            recovered(&store);
        }};
    }
    durable!(false);
    durable!(true);
}

#[test]
fn json_capability_snapshot_export_rejects_opaque_documents_without_changing_them() {
    let store = ByteStore::new(4);
    let deadline = Instant::now() + Duration::from_secs(3600);
    store
        .replace_snapshot(vec![SnapshotEntry {
            key: b"document".to_vec(),
            value: NATIVE_NULL.to_vec(),
            expires_at: Some(deadline),
            no_evict: true,
        }])
        .unwrap();
    let before = rows(&store);
    let output = store
        .transaction_scope(|read| Ok((vec![], State::snapshot(read))))
        .unwrap();
    assert_eq!(rows(&store), before);
    if cfg!(feature = "json") {
        let (image, protected, _) = decode(
            &output.unwrap(),
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .unwrap();
        assert!(
            matches!(image.get(b"document".as_slice()), Some(Change::Put { value, expires_at: Some(_) }) if value == NATIVE_NULL)
        );
        assert!(protected.contains(b"document".as_slice()));
    } else {
        assert!(
            output
                .unwrap_err()
                .to_string()
                .contains("RDB encoding of ReJSON-RL is unavailable")
        );
    }
}
