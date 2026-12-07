use super::*;
use std::cell::Cell;

struct PausedRead {
    inner: Memory,
    until: Instant,
    reads: Cell<usize>,
    snapshots: Cell<usize>,
}
impl Engine for PausedRead {
    type Bytes = [u8];
    fn replace_many<'a>(&self, _: impl Iterator<Item = (&'a [u8], &'a [u8])>) -> io::Result<()> {
        unreachable!()
    }
    fn remove_many<'a>(&self, _: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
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
        self.inner.read_many_dyn(keys, read)
    }
    fn update<R>(
        &self,
        _: &[u8],
        _: impl FnOnce(Option<EntryRef<'_, Self::Bytes>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        unreachable!()
    }
    fn put(&self, _: &[u8], _: &[u8], _: Option<Instant>) -> io::Result<()> {
        unreachable!()
    }
    fn delete(&self, _: &[u8]) -> io::Result<bool> {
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
    let inner = Memory::new(64);
    let until = Instant::now() + Duration::from_millis(100);
    inner.put(b"k", b"v", Some(until)).unwrap();
    inner.put(b"j", b"v", Some(until)).unwrap();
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
fn counter_reply_and_stored_value_share_the_same_decimal_and_keep_the_deadline() {
    let db = Memory::new(1);
    let at = Instant::now() + Duration::from_secs(60);
    for (initial, delta, subtract, expected) in [
        ("0", i64::MAX, false, "9223372036854775807"),
        ("-1", i64::MAX, true, "-9223372036854775808"),
        ("-1", 1, false, "0"),
    ] {
        db.put(b"k", initial.as_bytes(), Some(at)).unwrap();
        let mut out = b"+OK\r\n".to_vec();
        counter(&db, &mut out, b"k", delta, subtract).unwrap();
        assert_eq!(out, format!("+OK\r\n:{expected}\r\n").as_bytes());
        assert_eq!(db.get_owned(b"k").as_deref(), Some(expected.as_bytes()));
        assert_eq!(db.expiration(b"k"), Some(Some(at)));
    }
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
        inner: Memory::new(4),
        until,
        reads: Cell::new(0),
        snapshots: Cell::new(0),
    };
    db.inner.put(b"a", &[0, 255], None).unwrap();
    db.inner.put(b"b", &[], None).unwrap();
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
    // Two bulk headers (8 and 5 digits), their CRLFs and the array header.
    let mut last = vec![1; MAX_FRAME - MAX_BULK - 27];
    let mut out = Vec::from(OK);
    bulk_array(&mut out, &[Some(&large), Some(&last)]);
    assert_eq!(out.len(), OK.len() + MAX_FRAME);
    last.push(1);
    out.truncate(OK.len());
    bulk_array(&mut out, &[Some(&large), Some(&last)]);
    assert_eq!(out, b"+OK\r\n-ERR array reply exceeds service limit\r\n");
    out.truncate(OK.len());
    let native = vec![0; MAX_BULK + 1];
    bulk_array(&mut out, &[None, Some(&native)]);
    assert_eq!(out, b"+OK\r\n-ERR value exceeds service limit\r\n");
}

#[test]
fn bulk_recovery_matches_legacy_value_lengths_and_errors() {
    fn compare(encoded: &[u8]) {
        let legacy = postcard::take_from_bytes::<Vec<u8>>(encoded);
        let bulk = postcard::take_from_bytes::<&[u8]>(encoded)
            .map(|(value, remaining)| (value.to_vec(), remaining));
        assert_eq!(legacy, bulk);
    }

    for len in [0, 1, 127, 128, 16_383, 16_384, 65_537] {
        let value: Vec<_> = (0..len).map(|i| i as u8).collect();
        let mut encoded = postcard::to_stdvec(&value).unwrap();
        compare(&encoded);
        compare(&encoded[..encoded.len() - 1]);
        encoded.extend_from_slice(b"next field");
        compare(&encoded);
    }
    for encoded in [
        &[0x80, 0][..],   // non-minimal length zero
        &[0x81, 0, 0xff], // non-minimal length one
        &[0x80],          // incomplete length
        &[3, 0, 1],       // incomplete payload
        &[0xff; 10],      // length exceeds u64
    ] {
        compare(encoded);
    }
}

#[test]
fn bulk_serialized_values_match_legacy_wal_and_reopen_both_ways() {
    use nazo_state::{DurableStore, WriteStore};
    use std::{fs, time::SystemTime};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("nazo-bulk-format-{}-{nonce}", std::process::id()));
    let old = root.join("old");
    let new = root.join("new");
    let lengths = [0, 1, 127, 128, 255, 16383, 16384, 0, 128, 1, 65537];
    let key = [0u8, 255];
    let value = |n| {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(173))
            .collect::<Vec<_>>()
    };
    {
        let generic = WriteStore::open(&old).unwrap();
        let bulk = WriteStore::open(&new).unwrap();
        for len in lengths {
            generic.insert(key.to_vec(), value(len)).unwrap();
            bulk.put(&key, &value(len), None).unwrap();
        }
        let batched_dir = root.join("batched");
        drop(WriteStore::open(&batched_dir).unwrap());
        let batched = DurableStore::open(&batched_dir).unwrap();
        batched
            .sync_independent_puts(key.to_vec(), lengths.into_iter().map(value).collect())
            .unwrap();
        assert_eq!(
            fs::read(old.join("state.wal")).unwrap(),
            fs::read(batched_dir.join("state.wal")).unwrap()
        );
        // Frozen NZSTATE1 frames written by the original sequence-of-u8 codec.
        let wal = fs::read(old.join("state.wal")).unwrap();
        assert_eq!(wal.len(), 99257);
        let hash = wal.iter().fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
        assert_eq!(hash, 0xd48635c94f4300c3);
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
        let generic = DurableStore::open(&old).unwrap();
        let bulk = DurableStore::open(&new).unwrap();
        let want = value(65537);
        assert!(
            generic
                .read(&key[..], |v| v == Some(want.as_slice()))
                .unwrap()
        );
        assert!(bulk.read(&key[..], |v| v == Some(&want)).unwrap());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn resp_integers_keep_canonical_sign_range_and_binary_errors() {
    for n in [i64::MIN, -10, -1, 0, 1, 10, i64::MAX] {
        assert_eq!(super::number(n.to_string().as_bytes()), Ok(n));
    }
    for invalid in [
        b"".as_slice(),
        b"-",
        b"+",
        b"+1",
        b"-0",
        b"00",
        b"-01",
        b" 1",
        b"1 ",
        b"1a",
        b"1\xff",
        b"9223372036854775808",
        b"-9223372036854775809",
    ] {
        assert_eq!(super::number(invalid), Err(super::INTEGER));
    }
}
