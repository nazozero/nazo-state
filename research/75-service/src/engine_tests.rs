use super::*;
use std::cell::Cell;

struct PausedRead {
    inner: Memory,
    until: Instant,
    reads: Cell<usize>,
    transactions: Cell<usize>,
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
    fn exists_n<const N: usize>(&self, keys: [Vec<u8>; N], counts: [i64; N]) -> io::Result<i64> {
        self.transactions.set(self.transactions.get() + 1);
        self.inner.exists_n(keys, counts)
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
fn run(wire: &[u8], unique: bool) {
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
        transactions: Cell::new(0),
    };
    let mut decoder = crate::resp::Decoder::default();
    assert_eq!(decoder.parse(wire), Ok(Some(wire.len())));
    let mut reply = Vec::new();
    execute(&db, decoder.command(wire), &mut reply).unwrap();
    assert_eq!(reply, b":2\r\n");
    assert_eq!(db.reads.get(), usize::from(!unique));
    assert_eq!(db.transactions.get(), usize::from(unique));
}
#[test]
fn repeated_exists_cannot_cross_expiry_between_reads() {
    run(b"*3\r\n$6\r\nEXISTS\r\n$1\r\nk\r\n$1\r\nk\r\n", false);
}
#[test]
fn distinct_exists_uses_one_atomic_visibility_instant() {
    run(b"*3\r\n$6\r\nEXISTS\r\n$1\r\nk\r\n$1\r\nj\r\n", true);
}
