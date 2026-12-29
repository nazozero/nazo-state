use super::*;
use crate::native::bytes_only::BytesOnly;
use std::time::Duration;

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
