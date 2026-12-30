use super::*;
use crate::native::bytes_only::BytesOnly;
use std::time::Duration;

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
        assert_eq!(queue.sweep_ready(&raw, &raw, after, 1, true, 0)?, 1);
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
    assert_eq!(queue.sweep_ready(&raw, &raw, until, 1, true, 0)?, 1);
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
