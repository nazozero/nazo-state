use local_decision::Disk;
use local_decision::native::{Change, Clock, Codec, Native};
use std::collections::BTreeMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;

static CASE: AtomicU64 = AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "local-decision-native-{}-{}",
            std::process::id(),
            CASE.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Key(u16, String);
fn key(s: &str) -> Key {
    Key(19, s.to_owned())
}

#[derive(Debug)]
struct Item {
    bytes: Box<[u8]>,
    // Test-only destructor instrumentation; not persisted application state.
    bomb: Option<Arc<AtomicBool>>,
}
fn item(bytes: &[u8]) -> Item {
    Item {
        bytes: bytes.into(),
        bomb: None,
    }
}
impl Drop for Item {
    fn drop(&mut self) {
        if self
            .bomb
            .as_ref()
            .is_some_and(|b| b.swap(false, Ordering::Relaxed))
        {
            panic!("injected destructor panic");
        }
    }
}

struct Example;
impl Codec<Key, Item> for Example {
    const SCHEMA: u64 = 42;
    fn encode_key(&self, key: &Key) -> io::Result<Vec<u8>> {
        let mut raw = key.0.to_le_bytes().to_vec();
        raw.extend_from_slice(key.1.as_bytes());
        Ok(raw)
    }
    fn decode_key(&self, raw: &[u8]) -> io::Result<Key> {
        let (prefix, body) = raw
            .split_at_checked(2)
            .ok_or_else(|| io::Error::other("short key"))?;
        Ok(Key(
            u16::from_le_bytes(prefix.try_into().unwrap()),
            std::str::from_utf8(body)
                .map_err(io::Error::other)?
                .to_owned(),
        ))
    }
    fn encode_value(&self, value: &Item) -> io::Result<Vec<u8>> {
        match value.bytes.as_ref() {
            b"reject" => return Err(io::Error::other("injected encode error")),
            b"panic" => panic!("injected encode panic"),
            _ => (),
        }
        let mut out = u32::try_from(value.bytes.len())
            .map_err(io::Error::other)?
            .to_le_bytes()
            .to_vec();
        out.extend_from_slice(&value.bytes);
        Ok(out)
    }
    fn decode_value(&self, raw: &[u8]) -> io::Result<Item> {
        let (prefix, body) = raw
            .split_at_checked(4)
            .ok_or_else(|| io::Error::other("short value"))?;
        if u32::from_le_bytes(prefix.try_into().unwrap()) as usize != body.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "wrong encoded length",
            ));
        }
        Ok(item(body))
    }
}

#[derive(Clone)]
struct Manual(Arc<AtomicU64>);
impl Manual {
    fn at(nanos: u64) -> Self {
        Self(Arc::new(nanos.into()))
    }
    fn advance(&self, nanos: u64) {
        assert!(self.0.fetch_max(nanos, Ordering::Relaxed) <= nanos);
    }
}
impl Clock for Manual {
    fn now(&self) -> Duration {
        Duration::from_nanos(self.0.load(Ordering::Relaxed))
    }
}

#[test]
fn original_nonclone_value_is_borrowed_then_moved_after_delete() -> io::Result<()> {
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 1, Example)?;
    let input = item(&[0, 255, 1]);
    let address = input.bytes.as_ptr();
    let dynamic = "®/租户\0😀".repeat(25);
    db.transaction([key(&dynamic)], |_| Ok(([Change::Put(input, None)], ())))?;
    assert_eq!(db.get(&key(&dynamic))?.unwrap().bytes.as_ptr(), address);
    let removed = db.take(&key(&dynamic))?.unwrap();
    assert_eq!(removed.bytes.as_ptr(), address);
    drop(db);
    let mut db = Native::open(&dir.0, 1, Example)?;
    assert!(db.get(&key(&dynamic))?.is_none());
    Ok(())
}

#[test]
fn colliding_keys_keep_cold_member_and_expiry_shadows_older_values() -> io::Result<()> {
    // With one leaf every dynamically encoded key has the same home.
    let dir = Temp::new();
    let clock = Manual::at(1_000_000_003);
    let mut db = Native::create_with_clock(&dir.0, 1, Example, clock.clone())?;
    let deadline = Duration::new(1, 8);
    db.transaction([key("A"), key("B")], |_| {
        Ok((
            [
                Change::Put(item(b"old"), None),
                Change::Put(item(b"cold"), None),
            ],
            (),
        ))
    })?;
    db.transaction([key("B"), key("A")], |[b, a]| {
        assert_eq!(b.unwrap().value.bytes.as_ref(), b"cold");
        assert_eq!(a.unwrap().value.bytes.as_ref(), b"old");
        Ok((
            [Change::Keep, Change::Put(item(b"until"), Some(deadline))],
            (),
        ))
    })?;
    db.transaction([key("A")], |[a]| {
        assert_eq!(a.unwrap().expires_at, Some(deadline));
        Ok(([Change::Keep], ()))
    })?;
    clock.advance(1_000_000_007);
    assert_eq!(db.get(&key("A"))?.unwrap().bytes.as_ref(), b"until");
    drop(db);
    let mut db = Native::open_with_clock(&dir.0, 1, Example, clock.clone())?;
    clock.advance(1_000_000_008);
    assert!(db.get(&key("A"))?.is_none());
    db.transaction([key("A"), key("B")], |[a, b]| {
        assert!(a.is_none());
        assert!(b.is_some());
        Ok(([Change::Delete, Change::Keep], ()))
    })?;
    db.transaction([key("A")], |[v]| {
        assert!(v.is_none());
        Ok(([Change::Put(item(b"again"), None)], ()))
    })?;
    drop(db);
    let raw = Disk::open(&dir.0, 1, 42)?;
    assert_eq!(
        raw.get(&Example.encode_key(&key("A"))?)?.unwrap().revision,
        4
    );
    assert_eq!(
        raw.get(&Example.encode_key(&key("B"))?)?.unwrap().revision,
        1
    );
    drop(raw);
    let mut db = Native::open_with_clock(&dir.0, 1, Example, clock)?;
    assert_eq!(db.get(&key("A"))?.unwrap().bytes.as_ref(), b"again");
    assert_eq!(db.get(&key("B"))?.unwrap().bytes.as_ref(), b"cold");
    Ok(())
}

#[test]
fn expired_before_serialization_is_a_durable_delete() -> io::Result<()> {
    let dir = Temp::new();
    let clock = Manual::at(10);
    let mut db = Native::create_with_clock(&dir.0, 1, Example, clock.clone())?;
    db.transaction([key("expired")], |_| {
        clock.advance(20);
        // Encoding this value would fail. The deadline passed in the callback.
        Ok((
            [Change::Put(item(b"reject"), Some(Duration::from_nanos(20)))],
            (),
        ))
    })?;
    assert!(db.get(&key("expired"))?.is_none());
    drop(db);
    let raw = Disk::open(&dir.0, 1, 42)?;
    let record = raw.get(&Example.encode_key(&key("expired"))?)?.unwrap();
    assert_eq!((record.value, record.expiry), (None, None));
    Ok(())
}

#[test]
fn preflight_error_or_panic_leaves_all_old_values_and_handle_usable() -> io::Result<()> {
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 4, Example)?;
    db.transaction([key("x"), key("y")], |_| {
        Ok((
            [
                Change::Put(item(b"before-x"), None),
                Change::Put(item(b"before-y"), None),
            ],
            (),
        ))
    })?;
    let result =
        db.transaction::<2, ()>([key("x"), key("y")], |_| Err(io::Error::other("builder")));
    assert!(result.is_err());
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = db.transaction::<2, ()>([key("x"), key("y")], |_| panic!("builder"));
        }))
        .is_err()
    );
    assert!(
        db.transaction([key("x"), key("y")], |_| Ok((
            [Change::Delete, Change::Put(item(b"reject"), None)],
            ()
        )))
        .is_err()
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = db.transaction([key("x"), key("y")], |_| {
                Ok(([Change::Delete, Change::Put(item(b"panic"), None)], ()))
            });
        }))
        .is_err()
    );
    assert!(
        db.transaction::<2, ()>([key("x"), key("x")], |_| panic!("duplicate admitted"))
            .is_err()
    );
    db.transaction::<0, ()>([], |_| Ok(([], ())))?;
    assert_eq!(db.get(&key("x"))?.unwrap().bytes.as_ref(), b"before-x");
    assert_eq!(db.get(&key("y"))?.unwrap().bytes.as_ref(), b"before-y");
    drop(db);
    let raw = Disk::open(&dir.0, 4, 42)?;
    for s in ["x", "y"] {
        assert_eq!(raw.get(&Example.encode_key(&key(s))?)?.unwrap().revision, 1);
    }
    Ok(())
}

#[test]
fn invalid_typed_payload_refuses_open_and_live_discovery_poisons_handle() -> io::Result<()> {
    let dir = Temp::new();
    let mut raw = Disk::create(&dir.0, 1, 42)?;
    let head = dir.0.join("h-1");
    let good = std::fs::read(&head)?;
    raw.commit(BTreeMap::from([(
        Example.encode_key(&key("bad"))?,
        (Some(vec![5, 0, 0, 0, 8]), None),
    )]))?;
    drop(raw);
    let bad = std::fs::read(&head)?;
    assert!(Disk::open(&dir.0, 1, 43).is_err());
    assert!(Disk::open(&dir.0, 1, 42).is_ok());
    assert!(Native::open(&dir.0, 1, Example).is_err());
    assert_eq!(std::fs::read(&head)?, bad);
    // Inject the same image after a successful open to exercise the cold read path.
    std::fs::write(&head, &good)?;
    let mut db = Native::open(&dir.0, 1, Example)?;
    std::fs::write(&head, &bad)?;
    assert!(db.get(&key("bad")).is_err());
    assert!(db.get(&key("unrelated")).is_err());
    assert!(db.transaction::<0, ()>([], |_| Ok(([], ()))).is_err());
    Ok(())
}

#[test]
fn noncanonical_key_roundtrip_cannot_publish() -> io::Result<()> {
    struct Broken;
    impl Codec<Key, Item> for Broken {
        const SCHEMA: u64 = 9;
        fn encode_key(&self, _: &Key) -> io::Result<Vec<u8>> {
            Ok(vec![0])
        }
        fn decode_key(&self, _: &[u8]) -> io::Result<Key> {
            Ok(key("other"))
        }
        fn encode_value(&self, _: &Item) -> io::Result<Vec<u8>> {
            unreachable!()
        }
        fn decode_value(&self, _: &[u8]) -> io::Result<Item> {
            unreachable!()
        }
    }
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 1, Broken)?;
    assert!(
        db.transaction::<1, ()>([key("original")], |_| panic!("invalid key admitted"))
            .is_err()
    );
    drop(db);
    assert!(Disk::open(&dir.0, 1, 9)?.get(&[0])?.is_none());
    Ok(())
}

#[test]
fn destructor_panic_after_commit_cannot_leave_a_partial_native_cache() -> io::Result<()> {
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 2, Example)?;
    let mut exploding = item(b"old");
    exploding.bomb = Some(Arc::new(true.into()));
    db.transaction([key("x")], |_| Ok(([Change::Put(exploding, None)], ())))?;
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = db.transaction([key("x"), key("y")], |_| {
                Ok((
                    [
                        Change::Put(item(b"new-x"), None),
                        Change::Put(item(b"new-y"), None),
                    ],
                    (),
                ))
            });
        }))
        .is_err()
    );
    assert_eq!(db.get(&key("x"))?.unwrap().bytes.as_ref(), b"new-x");
    assert_eq!(db.get(&key("y"))?.unwrap().bytes.as_ref(), b"new-y");
    drop(db);
    let mut db = Native::open(&dir.0, 2, Example)?;
    assert_eq!(db.get(&key("x"))?.unwrap().bytes.as_ref(), b"new-x");
    assert_eq!(db.get(&key("y"))?.unwrap().bytes.as_ref(), b"new-y");
    Ok(())
}

#[test]
fn failed_disk_update_closes_warm_reads_until_verified_reopen() -> io::Result<()> {
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 1, Example)?;
    db.transaction([key("warm")], |_| {
        Ok(([Change::Put(item(b"ack"), None)], ()))
    })?;
    let stage = dir.0.join("stage-1");
    // A directory at the staging name makes remove_file fail before rename.
    std::fs::create_dir(&stage)?;
    assert!(
        db.transaction([key("warm")], |_| Ok((
            [Change::Put(item(b"lost"), None)],
            ()
        )))
        .is_err()
    );
    assert!(db.get(&key("warm")).is_err());
    assert!(db.take(&key("warm")).is_err());
    drop(db);
    std::fs::remove_dir(&stage)?;
    let mut db = Native::open(&dir.0, 1, Example)?;
    assert_eq!(db.get(&key("warm"))?.unwrap().bytes.as_ref(), b"ack");
    Ok(())
}

#[test]
fn canonical_codec_preserves_native_equivalence_across_distinct_representations() -> io::Result<()>
{
    struct Folded(String);
    impl PartialEq for Folded {
        fn eq(&self, other: &Self) -> bool {
            self.0.eq_ignore_ascii_case(&other.0)
        }
    }
    impl Eq for Folded {}
    struct FoldedCodec;
    impl Codec<Folded, Item> for FoldedCodec {
        const SCHEMA: u64 = 19;
        fn encode_key(&self, k: &Folded) -> io::Result<Vec<u8>> {
            Ok(k.0.to_ascii_lowercase().into_bytes())
        }
        fn decode_key(&self, raw: &[u8]) -> io::Result<Folded> {
            Ok(Folded(
                std::str::from_utf8(raw)
                    .map_err(io::Error::other)?
                    .to_owned(),
            ))
        }
        fn encode_value(&self, v: &Item) -> io::Result<Vec<u8>> {
            Example.encode_value(v)
        }
        fn decode_value(&self, raw: &[u8]) -> io::Result<Item> {
            Example.decode_value(raw)
        }
    }
    let dir = Temp::new();
    let mut db = Native::create(&dir.0, 4, FoldedCodec)?;
    db.transaction([Folded("Key".to_owned())], |_| {
        Ok(([Change::Put(item(b"one"), None)], ()))
    })?;
    assert!(
        db.transaction::<2, ()>(
            [Folded("key".to_owned()), Folded("KEY".to_owned())],
            |_| panic!("equal native keys admitted")
        )
        .is_err()
    );
    drop(db);
    let mut db = Native::open(&dir.0, 4, FoldedCodec)?;
    assert_eq!(
        db.take(&Folded("kEy".to_owned()))?.unwrap().bytes.as_ref(),
        b"one"
    );
    assert!(db.get(&Folded("Key".to_owned()))?.is_none());
    drop(db);
    // Well-formed UTF-8 which decodes to a key but is not its canonical spelling.
    let mut raw = Disk::open(&dir.0, 4, FoldedCodec::SCHEMA)?;
    raw.commit(BTreeMap::from([(b"UPPER".to_vec(), (None, None))]))?;
    drop(raw);
    assert!(Disk::open(&dir.0, 4, FoldedCodec::SCHEMA).is_ok());
    assert!(Native::open(&dir.0, 4, FoldedCodec).is_err());
    Ok(())
}
