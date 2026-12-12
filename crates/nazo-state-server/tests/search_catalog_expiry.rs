//! Common public oracle for retained opaque catalog ownership. These APIs are
//! present in 02aa9828 as well as the candidate; no private fix helper is used.
//! Service Search is OFF; core Search may be OFF or enabled by feature union.
#![cfg(not(feature = "search"))]

use nazo_state::{
    ByteStore, Change, DatabaseId, Keyspace, PersistentStore, TransactionEdit, TransactionRead,
    native::{NativeBackend, catalog},
};
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const FT: &[u8] = b"\xffFT";
const FD: &[u8] = b"\xffFDabcde";
const CATALOG: &[u8] = b"opaque retained catalog";
const JSON: &[u8] = b"\xffj{\"n\":3}";
#[cfg(feature = "lua")]
const SCRIPT: &[u8] = b"return redis.call('HSET','doc','field','after')";
type Edits = Vec<(Vec<u8>, TransactionEdit)>;

trait ScopeStore: NativeBackend {
    fn scope<R>(
        &self,
        physical: bool,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Edits, R)>,
    ) -> io::Result<R>;
}

impl ScopeStore for ByteStore {
    fn scope<R>(
        &self,
        physical: bool,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Edits, R)>,
    ) -> io::Result<R> {
        if physical {
            self.transaction_replay_scope_with_publish(run, || {})
        } else {
            self.transaction_scope(run)
        }
    }
}

impl<const SYNC: bool> ScopeStore for PersistentStore<SYNC> {
    fn scope<R>(
        &self,
        physical: bool,
        run: impl FnOnce(&dyn TransactionRead) -> io::Result<(Edits, R)>,
    ) -> io::Result<R> {
        if physical {
            self.transaction_replay_scope_with_publish(run, || {})
        } else {
            self.transaction_scope(run)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    value: Vec<u8>,
    deadline: Option<Instant>,
    no_evict: bool,
}

fn physical(key: &[u8]) -> Vec<u8> {
    DatabaseId(0).with_key(key, <[u8]>::to_vec)
}

fn row(store: &impl ScopeStore, key: &[u8]) -> Option<Row> {
    store
        .scope(true, |read| {
            Ok((
                vec![],
                read.entry(key).map(|row| Row {
                    value: row.value.to_vec(),
                    deadline: row.expires_at,
                    no_evict: row.no_evict,
                }),
            ))
        })
        .unwrap()
}

fn sources(store: &impl ScopeStore) -> [Option<Row>; 3] {
    [b"doc".as_slice(), b"json", b"ordinary"].map(|key| row(store, &physical(key)))
}

#[derive(Clone, Copy, Debug)]
enum Catalog {
    Live,
    Expired,
    Deleted,
    Reclaimed,
}

impl Catalog {
    fn retained(self) -> bool {
        matches!(self, Self::Live | Self::Expired)
    }
}

fn seed(store: &impl ScopeStore, catalog: Catalog) {
    let native = Keyspace::select(store, 0);
    native.hset(b"doc", b"field", b"before").unwrap();
    native.set(b"ordinary", b"before").unwrap();
    // The common expiry pause retains physical rows without moving the real
    // observation clock or requiring the optional replication capability.
    store.native_set_expiry_pause(u64::MAX);
    assert!(!store.native_lazy_expiry_enabled());
    let future = Instant::now() + Duration::from_secs(3600);
    let deadline = if matches!(catalog, Catalog::Expired | Catalog::Reclaimed) {
        Instant::now() - Duration::from_secs(1)
    } else {
        future
    };
    // Raw whole-scope Put retains physical bytes even with a past deadline.
    // In persistent stores an already-expired WAL image may recover as absent;
    // this fixture checks the retained in-process image before explicit flush.
    store
        .scope(false, |_| {
            Ok((
                vec![
                    (
                        physical(b"doc"),
                        TransactionEdit::Metadata {
                            expires_at: Some(future),
                            no_evict: true,
                        },
                    ),
                    (
                        physical(b"json"),
                        TransactionEdit::Put {
                            value: JSON.to_vec(),
                            expires_at: Some(future),
                            no_evict: true,
                            access: Default::default(),
                        },
                    ),
                    (
                        FT.to_vec(),
                        TransactionEdit::Put {
                            value: CATALOG.to_vec(),
                            expires_at: Some(deadline),
                            no_evict: true,
                            access: Default::default(),
                        },
                    ),
                    (
                        FD.to_vec(),
                        Change::Put {
                            value: b"retained projection".to_vec(),
                            expires_at: Some(deadline),
                        }
                        .into(),
                    ),
                ],
                (),
            ))
        })
        .unwrap();
    assert!(row(store, FT).is_some());
    assert!(store.native_opaque_search_catalog());
    match catalog {
        Catalog::Deleted => store
            .scope(true, |_| {
                Ok((vec![(FT.to_vec(), Change::Delete.into())], ()))
            })
            .unwrap(),
        Catalog::Reclaimed => {
            store.native_set_expiry_pause(0);
            assert!(store.native_lazy_expiry_enabled());
            store
                .native_read(FT, |value| assert!(value.is_none()))
                .unwrap();
            store.native_set_expiry_pause(u64::MAX);
            assert!(!store.native_lazy_expiry_enabled());
        }
        Catalog::Live | Catalog::Expired => {}
    }
    assert_eq!(row(store, FT).is_some(), catalog.retained());
    assert_eq!(store.native_opaque_search_catalog(), catalog.retained());
    store
        .scope(false, |read| {
            let (live, expired) = read.observed_entry(FT);
            assert_eq!(live.is_some(), matches!(catalog, Catalog::Live));
            assert_eq!(expired, matches!(catalog, Catalog::Expired));
            Ok((vec![], ()))
        })
        .unwrap();
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Direct,
    Multi,
    #[cfg(feature = "lua")]
    Eval,
    #[cfg(feature = "lua")]
    MultiEval,
}

impl Route {
    const ALL: &[Self] = &[
        Self::Direct,
        Self::Multi,
        #[cfg(feature = "lua")]
        Self::Eval,
        #[cfg(feature = "lua")]
        Self::MultiEval,
    ];
    const FLUSH: &[Self] = &[
        Self::Direct,
        Self::Multi,
        #[cfg(feature = "lua")]
        Self::Eval,
    ];

    fn transactional(self) -> bool {
        #[cfg(feature = "lua")]
        {
            matches!(self, Self::Multi | Self::MultiEval)
        }
        #[cfg(not(feature = "lua"))]
        {
            matches!(self, Self::Multi)
        }
    }
}

fn command(client: &mut EmbeddedConnection<'_, '_>, route: Route) -> Vec<u8> {
    let args: &[&[u8]] = match route {
        Route::Direct | Route::Multi => &[b"HSET", b"doc", b"field", b"after"],
        #[cfg(feature = "lua")]
        Route::Eval | Route::MultiEval => &[b"EVAL", SCRIPT, b"0"],
    };
    if route.transactional() {
        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(client.command(args).unwrap(), b"+QUEUED\r\n");
        client.command(&[b"EXEC"]).unwrap()
    } else {
        client.command(args).unwrap()
    }
}

fn service_contract(
    store: &impl ScopeStore,
    runtime: &EmbeddedCommands<'_>,
    version: RespVersion,
    route: Route,
    retained: bool,
) {
    let before = sources(store);
    let ft = row(store, FT);
    let fd = row(store, FD);
    let mut client = runtime.connect(version);
    let reply = command(&mut client, route);
    if retained {
        assert!(
            String::from_utf8_lossy(&reply).contains("search capability required"),
            "{route:?}: {reply:?}"
        );
        assert_eq!(sources(store), before, "{route:?}");
        assert_eq!(row(store, FT), ft);
        assert_eq!(row(store, FD), fd);
    } else {
        assert_eq!(
            reply,
            if route.transactional() {
                b"*1\r\n:0\r\n".as_slice()
            } else {
                b":0\r\n".as_slice()
            },
            "{route:?}"
        );
        let after = sources(store);
        assert_ne!(
            after[0].as_ref().unwrap().value,
            before[0].as_ref().unwrap().value
        );
        assert_eq!(
            after[0].as_ref().unwrap().deadline,
            before[0].as_ref().unwrap().deadline
        );
        assert_eq!(
            after[0].as_ref().unwrap().no_evict,
            before[0].as_ref().unwrap().no_evict
        );
        assert_eq!(after[1..], before[1..]);
    }
    assert_eq!(store.native_opaque_search_catalog(), retained);
}

fn memory_route(route: Route) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for catalog in [
            Catalog::Live,
            Catalog::Expired,
            Catalog::Deleted,
            Catalog::Reclaimed,
        ] {
            let store = ByteStore::new(4);
            seed(&store, catalog);
            service_contract(
                &store,
                &EmbeddedCommands::memory(&store),
                version,
                route,
                catalog.retained(),
            );
        }
    }
}

#[test]
fn search_capability_expired_catalog_single_key_and_reclamation() {
    memory_route(Route::Direct);
}

#[test]
fn search_capability_expired_catalog_multi_and_reclamation() {
    memory_route(Route::Multi);
}

#[test]
#[cfg(feature = "lua")]
fn search_capability_expired_catalog_eval_and_reclamation() {
    memory_route(Route::Eval);
}

#[test]
#[cfg(feature = "lua")]
fn search_capability_expired_catalog_multi_eval_and_reclamation() {
    memory_route(Route::MultiEval);
}

fn native_scope_contract(store: &impl ScopeStore, retained: bool) {
    let before = sources(store);
    let ft = row(store, FT);
    let fd = row(store, FD);
    let result = store.scope(false, |read| {
        let edits: Edits = [b"ordinary".as_slice(), b"doc", b"json"]
            .into_iter()
            .map(|key| {
                (
                    physical(key),
                    Change::Put {
                        value: nazo_state::native::encode_string(b"replacement").into_owned(),
                        expires_at: None,
                    }
                    .into(),
                )
            })
            .collect();
        // Raw scopes deliberately remain raw. This invokes the public opaque
        // admission helper under that same guard, as the service does.
        catalog::scope(read, &edits)?;
        Ok((edits, ()))
    });
    if retained {
        assert!(catalog::missing_search(&result.unwrap_err()));
        assert_eq!(sources(store), before, "rejection published a prefix");
    } else {
        result.unwrap();
        for value in sources(store) {
            assert_eq!(
                value.unwrap().value,
                nazo_state::native::encode_string(b"replacement")
            );
        }
    }
    assert_eq!(row(store, FT), ft);
    assert_eq!(row(store, FD), fd);
}

#[test]
fn search_capability_expired_catalog_native_scope_is_atomic() {
    for catalog in [
        Catalog::Live,
        Catalog::Expired,
        Catalog::Deleted,
        Catalog::Reclaimed,
    ] {
        let store = ByteStore::new(4);
        seed(&store, catalog);
        native_scope_contract(&store, catalog.retained());
    }
    let store = ByteStore::new(4);
    seed(&store, Catalog::Expired);
    let before = sources(&store);
    let ft = row(&store, FT);
    let result = store.scope(false, |read| -> io::Result<(Edits, ())> {
        assert!(read.observed_entry(FT).1);
        Err(io::Error::other("callback rejected"))
    });
    assert_eq!(result.unwrap_err().to_string(), "callback rejected");
    assert_eq!(sources(&store), before);
    assert_eq!(row(&store, FT), ft);
    assert!(store.native_opaque_search_catalog());
}

#[test]
fn search_capability_expired_catalog_rejection_preserves_business_expiry_effects() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for &route in Route::ALL {
            let store = ByteStore::new(4);
            seed(&store, Catalog::Expired);
            store
                .scope(false, |_| {
                    Ok((
                        vec![(
                            physical(b"doc"),
                            TransactionEdit::Metadata {
                                expires_at: Some(Instant::now() - Duration::from_secs(1)),
                                no_evict: true,
                            },
                        )],
                        (),
                    ))
                })
                .unwrap();
            // Only the command's actual business lookup may reclaim a row.
            // The admission check must not turn its FT observation into GET.
            store.native_set_active_expiry(false);
            store.native_set_expiry_pause(0);
            assert!(store.native_lazy_expiry_enabled());
            let ft = row(&store, FT);
            let json = row(&store, &physical(b"json"));
            assert!(row(&store, &physical(b"doc")).is_some());
            let runtime = EmbeddedCommands::memory(&store);
            let mut client = runtime.connect(version);
            let reply = command(&mut client, route);
            assert!(
                String::from_utf8_lossy(&reply).contains("search capability required"),
                "{route:?}: {reply:?}"
            );
            assert!(row(&store, &physical(b"doc")).is_none());
            assert_eq!(row(&store, &physical(b"json")), json);
            assert_eq!(row(&store, FT), ft);
            assert!(store.native_opaque_search_catalog());
        }
    }
}

fn flush_contract(
    store: &impl ScopeStore,
    runtime: &EmbeddedCommands<'_>,
    version: RespVersion,
    route: Route,
) {
    let mut client = runtime.connect(version);
    match route {
        Route::Direct => {
            assert_eq!(client.command(&[b"FLUSHALL"]).unwrap(), b"+OK\r\n");
            assert_eq!(
                client
                    .command(&[b"HSET", b"doc", b"field", b"after"])
                    .unwrap(),
                b":1\r\n"
            );
        }
        Route::Multi => {
            assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
            assert_eq!(client.command(&[b"FLUSHALL"]).unwrap(), b"+QUEUED\r\n");
            assert_eq!(
                client
                    .command(&[b"HSET", b"doc", b"field", b"after"])
                    .unwrap(),
                b"+QUEUED\r\n"
            );
            assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*2\r\n+OK\r\n:1\r\n");
        }
        #[cfg(feature = "lua")]
        Route::Eval => assert_eq!(
            client
                .command(&[
                    b"EVAL",
                    b"redis.call('FLUSHALL');return redis.call('HSET','doc','field','after')",
                    b"0"
                ])
                .unwrap(),
            b":1\r\n"
        ),
        #[cfg(feature = "lua")]
        Route::MultiEval => unreachable!(),
    }
    assert!(row(store, FT).is_none());
    assert!(row(store, FD).is_none());
    assert!(!store.native_opaque_search_catalog());
    assert!(row(store, &physical(b"json")).is_none());
    assert!(row(store, &physical(b"ordinary")).is_none());
    assert_eq!(
        client.command(&[b"HGET", b"doc", b"field"]).unwrap(),
        b"$5\r\nafter\r\n"
    );
}

#[test]
fn search_capability_expired_catalog_flushall_releases_current_scope() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for catalog in [Catalog::Live, Catalog::Expired] {
            for &route in Route::FLUSH {
                let store = ByteStore::new(4);
                seed(&store, catalog);
                flush_contract(&store, &EmbeddedCommands::memory(&store), version, route);
            }
        }
    }
}

#[test]
fn search_capability_expired_catalog_fix_preserves_ordinary_delete_semantics() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for verb in [b"DEL".as_slice(), b"UNLINK"] {
            for &route in Route::ALL {
                let store = ByteStore::new(4);
                // Preserve the expired physical predecessor while DEL/UNLINK
                // still observe it as absent at the real command time.
                store.native_set_expiry_pause(u64::MAX);
                assert!(!store.native_lazy_expiry_enabled());
                let key = physical(b"expired");
                store
                    .put(
                        &key,
                        b"ordinary retained row",
                        Some(Instant::now() - Duration::from_secs(1)),
                    )
                    .unwrap();
                let before = row(&store, &key);
                assert!(before.is_some());
                let runtime = EmbeddedCommands::memory(&store);
                let mut client = runtime.connect(version);
                match route {
                    Route::Direct => assert_eq!(
                        client.command(&[verb, b"expired", b"missing"]).unwrap(),
                        b":0\r\n"
                    ),
                    Route::Multi => {
                        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
                        assert_eq!(
                            client.command(&[verb, b"expired", b"missing"]).unwrap(),
                            b"+QUEUED\r\n"
                        );
                        assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*1\r\n:0\r\n");
                    }
                    #[cfg(feature = "lua")]
                    Route::MultiEval => {
                        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
                        // EVAL forces the dynamic whole-scope path in EXEC.
                        assert_eq!(
                            client
                                .command(&[
                                    b"EVAL",
                                    b"return redis.call(ARGV[1],'expired','missing')",
                                    b"0",
                                    verb
                                ])
                                .unwrap(),
                            b"+QUEUED\r\n"
                        );
                        assert_eq!(client.command(&[b"EXEC"]).unwrap(), b"*1\r\n:0\r\n");
                    }
                    #[cfg(feature = "lua")]
                    Route::Eval => assert_eq!(
                        client
                            .command(&[
                                b"EVAL",
                                b"return redis.call(ARGV[1],'expired','missing')",
                                b"0",
                                verb
                            ])
                            .unwrap(),
                        b":0\r\n"
                    ),
                }
                assert_eq!(row(&store, &key), before);
            }
        }
    }
}

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-search-expired-scope-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("retained expired catalog fixture: {}", self.0.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn persisted<const SYNC: bool>(
    runtime: for<'a> fn(&'a PersistentStore<SYNC>) -> EmbeddedCommands<'a>,
) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for &flush in Route::FLUSH {
            let directory = Directory::new();
            let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
            seed(&store, Catalog::Expired);
            for &route in Route::ALL {
                service_contract(&store, &runtime(&store), version, route, true);
            }
            native_scope_contract(&store, true);
            flush_contract(&store, &runtime(&store), version, flush);
            store.durability_barrier().unwrap();
            drop(store);
            let store = PersistentStore::<SYNC>::open_with_shards(&directory.0, 4).unwrap();
            assert!(row(&store, FT).is_none());
            assert!(row(&store, FD).is_none());
            assert!(!store.native_opaque_search_catalog());
            assert_eq!(
                Keyspace::select(&store, 0).hget(b"doc", b"field").unwrap(),
                Some(b"after".to_vec())
            );
            assert!(row(&store, &physical(b"json")).is_none());
        }
    }
}

#[test]
fn search_capability_expired_catalog_write_flush_reopens_without_ownership() {
    fn runtime(store: &nazo_state::WriteStore) -> EmbeddedCommands<'_> {
        EmbeddedCommands::write(store)
    }
    persisted(runtime);
}

#[test]
fn search_capability_expired_catalog_sync_flush_reopens_without_ownership() {
    fn runtime(store: &nazo_state::DurableStore) -> EmbeddedCommands<'_> {
        EmbeddedCommands::sync(store)
    }
    persisted(runtime);
}
