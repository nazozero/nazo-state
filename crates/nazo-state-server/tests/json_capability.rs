//! Capability admission is a service contract even when another Cargo consumer
//! enables the core JSON algorithms. The native representation stays portable.
use nazo_state::{ByteStore, Change, DatabaseId, TransactionEdit, native::NativeBackend};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

const NATIVE_NULL: &[u8] = b"\xffjnull";
static SERIAL: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-json-capability-{}-{}",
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

fn bytes(store: &impl NativeBackend, logical: &[u8]) -> Option<Vec<u8>> {
    DatabaseId(0).with_key(logical, |key| {
        store
            .native_read(key, |raw| raw.map(<[u8]>::to_vec))
            .unwrap()
    })
}

fn command_contract(
    runtime: &EmbeddedCommands<'_>,
    store: &impl NativeBackend,
    version: RespVersion,
) {
    let mut client = runtime.connect(version);
    assert_eq!(
        client.command(&[b"SET", b"ordinary", b"kept"]).unwrap(),
        b"+OK\r\n"
    );
    let reply = client
        .request(b"*4\r\n$8\r\nJSON.SET\r\n$3\r\ndoc\r\n$1\r\n$\r\n$7\r\n{\"n\":1}\r\n")
        .unwrap();
    if cfg!(feature = "json") {
        assert_eq!(reply, b"+OK\r\n");
        assert_eq!(
            client.command(&[b"JSON.GET", b"doc", b"$.n"]).unwrap(),
            b"$3\r\n[1]\r\n"
        );
        let original = bytes(store, b"doc").unwrap();
        let mut watched = runtime.connect(version);
        watched.command(&[b"WATCH", b"doc"]).unwrap();
        // A later invalid document must not publish the first valid edit.
        let reply = client
            .command(&[b"JSON.MSET", b"doc", b"$", b"2", b"bad", b"$", b"["])
            .unwrap();
        assert!(reply.starts_with(b"-"), "{reply:?}");
        assert_eq!(bytes(store, b"doc"), Some(original));
        assert!(bytes(store, b"bad").is_none());
        watched.command(&[b"MULTI"]).unwrap();
        watched.command(&[b"PING"]).unwrap();
        // Failed MSET preserves values but invalidates its opened prefix.
        let aborted: &[u8] = match version {
            RespVersion::Resp2 => b"*-1\r\n",
            RespVersion::Resp3 => b"_\r\n",
        };
        assert_eq!(watched.command(&[b"EXEC"]).unwrap(), aborted);
    } else {
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        let reply = client
            .command(&[
                b"JSON.MSET",
                b"ordinary",
                b"$",
                b"1",
                b"blocked",
                b"$",
                b"2",
            ])
            .unwrap();
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        assert!(bytes(store, b"doc").is_none());
        assert!(bytes(store, b"blocked").is_none());
    }
    assert_eq!(
        client.command(&[b"GET", b"ordinary"]).unwrap(),
        b"$4\r\nkept\r\n"
    );
    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
}

#[test]
fn json_capability_embedded_command_and_request_contract_matches_each_storage_mode() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        command_contract(&EmbeddedCommands::memory(&store), &store, version);
        let directory = Directory::new();
        let write = nazo_state::WriteStore::open(directory.0.join("write")).unwrap();
        command_contract(&EmbeddedCommands::write(&write), &write, version);
        let sync = nazo_state::DurableStore::open(directory.0.join("sync")).unwrap();
        command_contract(&EmbeddedCommands::sync(&sync), &sync, version);
    }
}

fn seed(store: &impl NativeBackend) {
    #[cfg(feature = "json")]
    assert_eq!(
        nazo_state::native::json_from_document(b"null").unwrap(),
        NATIVE_NULL
    );
    DatabaseId(0).with_key(b"doc", |key| {
        store
            .native_transaction(&[key], |_| {
                Ok((
                    vec![TransactionEdit::Put {
                        value: NATIVE_NULL.to_vec(),
                        expires_at: Some(Instant::now() + Duration::from_secs(3600)),
                        no_evict: true,
                        access: Default::default(),
                    }],
                    (),
                ))
            })
            .unwrap()
    });
}

type Row = (Vec<u8>, Option<Instant>, bool);
fn row(store: &impl NativeBackend, logical: &[u8]) -> Row {
    DatabaseId(0).with_key(logical, |key| {
        store
            .native_transaction(&[key], |rows| {
                let entry = rows[0].unwrap();
                Ok((
                    vec![Change::Keep.into()],
                    (entry.value.to_vec(), entry.expires_at, entry.no_evict),
                ))
            })
            .unwrap()
    })
}

fn opaque_contract(
    runtime: &EmbeddedCommands<'_>,
    store: &impl NativeBackend,
    version: RespVersion,
) {
    let original = row(store, b"doc");
    let mut client = runtime.connect(version);
    assert_eq!(
        client.command(&[b"TYPE", b"doc"]).unwrap(),
        b"+ReJSON-RL\r\n"
    );
    assert_eq!(
        client.command(&[b"COPY", b"doc", b"copy"]).unwrap(),
        b":1\r\n"
    );
    assert_eq!(
        client.command(&[b"RENAME", b"copy", b"moved"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(row(store, b"doc"), original);
    assert_eq!(row(store, b"moved"), original);
    assert!(bytes(store, b"copy").is_none());
    let mut watched = runtime.connect(version);
    watched.command(&[b"WATCH", b"doc"]).unwrap();
    let dumped = client.command(&[b"DUMP", b"doc"]).unwrap();
    if cfg!(feature = "json") {
        assert!(dumped.starts_with(b"$"), "{dumped:?}");
    } else {
        assert!(dumped.starts_with(b"-ERR"), "{dumped:?}");
        assert!(
            String::from_utf8_lossy(&dumped).contains("RDB encoding of ReJSON-RL is unavailable")
        );
        let reply = client.command(&[b"JSON.SET", b"doc", b"$", b"42"]).unwrap();
        assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
    }
    watched.command(&[b"MULTI"]).unwrap();
    watched.command(&[b"PING"]).unwrap();
    assert_eq!(watched.command(&[b"EXEC"]).unwrap(), b"*1\r\n+PONG\r\n");
    assert_eq!(row(store, b"doc"), original);
    assert_eq!(row(store, b"moved"), original);
}

fn recovered(store: &impl NativeBackend) {
    for key in [b"doc".as_slice(), b"moved"] {
        let (value, expires_at, no_evict) = row(store, key);
        assert_eq!(value, NATIVE_NULL);
        assert!(expires_at.is_some_and(|deadline| deadline > Instant::now()));
        assert!(no_evict);
        assert_eq!(nazo_state::native::value_type(&value).unwrap(), "ReJSON-RL");
    }
}

#[test]
fn json_capability_native_image_and_metadata_survive_generic_operations_and_both_wals() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        seed(&store);
        opaque_contract(&EmbeddedCommands::memory(&store), &store, version);
        recovered(&store);
        macro_rules! durable {
            ($sync:literal, $runtime:path) => {{
                let directory = Directory::new();
                {
                    let store = nazo_state::PersistentStore::<$sync>::open(&directory.0).unwrap();
                    seed(&store);
                    opaque_contract(&$runtime(&store), &store, version);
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
        durable!(false, EmbeddedCommands::write);
        durable!(true, EmbeddedCommands::sync);
    }
}
