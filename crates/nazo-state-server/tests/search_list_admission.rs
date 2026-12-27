//! Service admission must not reborrow staged rows from a native byte editor.
//! Run both without core Search and with core Search unified in by another
//! consumer. The service capability remains absent in either configuration.
#![cfg(not(feature = "search"))]

use nazo_state::{ByteStore, Change, DatabaseId, Keyspace, TransactionEdit, native::NativeBackend};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CATALOG: &[u8] = b"opaque catalog: list edits must preserve these bytes";
const LISTS: [&[u8]; 3] = [b"direct-list", b"multi-list", b"lua-list"];
const TAILS: [&[u8]; 3] = [b"direct-final", b"multi-final", b"lua-final"];
type Row = (Vec<u8>, Option<Instant>, bool);

fn row(store: &impl NativeBackend, key: &[u8]) -> Row {
    DatabaseId(0).with_key(key, |physical| {
        store
            .native_entry(physical, |entry| {
                let entry = entry.expect("fixture key must exist");
                (entry.value.to_vec(), entry.expires_at, entry.no_evict)
            })
            .unwrap()
    })
}

fn catalog(store: &impl NativeBackend) -> Vec<u8> {
    store
        .native_read(b"\xffFT", |value| value.unwrap().to_vec())
        .unwrap()
}

fn seed(store: &impl NativeBackend) {
    let native = Keyspace::select(store, 0);
    native.hset(b"document", b"field", b"protected").unwrap();
    for key in LISTS {
        assert_eq!(native.rpush(key, &[b"seed"]).unwrap(), 1);
    }
    let deadline = Instant::now() + Duration::from_secs(3600);
    for key in [b"document".as_slice(), LISTS[0], LISTS[1], LISTS[2]] {
        DatabaseId(0).with_key(key, |physical| {
            store
                .native_transaction(&[physical], |_| {
                    Ok((
                        vec![TransactionEdit::Metadata {
                            expires_at: Some(deadline),
                            no_evict: true,
                        }],
                        (),
                    ))
                })
                .unwrap();
        });
    }
    // Bootstrap opaque native metadata through the raw storage contract. A
    // reduced service cannot create or decode this catalog itself.
    store
        .native_transaction(&[b"\xffFT"], |_| {
            Ok((vec![Change::set(CATALOG.to_vec()).into()], ()))
        })
        .unwrap();
    assert_eq!(catalog(store), CATALOG);
    assert!(store.native_opaque_search_catalog());
}

fn final_state(store: &impl NativeBackend) {
    let native = Keyspace::select(store, 0);
    for (key, tail) in LISTS.into_iter().zip(TAILS) {
        let expected = if key == LISTS[2] && !cfg!(feature = "lua") {
            vec![b"seed".to_vec()]
        } else {
            vec![b"seed".to_vec(), tail.to_vec()]
        };
        assert_eq!(native.lrange(key, 0, -1).unwrap(), expected, "{key:?}");
        let (_, deadline, no_evict) = row(store, key);
        assert!(deadline.is_some_and(|at| at > Instant::now()));
        assert!(no_evict);
    }
    assert_eq!(
        native.hget(b"document", b"field").unwrap(),
        Some(b"protected".to_vec())
    );
    let (_, deadline, no_evict) = row(store, b"document");
    assert!(deadline.is_some_and(|at| at > Instant::now()));
    assert!(no_evict);
    assert_eq!(catalog(store), CATALOG);
    assert!(store.native_opaque_search_catalog());
    assert!(!native.exists(b"absent-list").unwrap());
}

fn exercise(runtime: &EmbeddedCommands<'_>, store: &impl NativeBackend, version: RespVersion) {
    let protected = row(store, b"document");
    let metadata: Vec<_> = LISTS
        .iter()
        .map(|key| {
            let (_, deadline, no_evict) = row(store, key);
            (deadline, no_evict)
        })
        .collect();
    let mut client = runtime.connect(version);
    let wrong_type = client
        .command(&[b"LPUSH", b"document", b"forbidden"])
        .unwrap();
    assert!(wrong_type.starts_with(b"-WRONGTYPE"), "{wrong_type:?}");
    let missing_search = client
        .command(&[b"HSET", b"document", b"field", b"forbidden"])
        .unwrap();
    assert!(
        missing_search.starts_with(b"-ERR search capability required"),
        "{missing_search:?}"
    );
    assert_eq!(row(store, b"document"), protected);

    // These ordinary list edits remain legal with an opaque catalog. The
    // same API also covers empty/no-op byte edits and a write after an error.
    assert_eq!(
        client.command(&[b"RPUSH", LISTS[0], b"discarded"]).unwrap(),
        b":2\r\n"
    );
    assert_eq!(
        client.command(&[b"LPUSH", LISTS[0], b"head"]).unwrap(),
        b":3\r\n"
    );
    assert_eq!(
        client.command(&[b"LPOP", LISTS[0]]).unwrap(),
        b"$4\r\nhead\r\n"
    );
    assert_eq!(
        client.command(&[b"LTRIM", LISTS[0], b"0", b"0"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        client.command(&[b"RPUSHX", LISTS[0], TAILS[0]]).unwrap(),
        b":2\r\n"
    );
    assert_eq!(
        client
            .command(&[b"LPUSHX", b"absent-list", b"ignored"])
            .unwrap(),
        b":0\r\n"
    );

    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    let queued: &[&[&[u8]]] = &[
        &[b"RPUSH", LISTS[1], b"discarded"],
        &[b"LPUSH", LISTS[1], b"head"],
        &[b"LPOP", LISTS[1]],
        &[b"LTRIM", LISTS[1], b"0", b"0"],
        &[b"RPUSHX", LISTS[1], TAILS[1]],
        &[b"LPUSH", b"document", b"forbidden"],
        &[b"HSET", b"document", b"field", b"forbidden"],
        &[b"LPUSHX", b"absent-list", b"ignored"],
        &[b"PING"],
    ];
    for command in queued {
        assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
    }
    let mut expected = b"*9\r\n:2\r\n:3\r\n$4\r\nhead\r\n+OK\r\n:2\r\n".to_vec();
    expected.extend_from_slice(&wrong_type);
    expected.extend_from_slice(&missing_search);
    expected.extend_from_slice(b":0\r\n+PONG\r\n");
    assert_eq!(client.command(&[b"EXEC"]).unwrap(), expected);
    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert_eq!(row(store, b"document"), protected);

    let script = b"local n=redis.call('RPUSH',KEYS[1],'discarded'); local h=redis.call('LPUSH',KEYS[1],'lua-head'); local v=redis.call('LPOP',KEYS[1]); redis.call('LTRIM',KEYS[1],0,0); redis.call('RPUSHX',KEYS[1],'lua-final'); local wrong=redis.pcall('LPUSH',KEYS[2],'forbidden'); local denied=redis.pcall('HSET',KEYS[2],'field','forbidden'); local protected=string.find(denied.err,'search capability required',1,true) and 'protected' or 'unprotected'; return {n,h,v,redis.call('LRANGE',KEYS[1],0,-1),string.sub(wrong.err,1,9),protected}";
    #[cfg(not(feature = "lua"))]
    let lua_before = row(store, LISTS[2]);
    let reply = client
        .command(&[b"EVAL", script, b"2", LISTS[2], b"document"])
        .unwrap();

    #[cfg(not(feature = "lua"))]
    {
        let mut expected = b"-ERR unknown command 'EVAL', with args beginning with: '".to_vec();
        expected.extend_from_slice(&script[..128]);
        expected.extend_from_slice(b"' \r\n");
        assert_eq!(reply, expected);
        assert_eq!(row(store, LISTS[2]), lua_before);
    }
    #[cfg(feature = "lua")]
    assert_eq!(
        reply,
        b"*6\r\n:2\r\n:3\r\n$8\r\nlua-head\r\n*2\r\n$4\r\nseed\r\n$9\r\nlua-final\r\n$9\r\nWRONGTYPE\r\n$9\r\nprotected\r\n"
    );

    assert_eq!(client.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    assert_eq!(row(store, b"document"), protected);
    for (key, expected) in LISTS.into_iter().zip(metadata) {
        let (_, deadline, no_evict) = row(store, key);
        assert_eq!((deadline, no_evict), expected, "{key:?}");
    }
    final_state(store);
}

#[test]
fn search_capability_list_byte_edits_do_not_reborrow_staged_memory() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        seed(&store);
        exercise(&EmbeddedCommands::memory(&store), &store, version);
    }
}

#[test]
fn search_capability_list_byte_edits_survive_write_and_sync_reopen() {
    macro_rules! one {
        ($sync:literal, $runtime:path, $version:expr) => {{
            let version = $version;
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "nazo-search-list-admission-{}-{}-{version:?}-{nonce}",
                std::process::id(),
                $sync,
            ));
            std::fs::create_dir(&directory).unwrap();
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory).unwrap();
                seed(&store);
                store.checkpoint().unwrap();
            }
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory).unwrap();
                exercise(&$runtime(&store), &store, version);
                // No explicit checkpoint after the edits: reopen also checks
                // commands accepted after the opaque catalog snapshot.
            }
            {
                let store = nazo_state::PersistentStore::<$sync>::open(&directory).unwrap();
                final_state(&store);
                let runtime = $runtime(&store);
                let mut client = runtime.connect(version);
                assert_eq!(
                    client.command(&[b"RPUSH", b"after-reopen", b"ok"]).unwrap(),
                    b":1\r\n"
                );
                let denied = client
                    .command(&[b"HSET", b"document", b"field", b"forbidden"])
                    .unwrap();
                assert!(
                    denied.starts_with(b"-ERR search capability required"),
                    "{denied:?}"
                );
                assert_eq!(catalog(&store), CATALOG);
            }
            // Failed tests retain their owned directory for diagnosis.
            std::fs::remove_dir_all(directory).unwrap();
        }};
    }
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        one!(false, EmbeddedCommands::write, version);
        one!(true, EmbeddedCommands::sync, version);
    }
}
