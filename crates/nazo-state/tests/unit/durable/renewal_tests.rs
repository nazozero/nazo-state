use super::*;
use crate::test_directory;
use std::fs::{self, OpenOptions};
use std::io::Write;

#[cfg(feature = "vector")]
#[test]
fn vector_checkpoint_can_already_contain_a_post_renewal_member() -> io::Result<()> {
    use crate::native::Native;
    let dir = &test_directory::Directory::new().0;
    let store = WriteStore::open_with_shards(dir, 2)?;
    let db = Native::new(&store);
    let key = Bytes(b"v");
    db.vadd(key.0, b"a", &[1.; 128])?;
    db.pexpire(key.0, 3_600_000)?;
    let value_len = store.read(key.0, |v| v.unwrap().len())?;
    // Reproduce a deferred export after the stripe cut. The header still
    // has the old TTL, but the logical rows already include the later VADD.
    db.vadd(key.0, b"b", &[2.; 128])?;
    store.checkpoint()?;
    store.append(&[Operation::Renew {
        key,
        value_len,
        expires_at: None,
        no_evict: false,
    }])?;
    let vector = wire::vector_payload(&[2.; 128], 128, 16, 200, 1)?;
    store.append(&[Operation::VectorDelta {
        key,
        op: 1,
        member: Bytes(b"b"),
        vector: Bytes(&vector),
        attr: None,
        expires_at: None,
        no_evict: false,
    }])?;
    drop(store);
    let store = WriteStore::open_with_shards(dir, 2)?;
    assert_eq!(store.ttl(key.0)?, Some(None));
    assert_eq!(Native::new(&store).vcard(key.0)?, 2);
    drop(store);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn copied_vector_survives_byte_and_staged_renewals_after_original_expiry() -> io::Result<()> {
    use crate::native::Native;
    let dir = &test_directory::Directory::new().0;
    let store = WriteStore::open_with_shards(dir, 2)?;
    let db = Native::new(&store);
    db.vadd(b"src", b"a", &[1.; 128])?;
    db.vadd(b"src", b"b", &[-1.; 128])?;
    let image = store.read(b"src", |v| v.unwrap().to_vec())?;
    let key = Bytes(b"copy");
    store.put(
        key.0,
        &image,
        Some(Instant::now() + Duration::from_secs(3600)),
    )?;
    assert!(db.persist(key.0)?);
    // A staged renewal after promotion has no serialized predecessor length.
    let payload = wire::vector_payload(&[2.; 128], 128, 16, 200, 1)?;
    store.append(&[
        Operation::Renew {
            key,
            value_len: 0,
            expires_at: None,
            no_evict: false,
        },
        Operation::VectorDelta {
            key,
            op: 1,
            member: Bytes(b"c"),
            vector: Bytes(&payload),
            attr: None,
            expires_at: None,
            no_evict: false,
        },
    ])?;
    drop(store);
    for seconds in [0, 7200] {
        let store = WriteStore::open_at(
            dir,
            2,
            SystemTime::now() + Duration::from_secs(seconds),
            Instant::now(),
            #[cfg(feature = "fixed-clock")]
            None,
        )?;
        assert_eq!(store.ttl(key.0)?, Some(None));
        assert_eq!(Native::new(&store).vcard(key.0)?, 3);
    }
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn copied_vector_deltas_use_the_recovery_clock_across_expiry() -> io::Result<()> {
    use crate::native::Native;

    for checkpoint in [false, true] {
        let dir = &test_directory::Directory::new().0;
        let store = WriteStore::open_with_shards(dir, 2)?;
        let db = Native::new(&store);
        db.vadd(b"src", b"a", &[1.; 128])?;
        db.vadd(b"src", b"b", &[-1.; 128])?;
        let image = store.read(b"src", |v| v.unwrap().to_vec())?;
        let keys = [b"add", b"rem", b"set"];
        let wall = SystemTime::now();
        let deadline = Instant::now() + Duration::from_secs(3600);
        for key in keys {
            store.put(key, &image, Some(deadline))?;
        }
        if checkpoint {
            store.checkpoint()?;
        }
        // Each operation must promote its own copy before touching any member.
        assert!(db.vadd(b"add", b"c", &[2.; 128])?);
        assert!(db.vrem(b"rem", b"b")?);
        assert!(db.vsetattr(b"set", b"a", br#"{"rev":1}"#)?);
        for key in keys {
            assert!(db.persist(key)?);
        }
        drop(store);

        // Simulate a two-minute replay starting one minute before the old TTL.
        // PERSIST was logged while all three copies were still live.
        let store = WriteStore::open_at(
            dir,
            2,
            wall + Duration::from_secs(3540),
            Instant::now() - Duration::from_secs(120),
            #[cfg(feature = "fixed-clock")]
            None,
        )?;
        let db = Native::new(&store);
        for key in keys {
            assert_eq!(store.ttl(key)?, Some(None));
            assert!(db.vismember(key, b"a")?);
            assert_eq!(db.vismember(key, b"b")?, key != b"rem");
        }
        assert!(db.vismember(b"add", b"c")?);
        assert_eq!(db.vgetattr(b"set", b"a")?.unwrap(), br#"{"rev":1}"#);
        drop(store);
    }
    Ok(())
}

#[cfg(feature = "vector")]
fn check_recreated_vector<const DIM: usize>() -> io::Result<()> {
    use crate::native::{Native, RowUse, SetBackend, SetPlan, VectorAdd};

    let dir = &test_directory::Directory::new().0;
    let key = b"v";
    let store = WriteStore::open_with_shards(dir, 2)?;
    let db = Native::new(&store);
    db.vadd(key, b"old", &[1.; 128])?;
    assert!(db.pexpire(key, 3_600_000)?);
    drop(store);

    // Natural expiry leaves no DEL in the WAL. Recreate the same key
    // with VADD and PEXPIRE in a single transaction.
    let store = WriteStore::open_at(
        dir,
        2,
        SystemTime::now() + Duration::from_secs(7200),
        Instant::now(),
        #[cfg(feature = "fixed-clock")]
        Some(crate::FixedClock::new()),
    )?;
    assert_eq!(store.ttl(key)?, None);
    let deadline = Instant::now() + Duration::from_secs(14400);
    store
        .stage_set(
            SetPlan {
                physical: &[key],
                logical: &[key],
                member_keys: &[RowUse::Vectors],
                millis: &|| 0,
                resident_only: false,
                bound: 2,
                changed: |_| {},
                published: || {},
            },
            &mut |batch, _| {
                let vectors = batch.vector_backend().unwrap();
                assert_eq!(
                    vectors.vec_vadd(key, b"new", &[-1.; DIM], VectorAdd::default())?,
                    Some(true)
                );
                assert_eq!(
                    batch.change_staged_deadline(key, Some(deadline), &mut |_| true),
                    Some(true)
                );
                Ok(vec![Change::Keep.into()])
            },
        )
        .expect("staged vector transaction")?;
    assert!(Native::new(&store).persist(key)?);
    drop(store);

    // Both deadlines have passed. Rebuilding the persisted generation
    // must neither merge the old member nor inherit its dimension.
    let store = WriteStore::open_at(
        dir,
        2,
        SystemTime::now() + Duration::from_secs(18000),
        Instant::now(),
        #[cfg(feature = "fixed-clock")]
        None,
    )?;
    let db = Native::new(&store);
    assert_eq!(store.ttl(key)?, Some(None));
    assert_eq!(db.vdim(key)?, DIM);
    assert_eq!(db.vcard(key)?, 1);
    assert!(db.vismember(key, b"new")?);
    assert!(!db.vismember(key, b"old")?);
    drop(store);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn persisted_transactional_vector_does_not_revive_expired_members() -> io::Result<()> {
    check_recreated_vector::<128>()
}

#[cfg(feature = "vector")]
#[test]
fn persisted_transactional_vector_can_change_dimension_after_expiry() -> io::Result<()> {
    check_recreated_vector::<129>()
}

#[cfg(feature = "vector")]
#[test]
fn vector_renewal_replays_members_across_expired_wal_and_checkpoint_bases() -> io::Result<()> {
    use crate::native::Native;

    for checkpoint in [false, true] {
        let dir = &test_directory::Directory::new().0;
        let store = WriteStore::open_with_shards(dir, 2)?;
        let db = Native::new(&store);
        let keys: [&[u8]; 3] = [b"persist", b"extend", b"expire"];
        for key in keys {
            db.vadd(key, b"a", &[1.; 128])?;
            db.vadd(key, b"old", &[-1.; 128])?;
            db.pexpire(key, 3_600_000)?;
        }
        if checkpoint {
            store.checkpoint()?;
        }
        for key in keys {
            db.vadd(key, b"b", &[2.; 128])?;
            db.vrem(key, b"old")?;
            db.vsetattr(key, b"a", br#"{"rev":1}"#)?;
            if key != b"expire" {
                assert!(db.persist(key)?);
                db.vadd(key, b"c", &[3.; 128])?;
                if key == b"extend" {
                    db.pexpire(key, 14_400_000)?;
                }
            }
        }
        drop(store);

        for late in [false, true] {
            let wall = SystemTime::now() + Duration::from_secs(if late { 7200 } else { 0 });
            let store = WriteStore::open_at(
                dir,
                2,
                wall,
                Instant::now(),
                #[cfg(feature = "fixed-clock")]
                None,
            )?;
            let db = Native::new(&store);
            assert_eq!(store.ttl(b"persist")?, Some(None));
            assert!(matches!(store.ttl(b"extend")?, Some(Some(_))));
            for key in keys {
                if key == b"expire" && late {
                    assert_eq!(db.vcard(key)?, 0);
                    continue;
                }
                // A byte reader (COPY) must see the same rows as the native index.
                let image = store.read(key, |v| v.unwrap().to_vec())?;
                let copy = ByteStore::new(1);
                copy.put(key, &image, None)?;
                let copied = Native::new(&copy);
                let expected = if key == b"expire" { 2 } else { 3 };
                assert_eq!(db.vcard(key)?, expected);
                assert_eq!(copied.vcard(key)?, expected);
                assert!(copied.vismember(key, b"b")?);
                assert!(!copied.vismember(key, b"old")?);
                assert_eq!(copied.vgetattr(key, b"a")?.unwrap(), br#"{"rev":1}"#);
            }
        }
    }
    Ok(())
}

#[cfg(feature = "fixed-clock")]
#[test]
fn renew_after_expiry_replays_real_fields_across_a_checkpoint_and_torn_tail() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir = &test_directory::Directory::new().0;
        drop(WriteStore::open_with_shards(dir, 2)?);
        let clock = crate::FixedClock::new();
        let stamp = SystemTime::now() + Duration::from_secs(3600);
        let deadline = clock.to_instant(stamp).unwrap();
        let db = PersistentStore::<SYNC>::open_with_shards_and_clock(dir, 2, clock)?;
        let mut expected = vec![123; 96 * 1024];
        db.put(b"keep", &expected, Some(deadline))?;
        db.put(b"gone", &expected, Some(deadline))?;
        db.put(b"replace", &expected, Some(deadline))?;
        db.checkpoint()?;
        for k in [b"keep".as_slice(), b"gone", b"replace"] {
            assert!(db.edit_field(k, 70000, |f: &mut [u8; 4]| {
                *f = *b"past";
                Ok(())
            })?);
            assert!(db.set_expiration(k, None)?);
            assert!(db.edit_field(k, 3, |f: &mut [u8; 3]| {
                *f = *b"now";
                Ok(())
            })?);
        }
        db.remove(b"gone")?;
        db.put(b"replace", b"new", None)?;
        db.durability_barrier()?;
        expected[70000..70004].copy_from_slice(b"past");
        expected[3..6].copy_from_slice(b"now");
        drop(db);
        let wal = crate::journal::fixed::wal(dir, 2);
        let intact = fs::read(&wal)?;
        OpenOptions::new()
            .append(true)
            .open(&wal)?
            .write_all(b"short")?;
        let db = PersistentStore::<SYNC>::open_at(dir, 2, stamp, Instant::now(), None)?;
        db.read(b"keep", |v| assert_eq!(v, Some(expected.as_slice())))?;
        db.read(b"replace", |v| assert_eq!(v, Some(&b"new"[..])))?;
        db.read(b"gone", |v| assert!(v.is_none()))?;
        assert_eq!(db.ttl(b"keep")?, Some(None));
        assert_eq!(fs::read(&wal)?, intact);
        drop(db);
        Ok(())
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn invalid_final_renewal_leaves_a_torn_tail_and_releases_the_directory_lock() -> io::Result<()> {
    for with_partial_base in [false, true] {
        let dir = &test_directory::Directory::new().0;
        let wal = dir.join("state.wal");
        let mut journal = Journal::open(dir, |_| Ok(()))?;
        let key = Bytes(b"orphan");
        if with_partial_base {
            let op = Operation::Put {
                no_evict: false,
                key,
                value: Bytes(b"x"),
                expires_at: Some(SystemTime::UNIX_EPOCH),
            };
            journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        }
        let op: WalOp = Operation::Renew {
            no_evict: false,
            key,
            value_len: 1,
            expires_at: None,
        };
        journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        if with_partial_base {
            let field: WalOp = Operation::Field {
                key,
                offset: 1,
                bytes: Bytes(b"ab"),
            };
            journal.append(&postcard::to_stdvec(&[field][..]).unwrap())?;
        }
        drop(journal);
        OpenOptions::new()
            .append(true)
            .open(&wal)?
            .write_all(b"short")?;
        let before = fs::read(&wal)?;
        for _ in 0..2 {
            assert_eq!(
                WriteStore::open(dir).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read(&wal)?, before);
        }
    }
    Ok(())
}

#[test]
fn renewal_length_is_checked_for_resident_pending_and_rebuilt_rows() -> io::Result<()> {
    for which in 0..3 {
        let dir = &test_directory::Directory::new().0;
        let mut journal = Journal::open(dir, |_| Ok(()))?;
        let key = Bytes(b"k");
        let put = Operation::Put {
            no_evict: false,
            key,
            value: Bytes(b"abcd"),
            expires_at: (which != 0).then_some(SystemTime::UNIX_EPOCH),
        };
        journal.append(&postcard::to_stdvec(&[put][..]).unwrap())?;
        let good: WalOp = Operation::Renew {
            no_evict: false,
            key,
            value_len: 4,
            expires_at: None,
        };
        if which == 1 {
            journal.append(&postcard::to_stdvec(&[good][..]).unwrap())?;
        }
        let wrong: WalOp = Operation::Renew {
            no_evict: false,
            key,
            value_len: 5,
            expires_at: None,
        };
        journal.append(&postcard::to_stdvec(&[wrong][..]).unwrap())?;
        drop(journal);
        let wal = dir.join("state.wal");
        let original = fs::read(&wal)?;
        let error = WriteStore::open(dir).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("length mismatch"));
        assert_eq!(fs::read(wal)?, original);
    }
    Ok(())
}

#[cfg(all(feature = "fixed-clock", target_os = "linux"))]
#[test]
fn acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline() -> io::Result<()> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    const CHILD: &str = "NAZO_TEST_RENEWAL_CRASH_CHILD";
    let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(4_100_000_000);
    if let Some(path) = std::env::var_os(CHILD) {
        let clock = crate::FixedClock::new();
        let db = DurableStore::open_with_shards_and_clock(path, 4, clock)?;
        db.put(b"k", &[0x37; 256], Some(clock.to_instant(stamp).unwrap()))?;
        db.edit_field(b"k", 0, |s: &mut [u8; 4]| {
            *s = *b"EDIT";
            Ok(())
        })?;
        assert!(db.set_expiration(b"k", None)?);
        println!("renew-confirmed");
        io::stdout().flush()?;
        loop {
            std::thread::park();
        }
    }
    let dir = &test_directory::Directory::new().0;
    drop(WriteStore::open(dir)?); // Sync reuses this ordinary journal.
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "durable::renewal_tests::acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline",
            "--nocapture",
        ])
        .env(CHILD, dir)
        .stdout(Stdio::piped())
        .spawn()?;
    let confirmed = io::BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .any(|s| s.contains("renew-confirmed"));
    if !confirmed {
        let status = child.wait()?;
        panic!("child exited before acknowledgement: {status}");
    }
    child.kill()?;
    child.wait()?;
    let db = DurableStore::open_at(dir, 4, stamp, Instant::now(), None)?;
    let mut expected = [0x37; 256];
    expected[..4].copy_from_slice(b"EDIT");
    db.read(b"k", |row| assert_eq!(row, Some(expected.as_slice())))?;
    assert_eq!(db.ttl(b"k")?, Some(None));
    drop(db);
    Ok(())
}
#[test]
fn renewal_writer_compares_the_saved_value_bytes_with_the_owned_recovery_entry() -> io::Result<()> {
    let dir = &test_directory::Directory::new().0;
    let wal = dir.join("state.wal");
    let store = WriteStore::open_with_shards(dir, 4)?;
    let deadline = Instant::now() + Duration::from_secs(3600);
    for key_len in [4, 128] {
        let key = vec![0x7b; key_len];
        let limit = key.len() + recovery::RENEW_BASE_BYTES;
        for size in [0, limit - 1, limit, limit + 1] {
            let value = vec![0x69; size];
            for ordered in [false, true] {
                store.put(&key, &value, Some(deadline))?;
                let before = fs::metadata(&wal)?.len() as usize;
                if ordered {
                    store.ordered_batch(&[key.as_slice()], |batch| {
                        batch.expire(0, None)?;
                        batch.finish_command()
                    })?;
                } else {
                    assert!(store.set_expiration(&key, None)?);
                }
                let expected: WalOp = if size <= limit {
                    Operation::Put {
                        no_evict: false,
                        key: Bytes(&key),
                        value: Bytes(&value),
                        expires_at: None,
                    }
                } else {
                    Operation::Renew {
                        no_evict: false,
                        key: Bytes(&key),
                        value_len: size,
                        expires_at: None,
                    }
                };
                let payload = postcard::to_stdvec(&[expected][..]).map_err(codec_error)?;
                let bytes = fs::read(&wal)?;
                let frame = &bytes[before..];
                let n = u64::from_le_bytes(frame[..8].try_into().unwrap());
                assert_eq!(n as usize, payload.len());
                assert_eq!(&frame[8..16], &(!n).to_le_bytes());
                assert_eq!(&frame[16..20], &crc32fast::hash(&payload).to_le_bytes());
                assert_eq!(&frame[20..], payload);
                // A permanent predecessor is always available to a shortening.
                let before = bytes.len();
                assert!(store.set_expiration(&key, Some(deadline))?);
                let bytes = fs::read(&wal)?;
                assert_eq!(&bytes[before + 20..before + 22], &[1, 2]);
            }
        }
    }
    drop(store);
    Ok(())
}

#[test]
fn recovery_checks_a_late_corrupt_frame_before_rebuilding_or_repairing() -> io::Result<()> {
    for orphan in [false, true] {
        for damage_checksum in [false, true] {
            let dir = &test_directory::Directory::new().0;
            let wal = dir.join("state.wal");
            let mut journal = Journal::open(dir, |_| Ok(()))?;
            let key = Bytes(b"pending");
            if !orphan {
                let base = Operation::Put {
                    no_evict: false,
                    key,
                    value: Bytes(&[7; 128]),
                    expires_at: Some(SystemTime::UNIX_EPOCH),
                };
                journal.append(&postcard::to_stdvec(&[base][..]).unwrap())?;
            }
            let renew: WalOp = Operation::Renew {
                no_evict: false,
                key,
                value_len: 128,
                expires_at: None,
            };
            journal.append(&postcard::to_stdvec(&[renew][..]).unwrap())?;
            let invalid_op = [1, 127]; // one operation with an unknown variant
            journal.append(&invalid_op)?;
            drop(journal);
            let mut input = fs::read(&wal)?;
            if damage_checksum {
                *input.last_mut().unwrap() ^= 1;
            }
            input.extend_from_slice(b"torn");
            fs::write(&wal, &input)?;
            let error = WriteStore::open(dir).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            let expected = if damage_checksum {
                "journal frame checksum mismatch".to_owned()
            } else {
                let error = postcard::from_bytes::<Vec<Operation<&[u8], &[u8]>>>(&invalid_op)
                    .err()
                    .unwrap();
                codec_error(error).to_string()
            };
            assert_eq!(error.to_string(), expected);
            assert_eq!(fs::read(&wal)?, input);
        }
    }
    Ok(())
}

#[test]
fn renewal_reconstructs_resized_suffix_across_expired_images() -> io::Result<()> {
    let dir = &test_directory::Directory::new().0;
    let mut journal = Journal::open(dir, |_| Ok(()))?;
    let key = Bytes(b"k");
    let old = Some(SystemTime::UNIX_EPOCH);
    let ops: [Operation<Bytes<'_>, Bytes<'_>, SystemTime>; 5] = [
        Operation::Put {
            no_evict: false,
            key,
            value: Bytes(b"prefix-original"),
            expires_at: old,
        },
        Operation::Suffix {
            key,
            old_len: 15,
            prefix: 7,
            bytes: Bytes(b"new"),
            expires_at: old,
        },
        Operation::Renew {
            no_evict: false,
            key,
            value_len: 10,
            expires_at: None,
        },
        Operation::Suffix {
            key,
            old_len: 10,
            prefix: 7,
            bytes: Bytes(b"later"),
            expires_at: None,
        },
        Operation::Field {
            key,
            offset: 0,
            bytes: Bytes(b"P"),
        },
    ];
    for op in ops {
        journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
    }
    drop(journal);
    let db = WriteStore::open(dir)?;
    db.read(b"k", |v| assert_eq!(v, Some(b"Prefix-later".as_slice())))?;
    drop(db);
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn vector_reader_admitted_before_failed_exec_rejects_partial_result() -> io::Result<()> {
    use crate::native::{Native, ScopedSets, vector::diskann_store::arm_next_apply_fault};
    let dir = &test_directory::Directory::new().0;
    let store = WriteStore::open_with_shards(dir, 2)?;
    let key = b"v";
    Native::new(&store).vadd(key, b"a", &[1., 0.])?;
    // Reproduce a reader that passed admission before waiting for the writer.
    let result = store.read_vector(|inner| {
        arm_next_apply_fault(1);
        let failed = store.transaction_scope(|read| {
            let mut sets = ScopedSets::new(|_| {});
            assert!(sets.bind(key, read.scope_entry(key), 0, 1));
            let vb = sets.backend().unwrap().vector_backend().unwrap();
            assert_eq!(vb.vec_vsetattr(key, b"a", b"{}")?, Some(true));
            let mut edits = vec![(b"marker".to_vec(), Change::set(b"yes".to_vec()).into())];
            sets.finish(|_, edit| edits.push((key.to_vec(), edit)))?;
            Ok((edits, ()))
        });
        assert!(failed.is_err() && store.journal.is_failed());
        assert_eq!(inner.get_owned(b"marker").as_deref(), Some(&b"yes"[..]));
        Native::new(inner).vgetattr(key, b"a")
    });
    assert!(result.is_err());
    drop(store);
    let store = WriteStore::open_with_shards(dir, 2)?;
    assert_eq!(
        Native::new(&store).vgetattr(key, b"a")?.as_deref(),
        Some(&b"{}"[..])
    );
    assert_eq!(
        store.read(b"marker", |v| v.map(<[u8]>::to_vec))?.as_deref(),
        Some(&b"yes"[..])
    );
    drop(store);
    Ok(())
}

#[test]
fn only_observed_edits_require_keys_to_fit_the_expiry_mask() -> io::Result<()> {
    let dir = &test_directory::Directory::new().0;
    let store = WriteStore::open_with_shards(dir, 2)?;
    let names: Vec<_> = (0..=crate::MAX_WRITE_KEYS)
        .map(usize::to_be_bytes)
        .collect();
    let keys: Vec<_> = names.iter().map(|k| k.as_slice()).collect();
    let err = store
        .transaction_observed_with_publish::<()>(&keys, |_, _| panic!("edit"), || panic!("publish"))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    let count = store.transaction_edits(&keys, |rows| {
        Ok((
            rows.iter().map(|_| crate::Change::Keep.into()).collect(),
            rows.len(),
        ))
    })?;
    assert_eq!(count, keys.len());
    drop(store);
    Ok(())
}

#[test]
fn renewed_full_container_deltas_survive_expiry_and_checkpoint() -> io::Result<()> {
    use crate::native::Native;
    let dir = &test_directory::Directory::new().0;
    let source = ByteStore::new(2);
    let native = Native::new(&source);
    native.sadd(b"s", &[b"m"])?;
    native.hset(b"h", b"f", b"value")?;
    native.zadd(b"z", b"m", 3.5)?;
    let keys = [b"s".as_slice(), b"h", b"z"];
    let db = WriteStore::open_with_shards(dir, 2)?;
    let now = Instant::now();
    let expired = absolute_deadline(Some(now), SystemTime::UNIX_EPOCH, now)?;
    for key in keys {
        let value = source.get_owned(key).unwrap();
        let put = Operation::Put {
            key: Bytes(key),
            value: Bytes(&value),
            expires_at: expired,
            no_evict: false,
        };
        let delta = db
            .container_delta(None, &put, Some(now))
            .expect("canonical container");
        db.append(&[
            delta,
            Operation::Renew {
                key: Bytes(key),
                value_len: value.len(),
                expires_at: None,
                no_evict: false,
            },
        ])?;
    }
    db.durability_barrier()?;
    drop(db);
    for checkpoint in [true, false] {
        let db = WriteStore::open_with_shards(dir, 2)?;
        for key in keys {
            let expected = source.get_owned(key).unwrap();
            db.read(key, |value| assert_eq!(value, Some(expected.as_slice())))?;
            assert_eq!(db.ttl(key)?, Some(None));
        }
        if checkpoint {
            db.checkpoint()?;
        }
    }
    Ok(())
}

#[test]
fn renewed_expired_deltas_still_validate_the_physical_predecessor() -> io::Result<()> {
    let key = Bytes(b"k");
    let expires_at = Some(SystemTime::UNIX_EPOCH);
    let prior = Some(5);
    for (kind, delta) in [
        (
            "set",
            Operation::SetDelta {
                key,
                prior,
                len: 4,
                edits: vec![],
                expires_at,
                no_evict: false,
            },
        ),
        (
            "hash",
            Operation::HashDelta {
                key,
                prior,
                len: 4,
                edits: vec![],
                expires_at,
                no_evict: false,
            },
        ),
        (
            "score",
            Operation::ScoreDelta {
                key,
                prior,
                len: 4,
                edits: vec![],
                expires_at,
                no_evict: false,
            },
        ),
        (
            "sequence",
            Operation::SequenceDelta {
                key,
                before: 5,
                after: 4,
                log: Bytes(b""),
                expires_at,
                no_evict: false,
            },
        ),
    ] {
        let dir = &test_directory::Directory::new().0;
        let mut journal = Journal::open(dir, |_| Ok(()))?;
        let put = Operation::Put {
            key,
            value: Bytes(b"abcd"),
            expires_at,
            no_evict: false,
        };
        let renew = Operation::Renew {
            key,
            value_len: 4,
            expires_at: None,
            no_evict: false,
        };
        for op in [put, delta, renew] {
            journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        }
        drop(journal);
        let error = WriteStore::open(dir).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.to_string(),
            format!("{kind} delta predecessor mismatch")
        );
    }
    Ok(())
}

#[test]
fn raw_vector_prefix_renewal_uses_physical_length_for_field_edits() -> io::Result<()> {
    for legacy in [false, true] {
        let fixture = test_directory::Directory::new();
        let dir = &fixture.0;
        let store = WriteStore::open_with_shards(dir, 2)?;
        let mut body = [7; 512];
        body[..2].copy_from_slice(&[crate::native::ESC, b'v']);
        let key = Bytes(b"doc");
        store.put(
            key.0,
            &body,
            Some(Instant::now() + Duration::from_secs(3600)),
        )?;
        body[8] = 42;
        if legacy {
            store.append(&[
                Operation::Renew {
                    key,
                    value_len: 0,
                    expires_at: None,
                    no_evict: false,
                },
                Operation::Field {
                    key,
                    offset: 8,
                    bytes: Bytes(&[42]),
                },
            ])?;
        } else {
            assert!(store.set_expiration(key.0, None)?);
            assert!(store.edit_field::<1>(key.0, 8, |b| {
                b[0] = 42;
                Ok(())
            })?);
        }
        store.sync()?;
        drop(store);
        for seconds in [0, 7200] {
            let store = WriteStore::open_at(
                dir,
                2,
                SystemTime::now() + Duration::from_secs(seconds),
                Instant::now(),
                #[cfg(feature = "fixed-clock")]
                None,
            )?;
            store.read(key.0, |v| assert_eq!(v, Some(body.as_slice())))?;
        }
    }
    Ok(())
}

#[test]
fn legacy_renewal_checks_the_edited_prefix_before_a_resize() -> io::Result<()> {
    for (marker, replace) in [(b'v', false), (b'w', false), (b'v', true), (b'w', true)] {
        let dir = &test_directory::Directory::new().0;
        let mut journal = Journal::open(dir, |_| Ok(()))?;
        let key = Bytes(b"raw");
        let prefix = [crate::native::ESC, marker];
        let stamp = SystemTime::UNIX_EPOCH;
        let mut ops = vec![
            Operation::Put {
                key,
                value: Bytes(b"abc"),
                no_evict: false,
                expires_at: Some(stamp),
            },
            Operation::TimedField {
                key,
                offset: 0,
                bytes: Bytes(&prefix),
                expires_at: stamp,
            },
            Operation::Renew {
                key,
                value_len: 0,
                expires_at: None,
                no_evict: false,
            },
            Operation::Suffix {
                key,
                old_len: 3,
                prefix: 3,
                bytes: Bytes(b"d"),
                expires_at: None,
            },
        ];
        if replace {
            // A subsequent full image of the final size can be loaded on
            // the second pass. It cannot validate the earlier renewal.
            ops.extend([
                Operation::Put {
                    key,
                    value: Bytes(b"next"),
                    no_evict: false,
                    expires_at: Some(stamp),
                },
                Operation::Renew {
                    key,
                    value_len: 4,
                    expires_at: None,
                    no_evict: false,
                },
            ]);
        }
        for op in ops {
            journal.append(&postcard::to_stdvec(&[op][..]).unwrap())?;
        }
        drop(journal);
        let result = WriteStore::open(dir);
        if marker == b'v' {
            let expected = if replace { b"next" } else { b"\xffvcd" };
            result?.read(key.0, |v| assert_eq!(v, Some(expected.as_slice())))?;
        } else {
            assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
        }
    }
    Ok(())
}

#[test]
fn legacy_zero_length_rejects_unrelated_rows_and_out_of_bounds_edits() -> io::Result<()> {
    for (marker, offset) in [(b'w', 1), (b'v', 3)] {
        let fixture = test_directory::Directory::new();
        let mut journal = Journal::open(&fixture.0, |_| Ok(()))?;
        let key = Bytes(b"doc");
        let bytes = [crate::native::ESC, marker, 1];
        let ops = [
            Operation::Put {
                key,
                value: Bytes(&bytes),
                no_evict: false,
                expires_at: Some(SystemTime::UNIX_EPOCH),
            },
            Operation::Renew {
                key,
                value_len: 0,
                expires_at: None,
                no_evict: false,
            },
            Operation::Field {
                key,
                offset,
                bytes: Bytes(&[42]),
            },
        ];
        journal.append(&postcard::to_stdvec(&ops[..]).unwrap())?;
        drop(journal);
        assert_eq!(
            WriteStore::open(&fixture.0).err().unwrap().kind(),
            io::ErrorKind::InvalidData
        );
    }
    Ok(())
}

#[cfg(feature = "vector")]
#[test]
fn vector_renewal_followed_by_byte_edit_reconstructs_the_materialized_predecessor() -> io::Result<()>
{
    use crate::native::Native;
    let fixture = test_directory::Directory::new();
    let store = WriteStore::open_with_shards(&fixture.0, 2)?;
    let key = b"vectors";
    Native::new(&store).vadd(key, b"one", &[1.; 256])?;
    store.set_expiration(key, Some(Instant::now() + Duration::from_secs(3600)))?;
    store.set_expiration(key, None)?;
    let len = store.read(key, |v| v.unwrap().len())?;
    assert!(store.edit_field::<1>(key, len - 1, |_| Ok(()))?);
    store.sync()?;
    drop(store);
    let store = WriteStore::open_at(
        &fixture.0,
        2,
        SystemTime::now() + Duration::from_secs(7200),
        Instant::now(),
        #[cfg(feature = "fixed-clock")]
        None,
    )?;
    assert_eq!(Native::new(&store).vcard(key)?, 1);
    Ok(())
}
