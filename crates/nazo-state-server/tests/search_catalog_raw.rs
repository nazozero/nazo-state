//! A common public oracle for service Search OFF, with core Search either OFF
//! or enabled by Cargo feature unification. Raw byte imports remain raw; the
//! service must observe their physical catalog ownership before a source edit.
#![cfg(not(feature = "search"))]

use nazo_state::{
    ByteStore, Change, DatabaseId, PersistentStore, SnapshotEntry, TransactionEdit,
    native::NativeBackend,
};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

// Literals keep the oracle independent of the new ownership helper/API internals.
const FT: &[u8] = b"\xffFT";
const FD: &[u8] = b"\xffFDabcde";
const VALID: &[u8] = b"[[],[],[],1]";
const INVALID: &[u8] = b"{future catalog image}";
const JSON: &[u8] = b"\xffj{\"n\":3}";
type Row = Option<(Vec<u8>, Option<Instant>, bool)>;

fn physical(key: &[u8]) -> Vec<u8> {
    DatabaseId(0).with_key(key, <[u8]>::to_vec)
}

fn row(store: &impl NativeBackend, key: &[u8]) -> Row {
    store
        .native_entry(key, |entry| {
            entry.map(|entry| (entry.value.to_vec(), entry.expires_at, entry.no_evict))
        })
        .unwrap()
}

fn seed(store: &impl NativeBackend) {
    let native = nazo_state::Keyspace::select(store, 0);
    native.hset(b"doc", b"field", b"before").unwrap();
    native.set(b"ordinary", b"original").unwrap();
    let at = Some(Instant::now() + Duration::from_secs(3600));
    store
        .native_transaction(&[&physical(b"doc"), &physical(b"json")], |_| {
            Ok((
                vec![
                    TransactionEdit::Metadata {
                        expires_at: at,
                        no_evict: true,
                    },
                    TransactionEdit::Put {
                        value: JSON.to_vec(),
                        expires_at: at,
                        no_evict: true,
                        access: Default::default(),
                    },
                ],
                (),
            ))
        })
        .unwrap();
}

fn protected(store: &impl NativeBackend, runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    assert!(store.native_opaque_search_catalog());
    let before = [b"doc".as_slice(), b"json", b"ordinary"].map(|key| row(store, &physical(key)));
    let catalog = row(store, FT);
    let mut client = runtime.connect(version);
    for command in [
        &[b"HSET".as_slice(), b"doc", b"field", b"after"][..],
        &[b"HSET", b"new-doc", b"field", b"after"],
        &[b"SET", b"doc", b"after"],
        &[b"SET", b"json", b"after"],
        &[b"MSET", b"ordinary", b"partial", b"doc", b"after"],
    ] {
        let reply = client.command(command).unwrap();
        assert!(
            reply.starts_with(b"-ERR search capability required"),
            "{command:?}: {reply:?}"
        );
        assert_eq!(
            [b"doc".as_slice(), b"json", b"ordinary"].map(|key| row(store, &physical(key))),
            before,
            "{command:?} changed a source, TTL, no-evict flag, or batch prefix"
        );
        assert_eq!(row(store, FT), catalog);
        assert!(row(store, &physical(b"new-doc")).is_none());
    }
    // A failed predicate remains a no-op and the database stays writable.
    assert_eq!(
        client.command(&[b"SET", b"doc", b"unused", b"NX"]).unwrap(),
        if version == RespVersion::Resp2 {
            b"$-1\r\n".as_slice()
        } else {
            b"_\r\n".as_slice()
        }
    );
    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert_eq!(
        client.command(&[b"SET", b"ordinary", b"allowed"]).unwrap(),
        b"+OK\r\n"
    );
}

fn unprotected(store: &impl NativeBackend, runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    assert!(!store.native_opaque_search_catalog());
    let mut client = runtime.connect(version);
    assert_eq!(
        client
            .command(&[b"HSET", b"doc", b"field", b"after"])
            .unwrap(),
        b":0\r\n"
    );
    assert_eq!(
        client.command(&[b"SET", b"json", b"allowed"]).unwrap(),
        b"+OK\r\n"
    );
}

#[test]
fn search_capability_raw_memory_exchange_replace_and_delete() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        // Empty/compact/heap payloads exercise malformed and valid catalogs;
        // ownership follows Some(bytes), including Some(empty).
        for catalog in [Vec::new(), VALID.to_vec(), vec![b'?'; 512]] {
            for owned in [false, true] {
                for removal in 0..5 {
                    let store = ByteStore::new(4);
                    seed(&store);
                    let runtime = EmbeddedCommands::memory(&store);
                    let previous = if owned {
                        store.insert_bytes(FT, catalog.clone())
                    } else {
                        store.insert(FT, &catalog)
                    };
                    assert!(previous.is_none());
                    assert_eq!(row(&store, FT).unwrap().0, catalog);
                    protected(&store, &runtime, version);
                    for next in [VALID, INVALID, VALID] {
                        assert!(store.replace_if_present(FT, next));
                        assert_eq!(row(&store, FT).unwrap().0, next);
                        protected(&store, &runtime, version);
                    }
                    let before = row(&store, FT);
                    assert!(
                        store
                            .try_take(FT, |_| Err::<(), _>("rejected validator"))
                            .is_err()
                    );
                    assert!(
                        store
                            .try_update_expiration(FT, |_| {
                                Err::<(Option<Instant>, ()), _>("rejected expiration")
                            })
                            .is_err()
                    );
                    assert_eq!(row(&store, FT), before);
                    assert!(store.native_opaque_search_catalog());
                    match removal {
                        0 => assert_eq!(store.take(FT).as_deref(), Some(VALID)),
                        1 => assert_eq!(
                            store.try_take(FT, |_| Ok::<_, ()>(())).unwrap().as_deref(),
                            Some(VALID)
                        ),
                        2 => assert!(store.delete(FT).unwrap()),
                        3 => assert_eq!(store.remove(FT).as_deref(), Some(VALID)),
                        _ => store
                            .try_update_expiration(FT, |_| Ok::<_, ()>((Some(Instant::now()), ())))
                            .unwrap(),
                    }
                    assert!(row(&store, FT).is_none());
                    unprotected(&store, &runtime, version);
                    assert!(!store.replace_if_present(FT, INVALID));
                    assert!(!store.native_opaque_search_catalog());
                }
            }
        }
    }
}

#[test]
fn search_capability_raw_memory_expiry_means_physical_reclamation() {
    for catalog in [VALID.to_vec(), vec![b'?'; 512]] {
        for reclaim in 0..9 {
            let store = ByteStore::new(4);
            seed(&store);
            store.insert(FT, &catalog);
            assert!(store.native_opaque_search_catalog());
            let past = Instant::now() - Duration::from_secs(1);
            assert!(store.expire_if(FT, Some(past), |_| true).unwrap());
            assert!(store.native_opaque_search_catalog());
            assert!(store.read_entry_no_expire_at(FT, Instant::now(), |row| row.is_none()));
            assert!(store.native_opaque_search_catalog());
            // Pause reclamation through the common expiry API. Liveness still
            // uses the real clock, but reads and unsuccessful edits must keep
            // the expired physical image until reclamation is resumed.
            store.native_set_expiry_pause(u64::MAX);
            assert!(!store.native_lazy_expiry_enabled());
            assert!(store.get_owned(FT).is_none());
            assert!(!store.replace_if_present(FT, VALID));
            assert!(store.try_take(FT, |_| Ok::<_, ()>(())).unwrap().is_none());
            assert!(store.native_opaque_search_catalog());
            store.native_set_expiry_pause(0);
            assert!(store.native_lazy_expiry_enabled());
            match reclaim {
                0 => assert!(store.get_owned(FT).is_none()),
                1 => store
                    .read_many_all(&[FT, &physical(b"ordinary")], |rows| {
                        assert!(rows[0].is_none());
                        assert!(rows[1].is_some());
                    })
                    .unwrap(),
                2 => assert!(!store.replace_if_present(FT, VALID)),
                3 => assert!(store.try_take(FT, |_| Ok::<_, ()>(())).unwrap().is_none()),
                4 => assert!(store.take(FT).is_none()),
                5 => assert!(!store.delete(FT).unwrap()),
                6 => assert_eq!(store.sweep_budget(4).removed, 1),
                7 => assert!(!store.contains_key(FT)),
                _ => assert!(store.read_entry(FT, |row| row.is_none())),
            }
            unprotected(
                &store,
                &EmbeddedCommands::memory(&store),
                RespVersion::Resp2,
            );
        }
    }
}

#[test]
fn search_capability_raw_orphan_metadata_does_not_invent_a_catalog() {
    let store = ByteStore::new(4);
    seed(&store);
    // The raw imported FD is malformed, so full core still retains its existing
    // parse-error behavior. It must not invent FT ownership for a reduced service.
    store.set(FD, b"malformed moved-document metadata");
    assert!(row(&store, FT).is_none());
    unprotected(
        &store,
        &EmbeddedCommands::memory(&store),
        RespVersion::Resp2,
    );
}

#[test]
fn search_capability_raw_concurrent_replacements_never_drop_physical_ownership() {
    let store = ByteStore::new(4);
    store.set(FT, VALID);
    let start = std::sync::Barrier::new(3);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for _ in 0..512 {
                store.set(FT, INVALID);
                store.set(FT, VALID);
            }
        });
        scope.spawn(|| {
            start.wait();
            for _ in 0..512 {
                // A different metadata writer must not overwrite ownership
                // when it records an independent decode failure.
                store.set(FD, b"malformed moved-document metadata");
            }
        });
        start.wait();
        for _ in 0..4096 {
            assert!(store.native_opaque_search_catalog());
        }
    });
    assert!(store.native_opaque_search_catalog());
    assert_eq!(store.take(FT).as_deref(), Some(VALID));
    store.set(FD, b"malformed orphan metadata");
    assert!(!store.native_opaque_search_catalog());
}

#[test]
fn search_capability_raw_transactions_and_snapshot_rejection_are_atomic() {
    for count in [2, 3, 16, 17, nazo_state::MAX_WRITE_KEYS] {
        let store = ByteStore::new(4);
        seed(&store);
        let mut keys = vec![FT.to_vec()];
        keys.extend((1..count).map(|n| physical(format!("aux:{n}").as_bytes())));
        let entries: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(n, key)| {
                (
                    key.as_slice(),
                    if n == 0 {
                        VALID
                    } else {
                        b"ordinary".as_slice()
                    },
                )
            })
            .collect();
        store.replace_many_slice(&entries).unwrap();
        protected(
            &store,
            &EmbeddedCommands::memory(&store),
            RespVersion::Resp2,
        );
        let borrowed: Vec<_> = keys.iter().map(Vec::as_slice).collect();
        assert_eq!(store.remove_many_borrowed(&borrowed).unwrap(), count);
        unprotected(
            &store,
            &EmbeddedCommands::memory(&store),
            RespVersion::Resp2,
        );
    }
    let store = ByteStore::new(4);
    seed(&store);
    let ordinary = physical(b"ordinary");
    let before = row(&store, &ordinary);
    // An oversized raw batch cannot publish its first catalog or source edit.
    let too_many = vec![(FT, INVALID); nazo_state::MAX_WRITE_KEYS + 1];
    assert!(store.replace_many_slice(&too_many).is_err());
    assert!(!store.native_opaque_search_catalog());
    assert!(
        store
            .transaction_dyn(&[FT, &ordinary], |_| {
                Err::<(Vec<Change<Vec<u8>>>, ()), _>(io::Error::other("callback rejected"))
            })
            .is_err()
    );
    assert!(
        store
            .transaction_edits(&[FT, &ordinary], |_| {
                Ok((
                    vec![
                        TransactionEdit::Expiration(None),
                        Change::set(b"must not publish".to_vec()).into(),
                    ],
                    (),
                ))
            })
            .is_err()
    );
    assert!(!store.native_opaque_search_catalog());
    assert_eq!(row(&store, &ordinary), before);
    store
        .transaction_dyn(&[FT, &ordinary], |_| {
            Ok((vec![Change::set(INVALID.to_vec()), Change::Keep], ()))
        })
        .unwrap();
    protected(
        &store,
        &EmbeddedCommands::memory(&store),
        RespVersion::Resp2,
    );
    let duplicate = || SnapshotEntry {
        key: ordinary.clone(),
        value: b"must not publish".to_vec(),
        expires_at: None,
        no_evict: false,
    };
    assert!(
        store
            .replace_snapshot(vec![duplicate(), duplicate()])
            .is_err()
    );
    assert_eq!(row(&store, FT).unwrap().0, INVALID);
    protected(
        &store,
        &EmbeddedCommands::memory(&store),
        RespVersion::Resp2,
    );
    store
        .transaction_dyn(&[FT, &ordinary], |_| {
            Ok((vec![Change::Delete, Change::Keep], ()))
        })
        .unwrap();
    unprotected(
        &store,
        &EmbeddedCommands::memory(&store),
        RespVersion::Resp2,
    );
}

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-search-raw-catalog-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("retained raw catalog failure fixture: {}", self.0.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn persisted<const SYNC: bool>(
    runtime: for<'a> fn(&'a PersistentStore<SYNC>) -> EmbeddedCommands<'a>,
) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for borrowed in [false, true] {
            for removal in 0..3 {
                let directory = Directory::new();
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
                seed(&store);
                if borrowed {
                    store.put(FT, VALID, None).unwrap();
                } else {
                    assert!(store.insert(FT.to_vec(), VALID.to_vec()).unwrap().is_none());
                }
                protected(&store, &runtime(&store), version);
                // Raw exchange with an explicit deadline uses the same public
                // byte contract even when an imported catalog is malformed.
                assert_eq!(
                    store
                        .insert_until(
                            FT.to_vec(),
                            INVALID.to_vec(),
                            Instant::now() + Duration::from_secs(3600),
                        )
                        .unwrap()
                        .as_deref(),
                    Some(VALID)
                );
                protected(&store, &runtime(&store), version);
                let before = row(&store, FT);
                assert!(
                    store
                        .try_take(FT, |_| Err(io::Error::other("rejected validator")))
                        .is_err()
                );
                assert!(!store.set_expiration_if(FT, None, |_| false).unwrap());
                assert_eq!(row(&store, FT), before);
                drop(store);
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
                assert_eq!(row(&store, FT).unwrap().0, INVALID);
                for key in [b"doc".as_slice(), b"json"] {
                    let (_, at, no_evict) = row(&store, &physical(key)).unwrap();
                    assert!(no_evict);
                    assert!(at.is_some_and(|at| at > Instant::now() + Duration::from_secs(3500)));
                }
                protected(&store, &runtime(&store), version);
                match removal {
                    0 => assert_eq!(store.remove(FT).unwrap().as_deref(), Some(INVALID)),
                    1 => assert_eq!(
                        store.try_take(FT, |_| Ok(())).unwrap().as_deref(),
                        Some(INVALID)
                    ),
                    _ => assert!(store.set_expiration(FT, Some(Instant::now())).unwrap()),
                }
                assert!(!store.native_opaque_search_catalog());
                drop(store);
                let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
                assert!(row(&store, FT).is_none());
                unprotected(&store, &runtime(&store), version);
            }
        }
    }
}

#[test]
fn search_capability_raw_write_catalog_and_reopen() {
    fn runtime(store: &nazo_state::WriteStore) -> EmbeddedCommands<'_> {
        EmbeddedCommands::write(store)
    }
    persisted(runtime);
}

#[test]
fn search_capability_raw_sync_catalog_and_reopen() {
    fn runtime(store: &nazo_state::DurableStore) -> EmbeddedCommands<'_> {
        EmbeddedCommands::sync(store)
    }
    persisted(runtime);
}
