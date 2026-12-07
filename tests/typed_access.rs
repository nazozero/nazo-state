use nazo_state::{ByteStore, Change, Codec, NazoState, TypedStore};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};

// An application-defined versioned wire format. The read view borrows the
// variable-length field directly; this one decoder also works on another
// language's bytes. `encode` rejects invalid application state.
struct Label(String);
impl Codec for Label {
    type Encoded<'a> = Vec<u8>;
    type View<'a> = &'a str;

    fn encode(&self) -> io::Result<Vec<u8>> {
        if self.0.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty label"));
        }
        let mut output = Vec::with_capacity(1 + self.0.len());
        output.push(1);
        output.extend_from_slice(self.0.as_bytes());
        Ok(output)
    }
    fn decode(bytes: &[u8]) -> io::Result<&str> {
        let Some((&1, payload)) = bytes.split_first() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown label version",
            ));
        };
        str::decode(payload)
    }
}

#[test]
fn snapshot_projects_each_selected_position_from_its_borrowed_wire_bytes() -> io::Result<()> {
    let raw = Arc::new(ByteStore::new(4));
    let view = TypedStore::<str, Label>::from_bytes(raw.clone());
    view.set("first", &Label("valid".into()))?;
    raw.set(b"partial", &[3, 0xff]);
    raw.put(b"expired", &[7], Some(Instant::now()))?;
    view.read_many(
        &["first", "partial", "absent", "partial", "expired"],
        |snapshot| {
            assert_eq!(snapshot.get(0)?, Some("valid"));
            assert!(snapshot.get(1).is_err());
            let field = |v: &[u8]| Ok(v[0]);
            assert_eq!(snapshot.project(1, field)?, Some(3));
            assert_eq!(
                snapshot.project(2, |_| -> io::Result<u8> { panic!() })?,
                None
            );
            assert_eq!(
                snapshot.project(4, |_| -> io::Result<u8> { panic!() })?,
                None
            );
            assert!(std::panic::catch_unwind(|| snapshot.project(5, field)).is_err());
            let borrowed = snapshot.project(3, |v| Ok(&v[..1]))?.unwrap();
            assert_eq!(borrowed, &[3]);
            assert_eq!(
                snapshot.project(1, |v| Ok(v.as_ptr()))?,
                Some(borrowed.as_ptr())
            );
            assert!(
                snapshot
                    .project(1, |_| Err::<u8, _>(io::ErrorKind::InvalidData.into()))
                    .is_err()
            );
            Ok(())
        },
    )?;
    Ok(())
}

#[test]
fn portable_keys_and_embedded_nulls_share_exact_bytes() -> io::Result<()> {
    let db = NazoState::new();
    let typed = db.collection::<u64, str>("labels");
    let raw = db.bytes("labels");
    let k = 0x1122_3344_5566_7788;
    let bytes = [0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11];
    typed.set(&k, "广\0东")?;
    assert_eq!(raw.get_owned(&bytes).as_deref(), Some("广\0东".as_bytes()));
    raw.set(&bytes, b"\xff");
    assert_eq!(
        typed
            .read(&k, |_| panic!("invalid wire reached callback"))
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert!(typed.contains_key(&k)?);
    assert!(typed.delete(&k)?);
    assert!(!typed.contains_key(&k)?);
    assert_eq!(i32::decode(&[0xfe, 0xff, 0xff, 0xff])?, -2);
    assert!(u32::decode(&[1, 0]).is_err());
    Ok(())
}

#[test]
fn scoped_borrow_and_owned_large_payload_transfer() -> io::Result<()> {
    let db = NazoState::new();
    let typed = db.collection::<u64, Vec<u8>>("blobs");
    let value = vec![0x9c; 16 * 1024];
    let address = value.as_ptr();
    typed.set_owned(&17, value)?;
    typed.read(&17, |stored| {
        let stored = stored.unwrap();
        assert_eq!(stored.as_ptr(), address);
        assert_eq!(stored.len(), 16 * 1024);
    })?;
    // Validate that a custom decoder can return a subslice, without
    // allocating a String or imposing a wire envelope on a raw reader.
    let labels = db.collection::<str, Label>("labels");
    labels.set_owned("door", Label("open".into()))?;
    let raw_body = labels
        .raw()
        .read(b"door", |entry| entry.unwrap()[1..].as_ptr());
    labels.read("door", |v| assert_eq!(v.unwrap().as_ptr(), raw_body))?;
    Ok(())
}

#[test]
fn fixed_integer_overwrite_reuses_heap_storage() -> io::Result<()> {
    let raw = Arc::new(ByteStore::new(1));
    let counters = TypedStore::<str, u64>::from_bytes(Arc::clone(&raw));
    // A large predecessor put this key in a heap row. Exercise both an
    // otherwise empty compact bank and one containing an unrelated key.
    raw.set(b"counter", &[0; 1024]);
    counters.set("counter", &0)?;
    let at = Instant::now() + Duration::from_secs(60);
    counters.expire("counter", Some(at))?;
    for expected in 1..=2 {
        let before = raw.read(b"counter", |bytes| bytes.unwrap().as_ptr());
        counters.update("counter", |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.expires_at, Some(at));
            Ok((
                Change::Put {
                    value: entry.value + 1,
                    expires_at: entry.expires_at,
                },
                (),
            ))
        })?;
        raw.read(b"counter", |bytes| {
            let bytes = bytes.unwrap();
            assert_eq!(bytes, &u64::to_le_bytes(expected));
            assert_eq!(bytes.as_ptr(), before);
        });
        raw.set(b"other", b"x");
    }
    Ok(())
}

#[test]
fn failed_decode_callback_or_late_encode_preserves_transaction_and_ttl() -> io::Result<()> {
    let labels = TypedStore::<str, Label>::from_bytes(Arc::new(ByteStore::new(1)));
    labels.set("a", &Label("red".into()))?;
    labels.set("b", &Label("blue".into()))?;
    let at = Instant::now() + Duration::from_secs(60);
    labels.expire("a", Some(at))?;
    labels
        .transaction(["a", "b"], |[a, b]| {
            assert_eq!(a.unwrap().expires_at, Some(at));
            assert_eq!(b.unwrap().value, "blue");
            Ok((
                [
                    Change::set(Label("yellow".into())),
                    Change::set(Label(String::new())),
                ],
                (),
            ))
        })
        .unwrap_err();
    // User code may fail or unwind during conversion to an owned wire buffer.
    // At this point no staged value or deadline has been published.
    let before = labels.raw().get_owned(b"a");
    assert_eq!(before.as_deref(), Some(&b"\x01red"[..]));
    assert_eq!(labels.raw().expiration(b"a"), Some(Some(at)));
    labels
        .update("a", |_| {
            Err::<(Change<Label>, ()), _>(io::Error::other("rejected"))
        })
        .unwrap_err();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: io::Result<()> = labels.update("a", |_| panic!("user callback"));
        }))
        .is_err()
    );
    labels.raw().set(b"b", b"\0bad");
    labels
        .transaction(["a", "b"], |_| -> io::Result<([Change<Label>; 2], ())> {
            panic!("malformed data reached callback")
        })
        .unwrap_err();
    assert_eq!(labels.raw().get_owned(b"a"), before);
    assert_eq!(labels.raw().expiration(b"a"), Some(Some(at)));
    assert!(labels.read_many(&["a", "b", "a", "missing"], |snapshot| {
        assert_eq!(snapshot.len(), 4);
        assert!(snapshot.get(1).is_err());
        assert_eq!(snapshot.get(2)?, Some("red"));
        assert_eq!(snapshot.get(3)?, None);
        Ok(snapshot.get(0)? == Some("red"))
    })?);
    assert!(
        labels
            .transaction(["a", "a"], |_| -> io::Result<([Change<Label>; 2], ())> {
                panic!("duplicate key reached callback")
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn concurrent_read_modify_write_and_wire_aliases_are_linearizable() -> io::Result<()> {
    let db = NazoState::new();
    let typed = db.collection::<str, u64>("counts");
    let raw = db.bytes("counts");
    std::thread::scope(|scope| {
        for i in 0..4 {
            let (typed, raw) = (&typed, &raw);
            scope.spawn(move || {
                for _ in 0..500 {
                    if i % 2 == 0 {
                        typed
                            .update("n", |v| Ok((Change::set(v.map_or(1, |v| v.value + 1)), ())))
                            .unwrap();
                    } else {
                        raw.update(b"n", |v| {
                            (
                                Change::set(
                                    v.map_or(1, |v| u64::decode(v.value).unwrap() + 1)
                                        .to_le_bytes()
                                        .to_vec(),
                                ),
                                (),
                            )
                        })
                        .unwrap();
                    }
                }
            });
        }
    });
    assert_eq!(typed.read("n", |v| v)?, Some(2000));
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn durable_typed_updates_and_raw_access_recover_one_transaction_prefix() -> io::Result<()> {
    struct Fixed<const N: usize>([u8; N]);
    impl<const N: usize> Codec for Fixed<N> {
        type Encoded<'a> = [u8; N];
        type View<'a> = &'a [u8; N];

        fn encode(&self) -> io::Result<[u8; N]> {
            Ok(self.0)
        }
        fn into_encoded(self) -> io::Result<impl nazo_state::OwnedBytes> {
            Ok(self.0)
        }
        fn decode(bytes: &[u8]) -> io::Result<&[u8; N]> {
            bytes
                .try_into()
                .map_err(|_| io::ErrorKind::InvalidData.into())
        }
    }
    fn write_fixed<const N: usize, const SYNC: bool>(
        raw: &Arc<nazo_state::PersistentStore<SYNC>>,
    ) -> io::Result<()> {
        let typed = raw.typed::<[u8], Fixed<N>>();
        let key = [N as u8];
        typed.set_owned(&key, Fixed([0; N]))?;
        typed.update(&key, |old| {
            assert_eq!(old.unwrap().value, &[0; N]);
            let next = std::array::from_fn(|i| i as u8 + 1);
            Ok((Change::set(Fixed(next)), ()))
        })?;
        typed.update(&key, |_| Ok((Change::Keep, ())))?;
        let rejected = typed.update::<()>(&key, |_| Err(io::Error::other("reject")));
        assert!(rejected.is_err());
        Ok(())
    }
    fn check<const SYNC: bool>() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("nazo-codec-{}-{SYNC}", std::process::id()));
        std::fs::create_dir(&root)?;
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let directory = Cleanup(root);
        {
            let raw = Arc::new(nazo_state::PersistentStore::<SYNC>::open_with_shards(
                &directory.0,
                4,
            )?);
            let labels = raw.typed::<str, Label>();
            labels.transaction(["a", "b"], |_| {
                Ok((
                    [
                        Change::set(Label("first".into())),
                        Change::set(Label("second".into())),
                    ],
                    (),
                ))
            })?;
            labels.raw().put(b"b", b"\x01foreign", None)?;
            labels
                .transaction(["a", "b"], |_| {
                    Ok(([Change::Delete, Change::set(Label(String::new()))], ()))
                })
                .unwrap_err();
            raw.durability_barrier()?;
            raw.checkpoint()?;
            write_fixed::<0, SYNC>(&raw)?;
            write_fixed::<23, SYNC>(&raw)?;
            write_fixed::<24, SYNC>(&raw)?;
            write_fixed::<25, SYNC>(&raw)?;
        }
        let reopened = Arc::new(nazo_state::PersistentStore::<SYNC>::open_with_shards(
            &directory.0,
            4,
        )?);
        let view = reopened.typed::<str, Label>();
        assert!(view.read("a", |v| v == Some("first"))?);
        assert!(view.read("b", |v| v == Some("foreign"))?);
        for width in [0, 23, 24, 25] {
            let expected: Vec<u8> = (1..=width).collect();
            reopened.read(&[width], |bytes| {
                assert_eq!(bytes, Some(expected.as_slice()));
            })?;
        }
        Ok(())
    }
    check::<true>()?;
    check::<false>()
}

#[test]
fn panicking_application_encoder_cannot_publish_a_value_or_a_deadline() {
    struct Record;
    struct Wire;
    impl AsRef<[u8]> for Wire {
        fn as_ref(&self) -> &[u8] {
            b"staged"
        }
    }
    impl From<Wire> for Vec<u8> {
        fn from(_: Wire) -> Self {
            panic!("application conversion failed")
        }
    }
    impl Codec for Record {
        type Encoded<'a> = Wire;
        type View<'a> = &'a [u8];
        fn encode(&self) -> io::Result<Wire> {
            Ok(Wire)
        }
        fn decode(bytes: &[u8]) -> io::Result<&[u8]> {
            Ok(bytes)
        }
    }
    let db = TypedStore::<str, Record>::from_bytes(Arc::new(ByteStore::new(1)));
    let at = Some(Instant::now() + Duration::from_secs(3600));
    let value = vec![99; 16 * 1024];
    db.raw().put(b"x", &value, at).unwrap();
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        db.update("x", |_| Ok((Change::set(Record), ()))).unwrap();
    }));
    assert!(unwind.is_err());
    assert_eq!(db.raw().expiration(b"x"), Some(at));
    assert_eq!(db.raw().get_owned(b"x"), Some(value));
}

#[cfg(feature = "postcard-codec")]
#[test]
fn serde_records_are_unframed_and_invalid_wire_cannot_mutate_a_value() -> io::Result<()> {
    use nazo_state::Postcard;
    use serde::{Deserialize, Serialize};
    #[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
    struct User {
        name: String,
        visits: u32,
    }
    let users = NazoState::new().collection::<u64, Postcard<User>>("users");
    users.set_owned(
        &9,
        Postcard(User {
            name: "Ada".into(),
            visits: 300,
        }),
    )?;
    let encoded = b"\x03Ada\xac\x02";
    assert_eq!(
        users.raw().get_owned(&9_u64.to_le_bytes()).as_deref(),
        Some(&encoded[..])
    );
    users.update(&9, |user| {
        let mut user = user.unwrap().value;
        user.visits += 1;
        Ok((Change::set(Postcard(user)), ()))
    })?;
    assert_eq!(users.read(&9, |user| user.unwrap().visits)?, 301);
    for malformed in [&encoded[..4], &[encoded.as_slice(), &[0]].concat()[..]] {
        users.raw().set(&9_u64.to_le_bytes(), malformed);
        let rejected = users.update(&9, |_| -> io::Result<(Change<Postcard<User>>, ())> {
            panic!("malformed input reached callback")
        });
        assert_eq!(rejected.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            users.raw().get_owned(&9_u64.to_le_bytes()).as_deref(),
            Some(malformed)
        );
    }
    Ok(())
}

#[test]
fn rejected_typed_edits_release_their_guards_before_dropping_application_owners() {
    use std::sync::mpsc;
    use std::time::Duration;
    // A destructor can read the same key after the edit has ended. A bounded
    // rendezvous turns an accidental lock-held drop into a finite test failure.
    struct Probe {
        start: mpsc::Sender<()>,
        finished: mpsc::Receiver<()>,
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            self.start.send(()).unwrap();
            self.finished
                .recv_timeout(Duration::from_secs(2))
                .expect("typed guard held during Drop");
        }
    }
    struct Reject(bool);
    impl nazo_state::Codec for Reject {
        type Encoded<'a> = [u8; 1];
        type View<'a> = ();
        fn encode(&self) -> io::Result<[u8; 1]> {
            if self.0 {
                panic!("injected encoder panic");
            }
            Err(io::Error::other("injected encoder error"))
        }
        fn decode(b: &[u8]) -> io::Result<()> {
            (b == [1])
                .then_some(())
                .ok_or_else(|| io::Error::other("invalid"))
        }
    }
    for transaction in [false, true] {
        for case in ["bad-read", "bad-input", "error", "panic"] {
            let db = nazo_state::NazoState::new();
            let state = db.collection::<str, Reject>("items");
            let raw = db.bytes("items");
            raw.set(b"a", if case.starts_with("bad-") { &[2] } else { &[1] });
            let (start, started) = mpsc::channel();
            let (done, finished) = mpsc::channel();
            let probe = Probe { start, finished };
            std::thread::scope(|scope| {
                let competing = Arc::clone(&raw);
                scope.spawn(move || {
                    started.recv_timeout(Duration::from_secs(5)).unwrap();
                    competing.update(b"a", |_| (Change::Keep, ())).unwrap();
                    done.send(()).unwrap();
                });
                let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if case == "bad-read" {
                        state.read("a", move |_| probe)
                    } else if transaction {
                        state.transaction(["a"], move |_| {
                            Ok(([nazo_state::Change::set(Reject(case == "panic"))], probe))
                        })
                    } else {
                        state.update("a", move |_| {
                            Ok((nazo_state::Change::set(Reject(case == "panic")), probe))
                        })
                    }
                }));
                match (case, attempt) {
                    ("panic", Err(_)) | ("bad-read" | "bad-input" | "error", Ok(Err(_))) => {}
                    _ => panic!("unexpected outcome"),
                }
            });
            assert_eq!(
                raw.get_owned(b"a"),
                Some(vec![if case.starts_with("bad-") { 2 } else { 1 }])
            );
        }
    }
}

#[test]
fn pair_relocates_then_changes_the_other_key_in_one_shard() {
    let db = ByteStore::new(1);
    for id in 0..128u16 {
        let existing = (id + 256).to_le_bytes();
        let inserted = id.to_le_bytes();
        db.set(&existing, &[7]);
        // New width classes and hash-table growth can move the previous bucket.
        let n = [8, 16, 32, 4096][usize::from(id) % 4];
        db.transaction([&inserted, &existing], |[a, b]| {
            assert!(a.is_none());
            assert_eq!(b.unwrap().value, [7]);
            ([Change::set(vec![23; n]), Change::set(vec![11])], ())
        })
        .unwrap();
        assert_eq!(db.get_owned(&inserted).unwrap(), vec![23; n]);
        assert_eq!(db.get_owned(&existing).unwrap(), [11]);
    }
}

#[test]
fn projection_validates_only_the_requested_field_without_full_decode() {
    let db = nazo_state::NazoState::new();
    let records = db.collection::<u32, str>("records");
    let raw = db.bytes("records");
    raw.set(&9u32.to_le_bytes(), &[3, 0xff]);
    assert_eq!(
        records.read(&9, |_| ()).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    let first = |v: &[u8]| {
        v.first()
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing field"))
    };
    assert_eq!(records.read_projected(&9, first).unwrap(), Some(3));
    assert_eq!(
        records
            .read_projected(&10, |_| -> io::Result<u8> {
                panic!("projection on missing record")
            })
            .unwrap(),
        None
    );
    raw.set(&9u32.to_le_bytes(), &[]);
    assert_eq!(
        records.read_projected(&9, first).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn field_edits_preserve_ownership_and_serialize_contenders() -> io::Result<()> {
    let records = NazoState::new().collection::<str, Vec<u8>>("records");
    let key = "record";
    let initial = vec![0x3c; 16 * 1024];
    let address = initial.as_ptr();
    records.set_owned(key, initial)?;
    let at = Instant::now() + Duration::from_secs(60);
    records.expire(key, Some(at))?;
    records.update_field(key, 7, |n: &mut [u8; 8]| {
        *n = 0u64.to_le_bytes();
        Ok(())
    })?;
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..1000 {
                    let updated = records.update_field(key, 7, |n| {
                        *n = (u64::from_le_bytes(*n) + 1).to_le_bytes();
                        Ok(())
                    });
                    assert!(updated.unwrap());
                }
            });
        }
    });
    let out_of_range = records.update_field::<8>(key, usize::MAX, |_| panic!("invalid range"));
    assert_eq!(out_of_range.unwrap_err().kind(), io::ErrorKind::InvalidData);
    let rejected = records.update_field::<8>(key, 7, |n| {
        *n = [7; 8];
        Err(io::Error::other("rejected"))
    });
    assert!(rejected.is_err());
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = records.update_field::<8>(key, 7, |n| {
            *n = [8; 8];
            panic!("rejected")
        });
    }));
    assert!(unwind.is_err());
    assert!(records.update_field::<0>(key, 16 * 1024, |_| Ok(()))?);
    assert!(!records.update_field::<8>("missing", usize::MAX, |_| panic!("absent"))?);
    records.read(key, |v| {
        let v = v.unwrap();
        assert_eq!(v.as_ptr(), address);
        assert_eq!(u64::from_le_bytes(v[7..15].try_into().unwrap()), 4000);
        assert!(v[..7].iter().chain(&v[15..]).all(|&b| b == 0x3c));
    })?;
    assert_eq!(records.raw().expiration(key.as_bytes()), Some(Some(at)));
    records
        .raw()
        .put(b"expired", b"body", Some(Instant::now()))?;
    assert!(!records.update_field::<1>("expired", 0, |_| panic!("expired"))?);
    Ok(())
}

#[cfg(feature = "persistence")]
#[test]
fn field_edits_recover_with_the_same_schema_and_deadline() -> io::Result<()> {
    fn run<const SYNC: bool>() -> io::Result<()> {
        let name = format!("nazo-field-reopen-{}-{SYNC}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let initial = [9u8; 128];
        {
            let store = nazo_state::PersistentStore::<SYNC>::open_with_shards(&dir, 1)?;
            let db = Arc::new(store);
            let typed = db.typed::<str, [u8]>();
            typed.set("a", &initial)?;
            typed.expire("a", Some(Instant::now() + Duration::from_secs(600)))?;
            typed.update_field("a", 96, |v: &mut [u8; 2]| {
                *v = [1, 2];
                Ok(())
            })?;
            let rejected = typed.update_field::<4>("a", 1, |_| Err(io::Error::other("reject")));
            assert!(rejected.is_err());
        }
        {
            let db = nazo_state::PersistentStore::<SYNC>::open_with_shards(&dir, 1)?;
            db.read(b"a", |v| {
                let mut expected = initial;
                expected[96..98].copy_from_slice(&[1, 2]);
                assert_eq!(v, Some(expected.as_slice()));
            })?;
            assert!(db.ttl(b"a")?.flatten().unwrap() > Duration::from_secs(500));
        }
        std::fs::remove_dir_all(dir)
    }
    run::<false>()?;
    run::<true>()
}

#[test]
fn field_extent_can_exceed_the_callers_stack() {
    const N: usize = 1024 * 1024;
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let records = NazoState::new().collection::<str, Vec<u8>>("records");
            records.set_owned("a", vec![5; N + 2]).unwrap();
            let rejected = records.update_field::<N>("a", 1, |field| {
                field.fill(3);
                Err(io::Error::other("rejected"))
            });
            assert!(rejected.is_err());
            records
                .read("a", |entry| assert!(entry.unwrap().iter().all(|&b| b == 5)))
                .unwrap();
            let updated = records.update_field::<N>("a", 1, |field| {
                field.fill(7);
                Ok(())
            });
            assert!(updated.unwrap());
            records
                .read("a", |entry| {
                    let bytes = entry.unwrap();
                    assert_eq!((bytes[0], bytes[N + 1]), (5, 5));
                    assert!(bytes[1..=N].iter().all(|&b| b == 7));
                })
                .unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn decimal_view_shares_canonical_counter_bytes_with_raw_access() -> io::Result<()> {
    use nazo_state::DecimalI64;
    let db = NazoState::new();
    let counts = db.collection::<str, DecimalI64>("counts");
    let bytes = counts.raw();
    for n in [i64::MIN, -100, -1, 0, 9, 10, 99, 100, i64::MAX] {
        counts.set_owned("k", DecimalI64(n))?;
        assert_eq!(counts.read("k", |v| v)?, Some(n));
        assert!(bytes.read(b"k", |v| v == Some(n.to_string().as_bytes())));
    }
    // The canonicality check happens before the callback and rejects a raw writer's malformed value.
    for invalid in [&b"+1"[..], b"-0", b"01", b"1\xff", b"9223372036854775808"] {
        bytes.set(b"k", invalid);
        assert_eq!(
            counts
                .update("k", |_| -> io::Result<(Change<DecimalI64>, ())> {
                    panic!("malformed input reached user code")
                })
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert!(bytes.read(b"k", |v| v == Some(invalid)));
    }
    Ok(())
}

#[test]
fn typed_publication_can_return_a_long_keys_packed_allocation() -> io::Result<()> {
    let raw = Arc::new(ByteStore::new(1));
    let view = TypedStore::<[u8], Vec<u8>>::from_bytes(raw.clone());
    let source = [b'a'; 32];
    let target = [b'Z'; 32];
    raw.set(&source, &[0x37; 1024]);
    let mut payload = raw.take(&source).unwrap();
    let original = payload.as_ptr();
    payload[0] = 0x98;
    let deadline = Instant::now() + Duration::from_secs(60);
    view.update(&target, |entry| {
        assert!(entry.is_none());
        Ok((
            Change::Put {
                value: payload,
                expires_at: Some(deadline),
            },
            (),
        ))
    })?;
    assert_eq!(raw.expiration(&target), Some(Some(deadline)));
    assert!(raw.read(&source, |v| v.is_none()));
    let payload = raw.take(&target).unwrap();
    assert_eq!(payload.as_ptr(), original);
    assert_eq!(payload[0], 0x98);
    assert!(payload[1..].iter().all(|&byte| byte == 0x37));
    // Replacing a live long key can publish the same owned allocation.
    raw.put(&source, &[0x44; 1024], Some(deadline))?;
    view.set_owned(&source, payload)?;
    assert_eq!(raw.expiration(&source), Some(None));
    assert!(raw.read(&source, |v| v.unwrap().as_ptr() == original));
    Ok(())
}
