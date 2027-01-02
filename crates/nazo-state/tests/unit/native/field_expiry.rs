use super::*;
use crate::native::bytes_only::BytesOnly;
use std::time::Duration;

#[test]
fn packed_sweeps_return_the_next_live_deadline_at_the_same_instant() -> io::Result<()> {
    use crate::native::{
        encode_hash_expirations, encode_set_expirations, hash_next_expiration, set_next_expiration,
    };

    let stamps = BTreeMap::from([(b"a".as_slice(), 99), (b"b", 100), (b"c", 101), (b"d", 0)]);
    for (hash, initial) in [
        (
            true,
            encode_hash_expirations(stamps.iter().map(|(&k, &t)| (k, k, Some(t))))?,
        ),
        (false, encode_set_expirations(&stamps)?),
    ] {
        let Change::Put { mut value, .. } = initial else {
            panic!()
        };
        for (now, expected, kept) in [
            (0, Some(99), true),
            (99, Some(99), true),
            (100, Some(100), false),
            (101, Some(101), false),
            (102, None, false),
            (u64::MAX, None, true),
        ] {
            let (change, next) = expire_subkeys(&value, now)?;
            assert_eq!(next, expected);
            assert_eq!(matches!(change, Change::Keep), kept);
            match change {
                Change::Put { value: new, .. } => value = new,
                Change::Keep => {}
                Change::Delete => panic!("permanent member removed"),
            }
            let decoded = if hash {
                hash_next_expiration(&value)?
            } else {
                set_next_expiration(&value)?
            };
            assert_eq!(decoded, next);
        }
    }
    Ok(())
}

#[test]
fn expired_hash_fields_and_set_members_keep_their_distinct_condition_rules() -> io::Result<()> {
    use crate::native::{Native, encode_hash_expirations, encode_set_expirations};
    use HashExpireCondition::{Always, Gt, Lt, Nx, Xx};

    let raw = ByteStore::new(2);
    raw.native_set_active_expiry(false);
    let db = Native::new(&raw);
    let later = Some((1u64 << 48) - 1);
    let names: Vec<_> = (0..512u32).map(u32::to_be_bytes).collect();
    for padding in [&names[..0], &names[..]] {
        let mut old = BTreeMap::from([(b"a".as_slice(), 1), (b"b", 0)]);
        old.extend(padding.iter().map(|name| (name.as_slice(), 0)));
        for (condition, at, hash_code) in [
            (Nx, later, 0),
            (Xx, later, 1),
            (Gt, later, 1),
            (Lt, later, 0),
            (Always, None, -2),
        ] {
            let hash = encode_hash_expirations(old.iter().map(|(&k, &t)| (k, k, Some(t))))?;
            let set = encode_set_expirations(&old)?;
            raw.native_update(b"h", |_| (hash, ()))?;
            raw.native_update(b"s", |_| (set, ()))?;
            assert_eq!(db.hfield_expire(b"h", &[b"a"], at, condition)?, [hash_code]);
            assert_eq!(db.smember_expire(b"s", &[b"a"], at, condition)?, [-2]);
        }
    }
    Ok(())
}

#[test]
fn hash_keep_ttl_only_reclaims_an_expired_field_during_a_condition_lookup() -> io::Result<()> {
    use crate::native::{HashCondition, HashDeadline, Native, encode_hash_expirations};

    let raw = ByteStore::new(2);
    raw.native_set_active_expiry(false);
    let db = Native::new(&raw);
    let old = encode_hash_expirations([(b"f".as_slice(), b"old".as_slice(), Some(1))])?;
    raw.native_update(b"h", |_| (old, ()))?;
    let write = |condition| db.hset_ex(b"h", &[(b"f", b"new")], condition, HashDeadline::Keep);
    // Unconditional overwrite keeps the physical deadline. FNX first checks
    // logical existence and replaces the expired field without a deadline.
    assert!(write(HashCondition::Always)?);
    assert_eq!(db.hfield_ttls(b"h", &[b"f"], true, false)?, [-2]);
    assert_eq!(db.hlen(b"h")?, 1);
    assert!(write(HashCondition::NoneExist)?);
    assert_eq!(db.hfield_ttls(b"h", &[b"f"], true, false)?, [-1]);
    assert_eq!(db.hget(b"h", b"f")?.as_deref(), Some(b"new".as_slice()));
    Ok(())
}

#[test]
fn xadd_registers_the_first_producer_on_packed_and_resident_streams() -> io::Result<()> {
    use crate::native::{Native, SetView, StreamAddOptions, StreamProducer};

    for resident in [false, true] {
        let raw = ByteStore::new(2);
        let db = Native::new(&raw);
        let key = b"stream";
        if resident {
            // A large predecessor promotes on the next append.
            db.xadd(key, b"1-0", &[(b"f", &[b'x'; 16384])])?;
        }
        let add = || {
            db.xadd_options(
                key,
                b"*",
                &[(b"f", b"value")],
                StreamAddOptions {
                    producer: Some(StreamProducer {
                        producer: b"p",
                        id: Some(b"once"),
                    }),
                    ..Default::default()
                },
            )
        };
        let id = add()?.unwrap();
        assert_eq!(
            raw.native_set_read(key, |v| Ok(matches!(v, SetView::Stream(_))))?,
            resident
        );
        assert_eq!(db.sweep_expired_fields(1)?, 1);
        assert_eq!(add()?.unwrap(), id);

        let after = raw.native_time_millis() + raw.stream_config().idmp_duration * 1000 + 1;
        let queue = raw.native_expiry.get().unwrap();
        assert_eq!(queue.sweep_ready(Some(&raw), &raw, after, 1, true, 0)?, 1);
        assert_ne!(add()?.unwrap(), id);
        assert_eq!(db.xlen(key)?, 2 + usize::from(resident));
    }
    Ok(())
}

#[test]
fn shortening_a_pause_releases_field_alarms_at_the_new_deadline() -> io::Result<()> {
    let raw = ByteStore::new(2);
    let db = crate::native::Native::new(&raw);
    let until = raw.native_time_millis() + 60_000;
    db.hset(b"h", b"f", b"v")?;
    db.hfield_expire(b"h", &[b"f"], Some(until - 1), HashExpireCondition::Always)?;
    raw.native_set_expiry_pause(u64::MAX);
    assert_eq!(db.sweep_expired_fields(1)?, 0);
    raw.native_set_expiry_pause(until);
    assert_eq!(db.sweep_expired_fields(1)?, 0);
    let queue = raw.native_expiry.get().unwrap();
    assert_eq!(queue.sweep_ready(Some(&raw), &raw, until, 1, true, 0)?, 1);
    assert!(!raw.contains_key(b"h"));
    Ok(())
}

#[test]
fn failed_cycle_retains_every_drained_key() -> io::Result<()> {
    let raw = ByteStore::new(2);
    let backend = BytesOnly {
        raw: &raw,
        fail: AtomicBool::new(true),
    };
    for key in [b"a", b"b", b"c"] {
        let value = super::super::ordered::write(
            b'e',
            1,
            [[b"field".as_slice(), b"value", &1u64.to_le_bytes()]],
        )?;
        raw.native_update(key, |_| (value, ()))?;
    }
    assert!(raw.sweep_native_expiry(&backend, 3).is_err());
    for key in [b"a", b"b", b"c"] {
        assert!(raw.contains_key(key));
    }
    assert_eq!(raw.sweep_native_expiry(&backend, 3)?, 3);
    for key in [b"a", b"b", b"c"] {
        assert!(!raw.contains_key(key));
    }
    Ok(())
}

#[test]
fn disabling_waits_for_the_active_cycle_to_finish() {
    let raw = ByteStore::new(2);
    raw.set_active_expiry(true);
    let queue = raw.native_expiry.get().unwrap();
    let running = queue.running.lock();
    std::thread::scope(|scope| {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (finished, result) = std::sync::mpsc::channel();
        let raw = &raw;
        scope.spawn(move || {
            entered.send(()).unwrap();
            raw.set_active_expiry(false);
            finished.send(()).unwrap();
        });
        waiting.recv().unwrap();
        assert!(result.recv_timeout(Duration::from_millis(10)).is_err());
        drop(running);
        result.recv_timeout(Duration::from_secs(1)).unwrap();
    });
    assert!(!raw.active_expiry_enabled());
}

#[test]
fn packed_maintenance_never_counts_as_a_client_read() -> io::Result<()> {
    use crate::native::{Native, encode_hash_expirations};
    let store = ByteStore::new(2);
    store.configure_access(crate::AccessConfig {
        mode: crate::AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    let db = Native::new(&store);
    let memory = store.native_memory().unwrap();
    let frequency = || memory.key_memory(b"h").map(|row| row.unwrap().frequency);
    store.native_set_active_expiry(false);
    let hash = encode_hash_expirations([
        (b"a".as_slice(), b"1".as_slice(), Some(1)),
        (b"b", b"2", None),
    ])?;
    store.native_update(b"h", |_| (hash, ()))?;
    let before = frequency()?;
    assert_eq!(db.sweep_expired_fields(2)?, 0);
    assert_eq!(frequency()?, before);
    store.native_set_active_expiry(true);
    assert_eq!(db.sweep_expired_fields(2)?, 1);
    assert_eq!(frequency()?, before);
    assert_eq!(db.hget(b"h", b"b")?.unwrap(), b"2");
    assert_eq!(frequency()?, before + 1);
    Ok(())
}
