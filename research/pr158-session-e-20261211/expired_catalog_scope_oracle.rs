//! Pending shared-semantics oracle; deliberately outside automatic Cargo gates.
//!
//! Compile this same public source against the 393/24753 closure parent and its
//! fix with service Search OFF. Core Search may be either OFF or unified ON.
//! It requires the closure's public opaque-catalog API, so it is not a direct
//! 3207 oracle. No compilation or execution is claimed by this source file.
//!
//! Replica expiry mode prevents lazy reclamation; expire_if only assigns the
//! past FT deadline. Read-only physical replay scopes independently observe
//! retained bytes. EVAL with zero declared keys uses command_scope/ScopeRows,
//! whose dynamic lookup is a live view. These are separate facts from the hint.
//! The assertion checks consistency with direct admission, pending A's choice
//! of the shared expired-catalog ownership policy. It does not change policy.
#![cfg(not(feature = "search"))]

use nazo_state::{ByteStore, DatabaseId, Keyspace, TransactionEdit, native::NativeBackend};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::time::{Duration, Instant};

const FT: &[u8] = b"\xffFT";
const CATALOG: &[u8] = b"opaque catalog retained independently of its live deadline";
const SCRIPT: &[u8] = b"return redis.call('HSET', 'doc', 'field', 'after')";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    bytes: Vec<u8>,
    deadline: Option<Instant>,
    no_evict: bool,
}

#[derive(Clone, Copy, Debug)]
enum Catalog {
    Live,
    ExpiredRetained,
    Deleted,
}

impl Catalog {
    fn name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::ExpiredRetained => "expired-retained",
            Self::Deleted => "deleted",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Route {
    Direct,
    EvalDynamic,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::EvalDynamic => "eval-zero-keys",
        }
    }
}

fn physical_row(store: &ByteStore, key: &[u8]) -> Option<Row> {
    // Empty edits: no expiry or representation operation is staged. The public
    // physical scope can inspect a retained expired row without reviving it.
    store
        .transaction_replay_scope_with_publish(
            |read| {
                let row = read.entry(key).map(|row| Row {
                    bytes: row.value.to_vec(),
                    deadline: row.expires_at,
                    no_evict: row.no_evict,
                });
                Ok((vec![], row))
            },
            || {},
        )
        .unwrap()
}

fn fixture(catalog: Catalog) -> (ByteStore, Vec<u8>) {
    let store = ByteStore::new(4);
    Keyspace::select(&store, 0)
        .hset(b"doc", b"field", b"before")
        .unwrap();
    let key = DatabaseId(0).with_key(b"doc", <[u8]>::to_vec);
    store
        .transaction_edits(&[&key], |_| {
            Ok((
                vec![TransactionEdit::Metadata {
                    expires_at: Some(Instant::now() + Duration::from_secs(3600)),
                    no_evict: true,
                }],
                (),
            ))
        })
        .unwrap();
    // set already publishes its catalog cache in the parent. This isolates
    // the expired-scope question from its known raw-insert notification hole.
    store.set(FT, CATALOG);
    store.native_set_replica_mode(true);
    assert!(!store.native_lazy_expiry_enabled());
    match catalog {
        Catalog::Live => {
            assert!(
                store
                    .expire_if(FT, Some(Instant::now() + Duration::from_secs(3600)), |_| {
                        true
                    })
                    .unwrap()
            );
        }
        Catalog::ExpiredRetained => {
            assert!(
                store
                    .expire_if(FT, Some(Instant::now() - Duration::from_secs(1)), |_| true)
                    .unwrap()
            );
        }
        Catalog::Deleted => {
            assert!(store.delete(FT).unwrap());
        }
    }
    (store, key)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02x}").unwrap();
    }
    encoded
}

struct Observation {
    reply: Vec<u8>,
    changed: bool,
    metadata_same: bool,
    physical_catalog_same: bool,
    physical_present: bool,
    live_present: bool,
    hint_before: bool,
    hint_after: bool,
}

impl Observation {
    fn admitted(&self) -> bool {
        self.reply == b":0\r\n"
    }
    fn missing_search(&self) -> bool {
        let message = b"search capability required";
        self.reply
            .windows(message.len())
            .any(|part| part == message)
    }
}

fn observe(catalog: Catalog, route: Route, version: RespVersion) -> Observation {
    // Every route starts with an independent identical logical fixture. A
    // successful delete-control HSET cannot affect the following EVAL probe.
    let (store, key) = fixture(catalog);
    let before = physical_row(&store, &key).unwrap();
    let ft_before = physical_row(&store, FT);
    let live_present = store.read_entry_no_expire_at(FT, Instant::now(), |row| row.is_some());
    let hint_before = store.native_opaque_search_catalog();
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(version);
    let reply = match route {
        Route::Direct => client.command(&[b"HSET", b"doc", b"field", b"after"]),
        Route::EvalDynamic => client.command(&[b"EVAL", SCRIPT, b"0"]),
    }
    .unwrap();
    let after = physical_row(&store, &key).unwrap();
    let ft_after = physical_row(&store, FT);
    let observation = Observation {
        reply,
        changed: before.bytes != after.bytes,
        metadata_same: before.deadline == after.deadline && before.no_evict == after.no_evict,
        physical_catalog_same: ft_before == ft_after,
        physical_present: ft_before.is_some(),
        live_present,
        hint_before,
        hint_after: store.native_opaque_search_catalog(),
    };
    let resp = if version == RespVersion::Resp2 { 2 } else { 3 };
    // Values interpolated into JSON strings below are fixed labels or hex.
    let record = format!(
        "{{\"case\":\"{}\",\"route\":\"{}\",\"resp\":{},\"physical_ft\":{},\"live_ft\":{},\"hint_before\":{},\"hint_after\":{},\"admitted\":{},\"missing_search\":{},\"source_changed\":{},\"source_metadata_same\":{},\"physical_ft_same\":{},\"reply_hex\":\"{}\",\"source_before_hex\":\"{}\",\"source_after_hex\":\"{}\"}}",
        catalog.name(),
        route.name(),
        resp,
        observation.physical_present,
        observation.live_present,
        observation.hint_before,
        observation.hint_after,
        observation.admitted(),
        observation.missing_search(),
        observation.changed,
        observation.metadata_same,
        observation.physical_catalog_same,
        hex(&observation.reply),
        hex(&before.bytes),
        hex(&after.bytes),
    );
    println!("{record}");
    if let Some(directory) = std::env::var_os("NAZO_CAPABILITY_OUTPUT") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join(format!(
                "expired-ft-{}-{}-resp{resp}.json",
                catalog.name(),
                route.name(),
            )),
            record + "\n",
        )
        .unwrap();
    }
    observation
}

fn compare(catalog: Catalog) {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        // Always record both outcomes before asserting the policy comparison.
        // Rust panics are intentionally not caught or treated as RESP errors.
        let direct = observe(catalog, Route::Direct, version);
        let eval = observe(catalog, Route::EvalDynamic, version);
        for result in [&direct, &eval] {
            assert!(result.metadata_same, "source TTL/no-evict changed");
            assert!(
                result.physical_catalog_same,
                "probe unexpectedly changed FT"
            );
            assert_eq!(
                result.physical_present,
                !matches!(catalog, Catalog::Deleted)
            );
            assert_eq!(result.live_present, matches!(catalog, Catalog::Live));
            assert_eq!(
                result.hint_before, result.physical_present,
                "stale initial hint"
            );
            assert_eq!(
                result.hint_after, result.physical_present,
                "stale final hint"
            );
        }
        if matches!(catalog, Catalog::Deleted) {
            assert!(
                direct.admitted() && direct.changed,
                "direct deletion control failed"
            );
            assert!(
                eval.admitted() && eval.changed,
                "EVAL deletion control failed"
            );
        } else {
            assert!(
                direct.missing_search() && !direct.changed,
                "direct ownership control failed"
            );
            assert!(
                eval.missing_search() && !eval.changed,
                "same retained catalog received different direct/dynamic-scope admission; EVAL reply {:?}, source_changed={}",
                String::from_utf8_lossy(&eval.reply),
                eval.changed,
            );
        }
    }
}

#[test]
fn expired_catalog_scope_live_control() {
    compare(Catalog::Live);
}

#[test]
fn expired_catalog_scope_retained_past_deadline_consistency() {
    compare(Catalog::ExpiredRetained);
}

#[test]
fn expired_catalog_scope_physical_delete_control() {
    compare(Catalog::Deleted);
}
