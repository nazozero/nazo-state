use super::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

#[test]
fn recycling_classes_and_deadlines_preserves_every_byte() {
    let m = Memory::new(1);
    let mut oracle = BTreeMap::new();
    let future = Instant::now() + Duration::from_secs(3600);
    let past = Instant::now();
    let widths = [
        0, 1, 7, 8, 15, 16, 63, 64, 255, 256, 257, 319, 511, 1024, 3500, 4095, 4096, 4097, 16384,
    ];
    for pass in 0..6usize {
        for n in 0..768usize {
            let id = (n * 509 + pass * 29) % 768;
            let k = id.to_be_bytes();
            if pass > 0 && n % 5 == 0 {
                let old = oracle.remove(&k);
                assert_eq!(
                    m.delete(&k).unwrap(),
                    old.is_some_and(|(_v, t)| t != Some(past))
                );
            } else {
                let size = if pass == 0 {
                    64
                } else {
                    widths[(pass + n) % widths.len()]
                };
                let v = vec![(id ^ pass) as u8; size];
                let at = match n % 9 {
                    0 => Some(past),
                    1 | 2 => Some(future),
                    _ => None,
                };
                m.put(&k, &v, at).unwrap();
                oracle.insert(k, (v, at));
            }
        }
        m.sweep().unwrap();
        oracle.retain(|_, (_v, t)| *t != Some(past));
        for n in 0..768usize {
            let key = n.to_be_bytes();
            m.update(&key, |entry| {
                let got = entry.map(|v| (v.value, v.expires_at));
                assert_eq!(got, oracle.get(&key).map(|(v, t)| (v.as_slice(), *t)));
                (Change::Keep, ())
            })
            .unwrap();
        }
    }
    m.put(b"", b"", Some(future)).unwrap();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        m.update::<()>(b"", |_| panic!("callback"))
    }));
    assert!(panic.is_err());
    assert!(!m.expire_if(b"", None, |_| false).unwrap());
    m.update(b"", |e| {
        assert_eq!(e.unwrap().expires_at, Some(future));
        (Change::Keep, ())
    })
    .unwrap();
    assert!(
        m.expire_if(b"", Some(past), |old| old == Some(future))
            .unwrap()
    );
    assert!(m.get(b"", |e| e.is_none()).unwrap());
    m.sweep().unwrap();
    m.put(b"", b"\0\xff", None).unwrap();
    assert!(m.get(b"", |e| e == Some(b"\0\xff")).unwrap());
}

// Use the trait explicitly: Memory also has an inherent put method, which
// does not exercise the command-service admission boundary.
#[test]
fn service_put_preserves_deadlines_metadata_and_watch_publications() {
    use nazo_state::native::{Native, encode_string};
    use std::sync::{Arc, Mutex};

    for key in [b"short".as_slice(), b"long:service:replacement:metadata"] {
        for width in [32, 4096] {
            let store = Memory::new(1);
            let native = Native::new(&store);
            let deadline = Instant::now() + Duration::from_secs(3600);
            let old = encode_string(&vec![b'x'; width]).into_owned();
            let value = encode_string(&vec![b'y'; width + 193]).into_owned();
            Engine::put(&store, key, &old, Some(deadline)).unwrap();
            assert_eq!(native.set_no_evict(key, true).unwrap(), Some(true));

            // First exercise the source without a WATCH or publication observer.
            Engine::put(&store, key, &value, None).unwrap();
            Engine::entry(&store, key, |entry| {
                let entry = entry.unwrap();
                assert_eq!(entry.value, value);
                assert_eq!(entry.expires_at, None);
                assert!(entry.no_evict);
            })
            .unwrap();

            let events = Arc::new(Mutex::new(Vec::new()));
            let recorded = events.clone();
            let observer: Arc<nazo_state::KeyObserver> = Arc::new(move |key, kind| {
                recorded.lock().unwrap().push((key.to_vec(), kind));
            });
            store.observe_keys(&observer);
            for at in [Some(deadline), None, None] {
                let watches = store.watch_keys(&[key]).unwrap();
                Engine::put(&store, key, &value, at).unwrap();
                Engine::entry(&store, key, |entry| {
                    let entry = entry.unwrap();
                    assert_eq!(entry.value, value);
                    assert_eq!(
                        entry.expires_at, at,
                        "service put changed the requested deadline"
                    );
                    assert!(entry.no_evict);
                })
                .unwrap();
                assert!(!watches[0].unchanged_at(Instant::now()));
            }
            assert_eq!(
                *events.lock().unwrap(),
                vec![(key.to_vec(), nazo_state::KeyPublication::Write); 3]
            );
        }
    }
}

#[test]
fn service_put_publication_unwind_preserves_the_previous_row() {
    use nazo_state::native::Native;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    for (key, width) in [
        (b"short".as_slice(), 32),
        (b"heap".as_slice(), 4096),
        (b"long:service:replacement:unwind".as_slice(), 257),
    ] {
        let store = Memory::new(1);
        let old = vec![b'x'; width];
        let next = vec![b'y'; width + 193];
        let deadline = Instant::now() + Duration::from_secs(3600);
        Engine::put(&store, key, &old, Some(deadline)).unwrap();
        Native::new(&store).set_no_evict(key, true).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        // Deliberate fault injection. Production observers must not unwind.
        let observer: Arc<nazo_state::KeyObserver> = Arc::new(move |_, _| {
            seen.fetch_add(1, Ordering::Relaxed);
            panic!("service put publication fault");
        });
        store.observe_keys(&observer);
        let before = store.memory_usage();
        let result = catch_unwind(AssertUnwindSafe(|| {
            Engine::put(&store, key, &next, None).unwrap()
        }));
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        Engine::entry(&store, key, |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, old);
            assert_eq!(entry.expires_at, Some(deadline));
            assert!(entry.no_evict);
        })
        .unwrap();
        assert_eq!(store.memory_usage(), before);
        drop(observer);
        Engine::put(&store, key, &next, None).unwrap();
        assert_eq!(store.get_owned(key), Some(next));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn service_put_preserves_expiry_controls_for_expired_predecessors() {
    use nazo_state::native::{Native, encode_string};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let controls = [
        "ordinary",
        "paused",
        "elapsed",
        "disabled",
        #[cfg(feature = "replication")]
        "replica",
        #[cfg(feature = "replication")]
        "replica_paused",
    ];
    for control in controls {
        for expired in [false, true] {
            for observed in [false, true] {
                let store = Memory::new(1);
                let native = Native::new(&store);
                native.set(b"key", b"old").unwrap();
                native.set_no_evict(b"key", true).unwrap();
                let deadline = if expired {
                    Instant::now() - Duration::from_secs(60)
                } else {
                    Instant::now() + Duration::from_secs(3600)
                };
                store.expire(b"key", Some(deadline)).unwrap();
                match control {
                    "paused" => {
                        Engine::set_expiry_pause(&store, store.native_time_millis() + 60_000)
                    }
                    "elapsed" => Engine::set_expiry_pause(&store, 1),
                    "disabled" => store.native_set_active_expiry(false),
                    #[cfg(feature = "replication")]
                    "replica" | "replica_paused" => {
                        Engine::set_replica_mode(&store, true);
                        if control == "replica_paused" {
                            Engine::set_expiry_pause(&store, store.native_time_millis() + 60_000);
                        }
                    }
                    _ => {}
                }
                // Register only after setup. A WATCH of an already expired row
                // could already be invalid, so use the actual Write publication.
                let calls = Arc::new(AtomicUsize::new(0));
                let published = calls.clone();
                let observer: Arc<nazo_state::KeyObserver> = Arc::new(move |key, kind| {
                    assert_eq!(key, b"key");
                    assert_eq!(kind, nazo_state::KeyPublication::Write);
                    published.fetch_add(1, Ordering::Relaxed);
                });
                if observed {
                    store.observe_keys(&observer);
                }
                Engine::put(&store, b"key", &encode_string(b"replacement"), None).unwrap();
                assert_eq!(
                    calls.load(Ordering::Relaxed),
                    usize::from(observed),
                    "control={control}, expired={expired}, observed={observed}"
                );
                assert_eq!(
                    native.get(b"key").unwrap().as_deref(),
                    Some(b"replacement".as_slice())
                );
                assert_eq!(native.pttl(b"key").unwrap(), -1);
                assert_eq!(native.no_evict(b"key").unwrap(), Some(!expired));
                let lazy = !matches!(control, "paused" | "replica" | "replica_paused");
                assert_eq!(Engine::lazy_expiry_enabled(&store), lazy);
                assert_eq!(
                    store.native_active_expiry_enabled(),
                    lazy && control != "disabled"
                );
            }
        }
    }
}

#[test]
fn service_put_rearms_and_retires_real_subexpiry_alarms() {
    use nazo_state::native::{HashExpireCondition, Native, encode_string};

    let source = Memory::new(1);
    let template = Native::new(&source);
    template.hset(b"template", b"field", b"value").unwrap();
    template
        .hfield_expire(
            b"template",
            &[b"field"],
            Some(source.native_time_millis() + 3_600_000),
            HashExpireCondition::Always,
        )
        .unwrap();
    let timed = source.get_owned(b"template").unwrap();
    assert!(nazo_state::native::has_subexpiry(&timed));

    let store = Memory::new(1);
    let native = Native::new(&store);
    Engine::put(&store, b"key", &timed, None).unwrap();
    assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
    assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
    Engine::put(&store, b"key", &encode_string(b"plain"), None).unwrap();
    assert_eq!(native.sweep_expired_fields(8).unwrap(), 1);
    assert_eq!(native.sweep_expired_fields(8).unwrap(), 0);
    assert_eq!(native.get(b"key").unwrap(), Some(b"plain".to_vec()));
}

#[cfg(feature = "search")]
#[test]
fn service_put_updates_an_active_search_projection() {
    use crate::{embedded::EmbeddedCommands, resp_codec::RespVersion};
    use nazo_state::native::encode_string;

    let store = Memory::new(1);
    let runtime = EmbeddedCommands::memory(&store);
    let mut connection = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        connection
            .command(&[
                b"FT.CREATE",
                b"idx",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"d:",
                b"SCHEMA",
                b"title",
                b"TEXT",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        connection
            .command(&[b"HSET", b"d:one", b"title", b"needle"])
            .unwrap(),
        b":1\r\n"
    );
    let hash = store.get_owned(b"d:one").unwrap();
    let search: &[&[u8]] = &[b"FT.SEARCH", b"idx", b"needle", b"NOCONTENT"];
    assert_eq!(
        connection.command(search).unwrap(),
        b"*2\r\n:1\r\n$5\r\nd:one\r\n"
    );

    Engine::put(&store, b"d:one", &encode_string(b"ordinary"), None).unwrap();
    assert_eq!(connection.command(search).unwrap(), b"*1\r\n:0\r\n");
    let deadline = Instant::now() + Duration::from_secs(3600);
    Engine::put(&store, b"d:one", &hash, Some(deadline)).unwrap();
    assert_eq!(
        connection.command(search).unwrap(),
        b"*2\r\n:1\r\n$5\r\nd:one\r\n"
    );
    Engine::entry(&store, b"d:one", |entry| {
        assert_eq!(entry.unwrap().expires_at, Some(deadline));
    })
    .unwrap();
    Engine::put(&store, b"d:one", &hash, None).unwrap();
    assert_eq!(
        connection.command(search).unwrap(),
        b"*2\r\n:1\r\n$5\r\nd:one\r\n"
    );
    Engine::entry(&store, b"d:one", |entry| {
        assert_eq!(entry.unwrap().expires_at, None);
    })
    .unwrap();
}

#[cfg(not(feature = "search"))]
#[test]
fn service_put_requires_the_service_search_capability_for_stored_documents() {
    use nazo_state::native::{Native, catalog, encode_string};

    let store = Memory::new(1);
    Native::new(&store)
        .hset(b"doc", b"field", b"value")
        .unwrap();
    let before = store.get_owned(b"doc").unwrap();
    let catalog_image = b"[[],[],[]]".as_slice();
    store.set(catalog::SEARCH, catalog_image);
    let plain = encode_string(b"ordinary");
    for at in [None, Some(Instant::now() + Duration::from_secs(3600))] {
        let error = Engine::put(&store, b"doc", &plain, at)
            .expect_err("a service without Search admitted replacement of a stored document");
        assert!(catalog::missing_search(&error));
        assert_eq!(store.get_owned(b"doc").as_deref(), Some(before.as_slice()));
        assert_eq!(
            store.get_owned(catalog::SEARCH).as_deref(),
            Some(catalog_image)
        );
    }
    Engine::put(&store, b"plain", &plain, None).unwrap();
    assert_eq!(
        Native::new(&store).get(b"plain").unwrap(),
        Some(b"ordinary".to_vec())
    );
}
