use super::*;
use std::fs::{self, OpenOptions};
use std::io::Write;

fn path(name: &str) -> std::path::PathBuf {
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("nazo-renew-{name}-{}-{time}", std::process::id()))
}

#[cfg(feature = "vector")]
#[test]
fn vector_checkpoint_can_already_contain_a_post_renewal_member() -> io::Result<()> {
    use crate::native::Native;
    let dir = path("vector-cut");
    let store = WriteStore::open_with_shards(&dir, 2)?;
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
    let store = WriteStore::open_with_shards(&dir, 2)?;
    assert_eq!(store.ttl(key.0)?, Some(None));
    assert_eq!(Native::new(&store).vcard(key.0)?, 2);
    drop(store);
    fs::remove_dir_all(dir)
}

#[cfg(feature = "vector")]
#[test]
fn copied_vector_survives_byte_and_staged_renewals_after_original_expiry() -> io::Result<()> {
    use crate::native::Native;
    let dir = path("copied-vector-renewal");
    let store = WriteStore::open_with_shards(&dir, 2)?;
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
            &dir,
            2,
            SystemTime::now() + Duration::from_secs(seconds),
            Instant::now(),
            true,
            #[cfg(feature = "fixed-clock")]
            None,
        )?;
        assert_eq!(store.ttl(key.0)?, Some(None));
        assert_eq!(Native::new(&store).vcard(key.0)?, 3);
    }
    fs::remove_dir_all(dir)
}

#[cfg(feature = "vector")]
#[test]
fn vector_renewal_replays_members_across_expired_wal_and_checkpoint_bases() -> io::Result<()> {
    use crate::native::Native;

    for checkpoint in [false, true] {
        let dir = path("vector-renew");
        let store = WriteStore::open_with_shards(&dir, 2)?;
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
                &dir,
                2,
                wall,
                Instant::now(),
                true,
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
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(feature = "fixed-clock")]
#[test]
fn renew_after_expiry_replays_real_fields_across_a_checkpoint_and_torn_tail() -> io::Result<()> {
    fn check<const SYNC: bool>() -> io::Result<()> {
        let dir = path("cut");
        drop(WriteStore::open_with_shards(&dir, 2)?);
        let clock = crate::FixedClock::new();
        let stamp = SystemTime::now() + Duration::from_secs(3600);
        let deadline = clock.to_instant(stamp).unwrap();
        let db = PersistentStore::<SYNC>::open_with_shards_and_clock(&dir, 2, clock)?;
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
        let wal = crate::journal::fixed::wal(&dir, 2);
        let intact = fs::read(&wal)?;
        OpenOptions::new()
            .append(true)
            .open(&wal)?
            .write_all(b"short")?;
        let db = PersistentStore::<SYNC>::open_at(&dir, 2, stamp, Instant::now(), true, None)?;
        db.read(b"keep", |v| assert_eq!(v, Some(expected.as_slice())))?;
        db.read(b"replace", |v| assert_eq!(v, Some(&b"new"[..])))?;
        db.read(b"gone", |v| assert!(v.is_none()))?;
        assert_eq!(db.ttl(b"keep")?, Some(None));
        assert_eq!(fs::read(&wal)?, intact);
        drop(db);
        fs::remove_dir_all(dir)
    }
    check::<false>()?;
    check::<true>()
}

#[test]
fn invalid_final_renewal_leaves_a_torn_tail_and_releases_the_directory_lock() -> io::Result<()> {
    for with_partial_base in [false, true] {
        let dir = path("invalid");
        let wal = dir.join("state.wal");
        let mut journal = Journal::open(&dir, |_| Ok(()))?;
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
                WriteStore::open(&dir).err().unwrap().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read(&wal)?, before);
        }
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[test]
fn renewal_length_is_checked_for_resident_pending_and_rebuilt_rows() -> io::Result<()> {
    for which in 0..3 {
        let dir = path("width");
        let mut journal = Journal::open(&dir, |_| Ok(()))?;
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
        let error = WriteStore::open(&dir).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("length mismatch"));
        assert_eq!(fs::read(wal)?, original);
        fs::remove_dir_all(dir)?;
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
    let dir = path("kill");
    drop(WriteStore::open(&dir)?); // Sync reuses this ordinary journal.
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "durable::renewal_tests::acknowledged_renewal_and_field_survive_sigkill_after_initial_deadline",
            "--nocapture",
        ])
        .env(CHILD, &dir)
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
    let db = DurableStore::open_at(&dir, 4, stamp, Instant::now(), true, None)?;
    let mut expected = [0x37; 256];
    expected[..4].copy_from_slice(b"EDIT");
    db.read(b"k", |row| assert_eq!(row, Some(expected.as_slice())))?;
    assert_eq!(db.ttl(b"k")?, Some(None));
    drop(db);
    fs::remove_dir_all(dir)
}
#[test]
fn renewal_writer_compares_the_saved_value_bytes_with_the_owned_recovery_entry() -> io::Result<()> {
    let dir = path("small-renewal");
    let wal = dir.join("state.wal");
    let store = WriteStore::open_with_shards(&dir, 4)?;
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
    fs::remove_dir_all(dir)
}

#[test]
fn recovery_checks_a_late_corrupt_frame_before_rebuilding_or_repairing() -> io::Result<()> {
    for orphan in [false, true] {
        for damage_checksum in [false, true] {
            let dir = path("late-frame");
            let wal = dir.join("state.wal");
            let mut journal = Journal::open(&dir, |_| Ok(()))?;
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
            let error = WriteStore::open(&dir).err().unwrap();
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
            fs::remove_dir_all(dir)?;
        }
    }
    Ok(())
}

#[test]
fn renewal_reconstructs_resized_suffix_across_expired_images() -> io::Result<()> {
    let dir = path("resized-suffix");
    let mut journal = Journal::open(&dir, |_| Ok(()))?;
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
    let db = WriteStore::open(&dir)?;
    db.read(b"k", |v| assert_eq!(v, Some(b"Prefix-later".as_slice())))?;
    drop(db);
    fs::remove_dir_all(dir)
}
