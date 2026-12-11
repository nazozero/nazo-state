#![cfg(feature = "search")]

//! Arbitrary destination replacement must retire the old document projection
//! in the same publication as the new value. These tests use only APIs already
//! present at PR #158 head 3207c15, so the regression runs before the capability
//! port as well as after it. Inspecting committed document rows catches stale
//! metadata even if a query later happens to filter or rebuild its cache.
use nazo_state::{
    ByteStore, Change, DatabaseId, Keyspace, PersistentStore, TransactionEdit, TransactionRead,
    native::NativeBackend,
};
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use std::{collections::BTreeMap, io, time::Instant};

const DOCUMENT: &[u8] = b"\xffdoc:\xe9\x9b\xaa";
const PREFIX: &[u8] = b"\xffdoc:";
const ORDINARY: &[u8] = b"ordinary";
const OUTSIDE: &[u8] = b"outside-prefix";
const BYTES: &[u8] = b"source:bytes";
const SORTED: &[u8] = b"source:sorted";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    value: Vec<u8>,
    expires_at: Option<Instant>,
    no_evict: bool,
}
type Image = BTreeMap<Vec<u8>, Row>;
type Edits = Vec<(Vec<u8>, TransactionEdit)>;

fn capture(read: &dyn TransactionRead) -> io::Result<(Edits, Image)> {
    let mut image = Image::new();
    read.visit(&mut |key, row| {
        image.insert(
            key.to_vec(),
            Row {
                value: row.value.to_vec(),
                expires_at: row.expires_at,
                no_evict: row.no_evict,
            },
        );
        Ok(())
    })?;
    Ok((Vec::new(), image))
}

trait Inspect: NativeBackend {
    fn image(&self) -> Image;
}
impl Inspect for ByteStore {
    fn image(&self) -> Image {
        self.transaction_scope(capture).unwrap()
    }
}
impl<const SYNC: bool> Inspect for PersistentStore<SYNC> {
    fn image(&self) -> Image {
        self.transaction_scope(capture).unwrap()
    }
}

fn row<'a>(image: &'a Image, database: u64, key: &[u8]) -> &'a Row {
    DatabaseId(database).with_key(key, |physical| image.get(physical).unwrap())
}

fn document_rows(image: &Image) -> Image {
    image
        .iter()
        .filter(|(key, _)| key.len() == 8 && key.starts_with(b"\xffFD"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn other_search_rows(image: &Image) -> Image {
    image
        .iter()
        .filter(|(key, _)| {
            key.as_slice() == b"\xffFT" || key.len() == 8 && key.starts_with(b"\xffFC")
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Hash,
    Json,
}

struct Case {
    name: &'static str,
    command: Vec<&'static [u8]>,
    reply: &'static [u8],
    kind: &'static str,
    keep_ttl: bool,
    changes_ordinary: bool,
}

fn cases() -> Vec<Case> {
    let mut cases = vec![
        Case {
            name: "msetex-xx-duplicates",
            command: vec![
                b"MSETEX",
                b"3",
                ORDINARY,
                b"early",
                ORDINARY,
                b"last",
                DOCUMENT,
                b"replacement",
                b"XX",
                b"KEEPTTL",
            ],
            reply: b":1\r\n",
            kind: "string",
            keep_ttl: true,
            changes_ordinary: true,
        },
        Case {
            name: "bitop",
            command: vec![b"BITOP", b"OR", DOCUMENT, BYTES],
            reply: b":3\r\n",
            kind: "string",
            keep_ttl: false,
            changes_ordinary: false,
        },
        Case {
            name: "bitop-roaring",
            command: vec![b"BITOP", b"OR", DOCUMENT, BYTES],
            reply: b":3\r\n",
            kind: "bitmap",
            keep_ttl: false,
            changes_ordinary: false,
        },
        Case {
            name: "zrangestore",
            command: vec![b"ZRANGESTORE", DOCUMENT, SORTED, b"0", b"-1"],
            reply: b":1\r\n",
            kind: "zset",
            keep_ttl: false,
            changes_ordinary: false,
        },
    ];
    for (name, verb) in [
        ("zunionstore", b"ZUNIONSTORE".as_slice()),
        ("zinterstore", b"ZINTERSTORE".as_slice()),
        ("zdiffstore", b"ZDIFFSTORE".as_slice()),
    ] {
        cases.push(Case {
            name,
            command: vec![verb, DOCUMENT, b"1", SORTED],
            reply: b":1\r\n",
            kind: "zset",
            keep_ttl: false,
            changes_ordinary: false,
        });
    }
    cases
}

fn seed(store: &impl Inspect, client: &mut EmbeddedConnection<'_, '_>, kind: Kind) {
    assert_eq!(client.command(&[b"FLUSHALL"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        client
            .command(&[b"CONFIG", b"SET", b"bitmap-default-roaring", b"no"])
            .unwrap(),
        b"+OK\r\n"
    );
    let native = Keyspace::select(store, 0);
    match kind {
        Kind::Hash => {
            native.hset(DOCUMENT, b"f", b"before").unwrap();
        }
        Kind::Json => {
            // The persisted JSON tag and compact payload are intentionally
            // installed through the raw recovery boundary before FT.CREATE.
            DatabaseId(0).with_key(DOCUMENT, |physical| {
                store
                    .native_update(physical, |_| {
                        (Change::set(b"\xffj{\"f\":\"before\"}".to_vec()), ())
                    })
                    .unwrap();
            });
        }
    }
    native.hset(OUTSIDE, b"f", b"before").unwrap();
    native.set(ORDINARY, b"original").unwrap();
    native.set(BYTES, b"abc").unwrap();
    native.set_no_evict(DOCUMENT, true).unwrap();
    Keyspace::select(store, 1)
        .set(DOCUMENT, b"other database")
        .unwrap();
    assert_eq!(
        client.command(&[b"ZADD", SORTED, b"2", b"member"]).unwrap(),
        b":1\r\n"
    );
    for key in [DOCUMENT, ORDINARY] {
        assert_eq!(
            client.command(&[b"EXPIRE", key, b"3600"]).unwrap(),
            b":1\r\n"
        );
    }
    let mut create = vec![
        b"FT.CREATE".as_slice(),
        b"destination",
        b"ON",
        match kind {
            Kind::Hash => b"HASH",
            Kind::Json => b"JSON",
        },
        b"PREFIX",
        b"1",
        PREFIX,
        b"SCHEMA",
    ];
    match kind {
        Kind::Hash => create.extend([b"f".as_slice(), b"TEXT"]),
        Kind::Json => create.extend([b"$.f".as_slice(), b"AS", b"f", b"TEXT"]),
    }
    assert_eq!(client.command(&create).unwrap(), b"+OK\r\n");
    let expected = [
        b"*2\r\n:1\r\n$".as_slice(),
        DOCUMENT.len().to_string().as_bytes(),
        b"\r\n",
        DOCUMENT,
        b"\r\n",
    ]
    .concat();
    assert_eq!(
        client
            .command(&[b"FT.SEARCH", b"destination", b"before", b"NOCONTENT"])
            .unwrap(),
        expected
    );
    assert_eq!(document_rows(&store.image()).len(), 1);
}

fn run_command(
    client: &mut EmbeddedConnection<'_, '_>,
    command: &[&[u8]],
    expected: &[u8],
    staged: bool,
) {
    if staged {
        assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            client
                .command(&[b"SET", b"surrounding:before", b"yes"])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
        assert_eq!(
            client
                .command(&[b"SET", b"surrounding:after", b"yes"])
                .unwrap(),
            b"+QUEUED\r\n"
        );
        let reply = [b"*3\r\n+OK\r\n".as_slice(), expected, b"+OK\r\n"].concat();
        assert_eq!(client.command(&[b"EXEC"]).unwrap(), reply);
    } else {
        assert_eq!(client.command(command).unwrap(), expected);
    }
}

fn exercise(store: &impl Inspect, runtime: &EmbeddedCommands<'_>, staged: bool) {
    let mut client = runtime.connect(RespVersion::Resp2);
    for kind in [Kind::Hash, Kind::Json] {
        for case in cases() {
            seed(store, &mut client, kind);
            if case.name == "bitop-roaring" {
                assert_eq!(
                    client
                        .command(&[b"CONFIG", b"SET", b"bitmap-default-roaring", b"yes"])
                        .unwrap(),
                    b"+OK\r\n"
                );
            }
            let before = store.image();
            // Conditional no-ops retain their reply and publish no source,
            // destination, deadline, protection or index change.
            run_command(
                &mut client,
                &[
                    b"MSETEX", b"2", ORDINARY, b"partial", b"missing", b"unused", b"XX",
                ],
                b":0\r\n",
                staged,
            );
            let after_noop = store.image();
            for (key, value) in &before {
                assert_eq!(after_noop.get(key), Some(value));
            }
            let before_failure = store.image();
            run_command(
                &mut client,
                &[b"BITOP", b"OR", DOCUMENT, OUTSIDE],
                b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
                staged,
            );
            assert_eq!(store.image(), before_failure);
            run_command(&mut client, &case.command, case.reply, staged);
            let after = store.image();
            assert!(
                document_rows(&after).is_empty(),
                "{kind:?}/{}/staged={staged}: destination changed but committed document projection remained",
                case.name,
            );
            assert_eq!(other_search_rows(&after), other_search_rows(&before));
            assert_eq!(
                client
                    .command(&[b"FT.SEARCH", b"destination", b"*", b"NOCONTENT"])
                    .unwrap(),
                b"*1\r\n:0\r\n",
                "{kind:?}/{}/staged={staged}",
                case.name,
            );
            let target = row(&after, 0, DOCUMENT);
            assert_eq!(target.no_evict, row(&before, 0, DOCUMENT).no_evict);
            assert_eq!(
                target.expires_at,
                case.keep_ttl
                    .then(|| row(&before, 0, DOCUMENT).expires_at)
                    .flatten(),
            );
            assert_eq!(
                Keyspace::select(store, 0).key_type(DOCUMENT).unwrap(),
                case.kind
            );
            if case.changes_ordinary {
                assert_eq!(
                    Keyspace::select(store, 0).get(ORDINARY).unwrap().unwrap(),
                    b"last"
                );
                assert_eq!(
                    row(&after, 0, ORDINARY).expires_at,
                    row(&before, 0, ORDINARY).expires_at
                );
            } else {
                assert_eq!(row(&after, 0, ORDINARY), row(&before, 0, ORDINARY));
            }
            for key in [OUTSIDE, BYTES, SORTED] {
                assert_eq!(row(&after, 0, key), row(&before, 0, key));
            }
            assert_eq!(row(&after, 1, DOCUMENT), row(&before, 1, DOCUMENT));
        }
    }
}

fn all_stores(staged: bool) {
    let memory = ByteStore::new(4);
    exercise(&memory, &EmbeddedCommands::memory(&memory), staged);
    let directory = std::env::temp_dir().join(format!(
        "nazo-search-destination-admission-{}-{staged}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    {
        let write = nazo_state::WriteStore::open(directory.join("write")).unwrap();
        exercise(&write, &EmbeddedCommands::write(&write), staged);
        let sync = nazo_state::DurableStore::open(directory.join("sync")).unwrap();
        exercise(&sync, &EmbeddedCommands::sync(&sync), staged);
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn destination_replacement_retires_hash_and_json_postings_with_source_write() {
    all_stores(false);
}

#[test]
fn staged_destination_replacement_retires_hash_and_json_postings_with_source_write() {
    all_stores(true);
}
