use super::*;
use std::cell::Cell;

struct PausedRead {
    inner: Memory,
    until: Instant,
    reads: Cell<usize>,
    snapshots: Cell<usize>,
}
impl Engine for PausedRead {
    type Bytes = Box<[u8]>;
    fn replace_many<'a>(&self, _: impl Iterator<Item = (&'a [u8], &'a [u8])>) -> io::Result<()> {
        unreachable!()
    }
    fn remove_many(&self, _: Vec<Vec<u8>>) -> io::Result<usize> {
        unreachable!()
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&Self::Bytes>) -> R) -> io::Result<R> {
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
        read: impl FnOnce(&[Option<&Self::Bytes>]) -> R,
    ) -> io::Result<R> {
        self.snapshots.set(self.snapshots.get() + 1);
        Ok(self.inner.read_many_dyn(keys, read).unwrap())
    }
    fn update<R>(
        &self,
        _: &[u8],
        _: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Self::Bytes>, R),
    ) -> io::Result<R> {
        unreachable!()
    }
    fn put(&self, _: &[u8], _: Vec<u8>, _: Option<Instant>) -> io::Result<()> {
        unreachable!()
    }
    fn take(&self, _: &[u8]) -> io::Result<Option<Vec<u8>>> {
        unreachable!()
    }
    fn expire(&self, _: &[u8], _: Option<Instant>) -> io::Result<bool> {
        unreachable!()
    }
    fn expire_if(
        &self,
        _: &[u8],
        _: Option<Instant>,
        _: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        unreachable!()
    }
    fn sweep(&self) -> io::Result<()> {
        unreachable!()
    }
}
fn run(wire: &[u8], distinct: bool) {
    let inner = Memory::with_shards(0, 64);
    let until = Instant::now() + Duration::from_millis(100);
    inner.put(b"k", b"v".to_vec(), Some(until)).unwrap();
    inner.put(b"j", b"v".to_vec(), Some(until)).unwrap();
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

#[test]
fn mget_serializes_one_snapshot_in_argument_order() {
    let until = Instant::now() + Duration::from_secs(20);
    let db = PausedRead {
        inner: Memory::with_shards(0, 4),
        until,
        reads: Cell::new(0),
        snapshots: Cell::new(0),
    };
    db.inner.put(b"a", vec![0, 255], None).unwrap();
    db.inner.put(b"b", Vec::new(), None).unwrap();
    let wire = b"*5\r\n$4\r\nmget\r\n$1\r\na\r\n$1\r\nx\r\n$1\r\nb\r\n$1\r\na\r\n";
    let mut decoder = crate::resp::Decoder::default();
    assert!(matches!(
        decoder.parse(wire),
        Ok(Some(crate::resp::Frame::Command(_)))
    ));
    let mut out = Vec::new();
    assert!(!execute(&db, decoder.command(wire), &mut out).unwrap());
    assert_eq!(
        out,
        b"*4\r\n$2\r\n\0\xff\r\n$-1\r\n$0\r\n\r\n$2\r\n\0\xff\r\n"
    );
    assert_eq!((db.reads.get(), db.snapshots.get()), (0, 1));
}

#[test]
fn mget_checks_the_entire_reply_before_appending() {
    use crate::resp::{MAX_BULK, MAX_FRAME, bulk_array};
    let large = vec![0; MAX_BULK];
    // Three bulk headers, their CRLFs, and the array header occupy 35 bytes.
    let mut last = vec![1; MAX_FRAME - 2 * MAX_BULK - 35];
    let mut out = Vec::from(OK);
    bulk_array(&mut out, &[Some(&large), Some(&large), Some(&last)]);
    assert_eq!(out.len(), OK.len() + MAX_FRAME);
    last.push(1);
    out.truncate(OK.len());
    bulk_array(&mut out, &[Some(&large), Some(&large), Some(&last)]);
    assert_eq!(out, b"+OK\r\n-ERR array reply exceeds service limit\r\n");
    out.truncate(OK.len());
    let native = vec![0; MAX_BULK + 1];
    bulk_array(&mut out, &[None, Some(&native)]);
    assert_eq!(out, b"+OK\r\n-ERR value exceeds service limit\r\n");
}

#[test]
fn bulk_serialized_values_match_legacy_wal_and_reopen_both_ways() {
    use nazo_state::WriteStore;
    use std::{fs, time::SystemTime};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("nazo-bulk-format-{}-{nonce}", std::process::id()));
    let old = root.join("old");
    let new = root.join("new");
    let lengths = [0, 1, 127, 128, 255, 16383, 16384, 65537];
    let key = [0u8, 255];
    let value = |n| {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(173))
            .collect::<Vec<_>>()
    };
    {
        let generic = WriteStore::<Vec<u8>, Vec<u8>>::open(&old).unwrap();
        let bulk = WriteStore::<Vec<u8>, StoredBytes>::open(&new).unwrap();
        for len in lengths {
            generic.insert(key.to_vec(), value(len)).unwrap();
            bulk.insert(key.to_vec(), StoredBytes(value(len))).unwrap();
        }
        generic.durability_barrier().unwrap();
        bulk.durability_barrier().unwrap();
        assert_eq!(
            fs::read(old.join("state.wal")).unwrap(),
            fs::read(new.join("state.wal")).unwrap()
        );
        generic.checkpoint().unwrap();
        bulk.checkpoint().unwrap();
        assert_eq!(
            fs::read(old.join("state.wal")).unwrap(),
            fs::read(new.join("state.wal")).unwrap()
        );
    }
    {
        let generic = Sync::open(&old).unwrap();
        let bulk = DurableStore::<Vec<u8>, Vec<u8>>::open(&new).unwrap();
        let want = value(65537);
        assert!(
            generic
                .read(&key[..], |v| v.map(AsRef::as_ref) == Some(want.as_slice()))
                .unwrap()
        );
        assert!(bulk.read(&key[..], |v| v == Some(&want)).unwrap());
    }
    fs::remove_dir_all(root).unwrap();
}
