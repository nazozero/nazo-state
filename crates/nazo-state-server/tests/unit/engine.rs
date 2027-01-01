use super::*;
use std::cell::Cell;

#[cfg(feature = "disk")]
#[test]
fn disk_checkpoint_runs_off_caller_and_bounds_pending_requests() {
    use std::sync::mpsc;
    let dir = crate::test_directory::Directory::new();
    let db = Disk::new(nazo_state::DiskStore::open(&dir.0).unwrap()).unwrap();
    let timeout = Duration::from_secs(5);
    let (entered, first) = mpsc::channel();
    let (resume, release) = mpsc::channel();
    let (finished, second) = mpsc::channel();
    db.submit_checkpoint(Box::new(move |result| {
        result.unwrap();
        entered.send(std::thread::current().id()).unwrap();
        release.recv_timeout(timeout).unwrap();
    }))
    .unwrap();
    let worker = first.recv_timeout(timeout).unwrap();
    assert_ne!(worker, std::thread::current().id());
    db.submit_checkpoint(Box::new(move |result| {
        result.unwrap();
        finished.send(std::thread::current().id()).unwrap();
    }))
    .unwrap();
    assert_eq!(
        db.submit_checkpoint(Box::new(|_| unreachable!()))
            .unwrap_err()
            .kind(),
        io::ErrorKind::WouldBlock
    );
    resume.send(()).unwrap();
    assert_eq!(second.recv_timeout(timeout).unwrap(), worker);
}

#[test]
fn resp_expiration_uses_one_wall_millisecond_for_the_target_and_due_decision() {
    let anchor = clock();
    let millis = || {
        anchor
            .sample()
            .unwrap()
            .0
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis()
    };
    let before = millis();
    let (target, due) = deadline(Instant::now(), b"PX", b"60000", true).unwrap();
    let after = millis();
    let stamp = anchor
        .to_wall(target)
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap();
    assert!(!due);
    assert_eq!(stamp.subsec_nanos() % 1_000_000, 0);
    assert!((before + 60_000..=after + 60_000).contains(&stamp.as_millis()));
    let (past, due) = deadline(Instant::now(), b"PXAT", b"1", true).unwrap();
    assert!(due);
    assert!(past <= Instant::now());
}

struct PausedRead {
    inner: Memory,
    until: Instant,
    reads: Cell<usize>,
    snapshots: Cell<usize>,
}
impl Engine for PausedRead {
    fn replace_many(&self, _: &[(&[u8], &[u8])]) -> io::Result<()> {
        unreachable!()
    }
    fn remove_many<'a>(&self, _: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        unreachable!()
    }
    fn get<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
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
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        self.snapshots.set(self.snapshots.get() + 1);
        self.inner.read_many_dyn(keys, read)
    }
    fn update<R>(
        &self,
        _: &[u8],
        _: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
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
fn mget_decodes_escaped_and_non_string_values_across_the_inline_limit() {
    let db = Memory::new(4);
    db.put(b"a", &encode_string(b"\xffx"), None).unwrap();
    nazo_state::native::Native::new(&db)
        .hset(b"h", b"f", b"v")
        .unwrap();
    db.put(b"e", b"", None).unwrap();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for n in [
            1,
            8,
            9,
            nazo_state::MAX_READ_KEYS,
            nazo_state::MAX_READ_KEYS + 1,
        ] {
            let mut args = vec![b"MGET".as_slice()];
            let mut expected = format!("*{n}\r\n").into_bytes();
            for i in 0..n {
                let (key, bytes): (&[u8], &[u8]) = match i % 4 {
                    0 => (b"a", b"$2\r\n\xffx\r\n"),
                    1 => (b"h", crate::resp::nil(version)),
                    2 => (b"e", b"$0\r\n\r\n"),
                    _ => (b"absent", crate::resp::nil(version)),
                };
                args.push(key);
                expected.extend_from_slice(bytes);
            }
            let mut reply = Vec::new();
            execute_version(&db, Args::Borrowed(&args), &mut reply, version).unwrap();
            assert_eq!(reply, expected);
        }
    }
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
fn borrowed_and_owned_decoders_agree_on_lengths_and_errors() {
    fn compare(encoded: &[u8]) {
        let owned = postcard::take_from_bytes::<Vec<u8>>(encoded);
        let bulk = postcard::take_from_bytes::<&[u8]>(encoded)
            .map(|(value, remaining)| (value.to_vec(), remaining));
        assert_eq!(owned, bulk);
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
fn owned_and_borrowed_puts_share_frames_and_checkpoint_state() {
    use nazo_state::{DurableStore, WriteStore};
    use std::{fs, time::SystemTime};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("nazo-bulk-format-{}-{nonce}", std::process::id()));
    let owned = root.join("owned");
    let borrowed = root.join("borrowed");
    let lengths = [0, 1, 127, 128, 255, 16383, 16384, 0, 128, 1, 65537];
    let key = [0u8, 255];
    let value = |n| {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(173))
            .collect::<Vec<_>>()
    };
    {
        let generic = WriteStore::open(&owned).unwrap();
        let bulk = WriteStore::open(&borrowed).unwrap();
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
            fs::read(owned.join("state.wal")).unwrap(),
            fs::read(batched_dir.join("state.wal")).unwrap()
        );
        generic.durability_barrier().unwrap();
        bulk.durability_barrier().unwrap();
        assert_eq!(
            fs::read(owned.join("state.wal")).unwrap(),
            fs::read(borrowed.join("state.wal")).unwrap()
        );
        generic.checkpoint().unwrap();
        bulk.checkpoint().unwrap();
        assert_eq!(
            fs::read(owned.join("state.wal")).unwrap(),
            fs::read(borrowed.join("state.wal")).unwrap()
        );
    }
    {
        let generic = DurableStore::open(&owned).unwrap();
        let bulk = DurableStore::open(&borrowed).unwrap();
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

#[cfg(all(target_os = "linux", target_arch = "x86_64", feature = "search"))]
#[test]
fn engine_layout_matches_linux_baseline() {
    use std::mem::{align_of, size_of};
    fn check<T>(expected: usize, alignment: usize) {
        assert_eq!((size_of::<T>(), align_of::<T>()), (expected, alignment));
    }
    check::<Persisted<true>>(104, 8);
    check::<Persisted<false>>(104, 8);
    check::<PersistedView<true>>(16, 8);
    check::<PersistedView<false>>(16, 8);
    check::<SetOptions>(48, 8);
    check::<ReadReply>(24, 8);
    check::<FastCmd>(1, 1);
    // The search cache shares one Arc to the store memory totals.
    check::<Memory>(192, 8);
}
