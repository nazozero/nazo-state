//! The fixture is Redis FUNCTION2 framing, not an alternate Lua validator.
use super::*;
use crate::engine::{Engine, Persisted};
use nazo_state::{ByteStore, SnapshotEntry, native::NativeBackend};
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};

const FUNCTION_KEY: &[u8] = b"\xffFN";
const SOURCE: &[u8] = b"#!lua name=kept\nredis.register_function('kept', function() return 7 end)";

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-lua-capability-{}",
            crate::replication::primary::id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn records(source: &[u8]) -> Vec<u8> {
    let mut body = vec![245];
    string_out(&mut body, source);
    body
}
fn payload(source: &[u8]) -> Vec<u8> {
    dump(&records(source))
}
fn image(source: &[u8]) -> Vec<u8> {
    let mut out = b"REDIS0017".to_vec();
    out.push(0);
    string_out(&mut out, b"incoming");
    string_out(&mut out, b"before-function");
    out.extend_from_slice(&records(source));
    out.push(255);
    out.extend_from_slice(&crc64(&out).to_le_bytes());
    out
}
type Row = Option<(Vec<u8>, Option<Instant>, bool)>;
fn rows(store: &impl NativeBackend) -> Vec<Row> {
    store
        .native_transaction(&[b"old", FUNCTION_KEY, b"incoming"], |rows| {
            Ok((
                rows.iter().map(|_| Change::Keep.into()).collect(),
                rows.iter()
                    .map(|row| {
                        row.map(|entry| (entry.value.to_vec(), entry.expires_at, entry.no_evict))
                    })
                    .collect(),
            ))
        })
        .unwrap()
}
fn installation(store: &impl NativeBackend, engine: &impl Engine) {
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
                    key: FUNCTION_KEY.to_vec(),
                    value: payload(SOURCE),
                    expires_at: None,
                    no_evict: false,
                },
            ],
            || {},
        )
        .unwrap();
    let before = rows(store);
    let published = Cell::new(0);
    let publish = || published.set(published.get() + 1);
    // Checksums and framing alone cannot validate library source. Even full
    // Lua must reject this image before the ordinary prefix row is published.
    assert!(
        install(
            engine,
            &image(b"#!lua name=bad\nthis_is_not_a_function()"),
            Default::default(),
            publish
        )
        .is_err()
    );
    assert_eq!(published.get(), 0);
    assert_eq!(rows(store), before);
    let result = install(engine, &image(SOURCE), Default::default(), publish);
    if cfg!(feature = "lua") {
        assert_eq!(result.unwrap(), 0);
        assert_eq!(published.get(), 1);
        assert_eq!(
            rows(store),
            vec![
                None,
                Some((payload(SOURCE), None, false)),
                Some((b"before-function".to_vec(), None, false))
            ]
        );
    } else {
        assert!(result.unwrap_err().to_string().contains("Lua capability"));
        assert_eq!(published.get(), 0);
        assert_eq!(
            rows(store),
            before,
            "disabled VM import changed bytes/deadline/NOEVICT/catalog"
        );
    }
}
fn recovered(store: &impl NativeBackend) {
    let actual = rows(store);
    assert_eq!(actual[1], Some((payload(SOURCE), None, false)));
    if cfg!(feature = "lua") {
        assert!(actual[0].is_none());
        assert_eq!(actual[2], Some((b"before-function".to_vec(), None, false)));
    } else {
        let old = actual[0].as_ref().unwrap();
        assert_eq!(old.0, b"unchanged");
        assert!(old.1.is_some_and(|at| at > Instant::now()));
        assert!(old.2);
        assert!(actual[2].is_none());
    }
}
#[test]
fn lua_capability_import_validates_before_memory_and_wal_publication() {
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
fn exported(store: &impl NativeBackend, engine: &impl Engine, source: &[u8]) {
    engine
        .replace_snapshot_with_publish(
            vec![SnapshotEntry {
                key: FUNCTION_KEY.to_vec(),
                value: payload(source),
                expires_at: None,
                no_evict: false,
            }],
            || {},
        )
        .unwrap();
    // An ordinary native write must not invoke the VM or erase opaque function
    // metadata, even if the library cannot execute in this build.
    store
        .native_update(b"ordinary", |_| (Change::set(b"kept".to_vec()), ()))
        .unwrap();
    let before = rows(store);
    let out = engine
        .command_scope(|read| Ok((vec![], crate::replication::primary::State::snapshot(read))))
        .unwrap()
        .unwrap();
    assert_eq!(rows(store), before);
    assert!(out.starts_with(&[b"REDIS0017".as_slice(), records(source).as_slice()].concat()));
    assert_eq!(
        u64::from_le_bytes(out[out.len() - 8..].try_into().unwrap()),
        crc64(&out[..out.len() - 8])
    );
}
#[test]
fn lua_capability_native_function_metadata_survives_export_and_reopen_without_vm_validation() {
    // Export has always checked the data format rather than executing Lua.
    // Keep this distinction even for well-framed source with a load-time error.
    let opaque = b"#!lua name=kept\nnot_valid_lua_at_load_time()";
    let memory = ByteStore::new(4);
    exported(&memory, &memory, opaque);
    macro_rules! durable {
        ($sync:literal) => {{
            let directory = Directory::new();
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
                exported(&store, &Persisted::borrowed(&store), opaque);
            }
            let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
            assert_eq!(rows(&store)[1], Some((payload(opaque), None, false)));
            let out = Persisted::borrowed(&store)
                .command_scope(|read| {
                    Ok((vec![], crate::replication::primary::State::snapshot(read)))
                })
                .unwrap()
                .unwrap();
            assert!(
                out.starts_with(&[b"REDIS0017".as_slice(), records(opaque).as_slice()].concat())
            );
        }};
    }
    durable!(false);
    durable!(true);
}
