use super::*;
use std::cell::Cell;

struct PausedRead {
    inner: Memory,
    until: Instant,
    reads: Cell<usize>,
    snapshots: Cell<usize>,
}
impl Engine for PausedRead {
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Vec<u8>>) -> R) -> io::Result<R> {
        self.reads.set(self.reads.get() + 1);
        let result = self.inner.get(key, f)?;
        std::thread::sleep(
            self.until.saturating_duration_since(Instant::now()) + Duration::from_millis(1),
        );
        Ok(result)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&Vec<u8>>]) -> R,
    ) -> io::Result<R> {
        self.snapshots.set(self.snapshots.get() + 1);
        Ok(self.inner.read_many_dyn(keys, read).unwrap())
    }
    fn update<R>(
        &self,
        _: Vec<u8>,
        _: impl FnOnce(Option<EntryRef<'_, Vec<u8>>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        unreachable!()
    }
    fn put(&self, _: Vec<u8>, _: Vec<u8>, _: Option<Instant>) -> io::Result<()> {
        unreachable!()
    }
    fn take(&self, _: &[u8]) -> io::Result<Option<Vec<u8>>> {
        unreachable!()
    }
    fn expire(&self, _: &[u8], _: Option<Instant>) -> io::Result<bool> {
        unreachable!()
    }
    fn sweep(&self) -> io::Result<()> {
        unreachable!()
    }
}
fn run(wire: &[u8], distinct: bool) {
    let inner = Memory::with_shards(0, 64);
    let until = Instant::now() + Duration::from_millis(100);
    inner
        .put(b"k".to_vec(), b"v".to_vec(), Some(until))
        .unwrap();
    inner
        .put(b"j".to_vec(), b"v".to_vec(), Some(until))
        .unwrap();
    let db = PausedRead {
        inner,
        until,
        reads: Cell::new(0),
        snapshots: Cell::new(0),
    };
    let mut decoder = crate::resp::Decoder::default();
    assert!(
        matches!(decoder.parse(wire), Ok(Some(crate::resp::Frame::Command(n))) if n == wire.len())
    );
    let mut reply = Vec::new();
    execute(&db, decoder.command(wire), &mut reply).unwrap();
    assert_eq!(reply, b":2\r\n");
    assert_eq!(db.reads.get(), usize::from(!distinct));
    assert_eq!(db.snapshots.get(), usize::from(distinct));
}
#[test]
fn repeated_exists_cannot_cross_expiry_between_reads() {
    run(b"*3\r\n$6\r\nEXISTS\r\n$1\r\nk\r\n$1\r\nk\r\n", false);
}
#[test]
fn distinct_exists_uses_one_atomic_visibility_instant() {
    run(b"*3\r\n$6\r\nEXISTS\r\n$1\r\nk\r\n$1\r\nj\r\n", true);
}
