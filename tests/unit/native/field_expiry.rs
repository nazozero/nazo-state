use super::*;
use crate::EntryRef;
use std::time::{Duration, Instant};

struct Failing<'a> {
    raw: &'a ByteStore,
    fail: AtomicBool,
}
impl NativeBackend for Failing<'_> {
    fn native_read_many<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.raw.native_read_many(keys, read)
    }
    fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
        self.raw.native_put_many(pairs)
    }
    fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
        self.raw.native_ttl(key)
    }
    fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
        self.raw.native_expire(key, at)
    }
    fn native_read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        self.raw.native_read(key, read)
    }
    fn native_update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        if self.fail.swap(false, Ordering::AcqRel) {
            Err(io::Error::other("injected expiry write failure"))
        } else {
            self.raw.native_update(key, edit)
        }
    }
}

#[test]
fn failed_cycle_retains_every_drained_key() -> io::Result<()> {
    let raw = ByteStore::new(2);
    let backend = Failing {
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
