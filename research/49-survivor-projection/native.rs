//! Codec and ownership contract tests for the byte store, using one exclusive adapter.
//! Tests supply logical time, monotone within an open handle, resampled on open.
//! Reads select the newest row before
//! checking its deadline. An expired row still shadows every earlier value.
use super::Store;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::Duration;

trait Codec {
    type Key: Eq;
    type Value;
    fn key(&self, key: &Self::Key) -> io::Result<Vec<u8>>;
    fn parse_key(&self, bytes: &[u8]) -> io::Result<Self::Key>;
    fn value(&self, value: &Self::Value) -> io::Result<Vec<u8>>;
    fn parse_value(&self, bytes: &[u8]) -> io::Result<Self::Value>;
}

type Row<V> = (V, Option<Duration>);
type Change<K, V> = (K, Option<Row<V>>);

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, msg)
}

fn envelope(payload: &[u8], expiry: Option<Duration>) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(payload.len() + if expiry.is_some() { 13 } else { 1 });
    bytes.push(u8::from(expiry.is_some()));
    if let Some(deadline) = expiry {
        bytes.extend(deadline.as_secs().to_le_bytes());
        bytes.extend(deadline.subsec_nanos().to_le_bytes());
    }
    bytes.extend_from_slice(payload);
    bytes
}

fn decode_envelope(bytes: &[u8]) -> io::Result<(&[u8], Option<Duration>)> {
    match bytes.split_first() {
        Some((0, payload)) => Ok((payload, None)),
        Some((1, body)) if body.len() >= 12 => {
            let secs = u64::from_le_bytes(body[..8].try_into().unwrap());
            let nanos = u32::from_le_bytes(body[8..12].try_into().unwrap());
            if nanos >= 1_000_000_000 {
                return Err(invalid("noncanonical TTL nanoseconds"));
            }
            Ok((&body[12..], Some(Duration::new(secs, nanos))))
        }
        _ => Err(invalid("invalid value envelope")),
    }
}

struct Native<C: Codec> {
    store: Store,
    codec: C,
    resident: BTreeMap<Vec<u8>, Row<C::Value>>,
    poisoned: bool,
    clock_floor: Duration,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct ExpiryScan {
    rows: usize,
    value_headers: usize,
    header_bytes: usize,
    expired: usize,
    expired_key_bytes: usize,
}

impl<C: Codec> Native<C> {
    fn open(path: &Path, create: bool, codec: C) -> io::Result<Self> {
        Ok(Self {
            store: Store::open(path, create)?,
            codec,
            resident: BTreeMap::new(),
            poisoned: false,
            clock_floor: Duration::ZERO,
        })
    }

    fn canonical(&self, key: &C::Key) -> io::Result<Vec<u8>> {
        if self.poisoned {
            return Err(io::Error::other("uncertain commit; reopen required"));
        }
        let bytes = self.codec.key(key)?;
        let decoded = self.codec.parse_key(&bytes)?;
        if decoded != *key || self.codec.key(&decoded)? != bytes {
            return Err(invalid("noncanonical key"));
        }
        Ok(bytes)
    }

    fn apply(&mut self, lane: usize, changes: Vec<Change<C::Key, C::Value>>) -> io::Result<()> {
        let mut seen = BTreeSet::new();
        let mut encoded = Vec::new();
        let mut native = Vec::new();
        for (key, row) in changes {
            let key = self.canonical(&key)?;
            if !seen.insert(key.clone()) {
                return Err(invalid("duplicate transaction key"));
            }
            let body = match &row {
                Some((v, expiry)) => Some(envelope(&self.codec.value(v)?, *expiry)),
                None => None,
            };
            encoded.push((key.clone(), body));
            native.push((key, row));
        }
        self.poisoned = true;
        self.store.commit(lane, encoded)?;
        let mut retired = Vec::with_capacity(native.len());
        for (key, change) in native {
            retired.push(match change {
                Some(row) => self.resident.insert(key, row),
                None => self.resident.remove(&key),
            });
        }
        self.poisoned = false;
        drop(retired);
        Ok(())
    }

    fn get_at(&mut self, key: &C::Key, now: Duration) -> io::Result<Option<&C::Value>> {
        let key = self.canonical(key)?;
        self.clock_floor = self.clock_floor.max(now);
        let now = self.clock_floor;
        if !self.resident.contains_key(&key)
            && let Some(wire) = self.store.get(&key)?
        {
            let (payload, expiry) = decode_envelope(&wire)?;
            self.resident
                .insert(key.clone(), (self.codec.parse_value(payload)?, expiry));
        }
        Ok(self
            .resident
            .get(&key)
            .filter(|(_, expiry)| expiry.is_none_or(|deadline| now < deadline))
            .map(|(value, _)| value))
    }

    // Single exclusive adapter. All durable current rows are available in the
    // byte store, including keys that no native caller has read since open.
    fn seal_expiry(&mut self, lane: usize, now: Duration) -> io::Result<ExpiryScan> {
        if self.poisoned {
            return Err(io::Error::other("uncertain commit; reopen required"));
        }
        self.store.ready()?;
        let now = self.clock_floor.max(now);
        let mut scan = ExpiryScan::default();
        let mut expired = Vec::new();
        for table in &self.store.tables {
            for (key, row) in table.lock().unwrap().iter() {
                scan.rows += 1;
                if let Some(wire) = &row.value {
                    let (_, deadline) = decode_envelope(wire)?;
                    scan.value_headers += 1;
                    scan.header_bytes += if deadline.is_some() { 13 } else { 1 };
                    if deadline.is_some_and(|d| d <= now) {
                        scan.expired += 1;
                        scan.expired_key_bytes += key.len();
                        expired.push(key.clone());
                    }
                }
            }
        }
        if !expired.is_empty() {
            let deletes = expired.iter().map(|k| (k.clone(), None)).collect();
            self.poisoned = true;
            if let Err(err) = self.store.commit(lane, deletes) {
                // Format-size rejection precedes I/O. A write/sync error
                // closes the byte handle and must also close the adapter.
                self.poisoned = self.store.ready().is_err();
                return Err(err);
            }
            // Restore coherence for every key before running any destructor.
            let retired: Vec<_> = expired
                .iter()
                .filter_map(|k| self.resident.remove(k))
                .collect();
            self.poisoned = false;
            drop(retired);
        }
        self.clock_floor = now;
        Ok(scan)
    }

    fn take_at(
        &mut self,
        lane: usize,
        key: &C::Key,
        now: Duration,
    ) -> io::Result<Option<C::Value>> {
        if self.get_at(key, now)?.is_none() {
            return Ok(None);
        }
        let key = self.canonical(key)?;
        self.poisoned = true;
        self.store.commit(lane, vec![(key.clone(), None)])?;
        let value = self.resident.remove(&key).map(|(value, _)| value);
        self.poisoned = false;
        Ok(value)
    }
}

#[derive(Eq, PartialEq)]
struct QualifiedKey(Vec<u8>, Vec<u8>);
struct Owned(Box<[u8]>); // Intentionally has no Clone implementation.
struct BinaryCodec;

impl Codec for BinaryCodec {
    type Key = QualifiedKey;
    type Value = Owned;
    fn key(&self, key: &QualifiedKey) -> io::Result<Vec<u8>> {
        let n = u32::try_from(key.0.len()).map_err(|_| invalid("namespace too large"))?;
        let mut out = n.to_le_bytes().to_vec();
        out.extend_from_slice(&key.0);
        out.extend_from_slice(&key.1);
        Ok(out)
    }
    fn parse_key(&self, bytes: &[u8]) -> io::Result<QualifiedKey> {
        let (length, body) = bytes
            .split_at_checked(4)
            .ok_or_else(|| invalid("short namespace"))?;
        let n = u32::from_le_bytes(length.try_into().unwrap()) as usize;
        let (a, b) = body
            .split_at_checked(n)
            .ok_or_else(|| invalid("bad namespace extent"))?;
        Ok(QualifiedKey(a.to_vec(), b.to_vec()))
    }
    fn value(&self, v: &Owned) -> io::Result<Vec<u8>> {
        Ok(v.0.to_vec())
    }
    fn parse_value(&self, bytes: &[u8]) -> io::Result<Owned> {
        Ok(Owned(bytes.into()))
    }
}

struct TestDirectory(std::path::PathBuf);

impl TestDirectory {
    fn create() -> io::Result<Self> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fold-native-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_dynamic_keys_expiry_and_owned_take_across_fold() -> io::Result<()> {
    let tmp = TestDirectory::create()?;
    let path = tmp.0.as_path();
    let key = || QualifiedKey(vec![0, 255], vec![1, 0]);
    let cold = || QualifiedKey(vec![0], vec![255, 1, 0]);
    let deleted = || QualifiedKey(vec![], vec![]);
    let movable = || QualifiedKey(vec![0; 71], vec![255; 129]);
    let val = |s: &[u8]| Owned(s.into());
    let before = Duration::new(7, 998);
    let deadline = Duration::new(7, 999);
    let after = Duration::from_secs(8);
    let owned = val(b"exact allocation");
    let ptr = owned.0.as_ptr();

    let mut db = Native::open(path, true, BinaryCodec)?;
    db.apply(
        0,
        vec![
            (key(), Some((val(b"old"), None))),
            (cold(), Some((val(b"cold"), None))),
            (deleted(), Some((val(b"older-deleted"), None))),
        ],
    )?;
    db.apply(
        1,
        vec![
            (key(), Some((val(b"latest"), Some(deadline)))),
            (deleted(), None),
            (movable(), Some((owned, None))),
        ],
    )?;
    assert_eq!(db.get_at(&key(), before)?.unwrap().0.as_ref(), b"latest");
    assert!(db.get_at(&key(), deadline)?.is_none());
    db.store.fold()?;
    let returned = db.take_at(0, &movable(), after)?.unwrap();
    assert_eq!(returned.0.as_ptr(), ptr);
    assert_eq!(&*returned.0, b"exact allocation");
    drop(db);

    let mut db = Native::open(path, false, BinaryCodec)?;
    assert!(db.get_at(&key(), after)?.is_none());
    assert!(db.get_at(&deleted(), after)?.is_none());
    assert!(db.get_at(&movable(), after)?.is_none());
    assert_eq!(db.get_at(&cold(), after)?.unwrap().0.as_ref(), b"cold");
    // The inherited wall-clock contract samples time again after process restart.
    // Rolling it back can reveal the latest expiring version, never "old".
    drop(db);
    let mut db = Native::open(path, false, BinaryCodec)?;
    assert_eq!(db.get_at(&key(), before)?.unwrap().0.as_ref(), b"latest");
    assert!(db.get_at(&key(), after)?.is_none());
    db.apply(1, vec![(key(), Some((val(b"new after expiry"), None)))])?;
    db.store.fold()?;
    drop(db);
    let mut db = Native::open(path, false, BinaryCodec)?;
    assert_eq!(
        db.get_at(&key(), after)?.unwrap().0.as_ref(),
        b"new after expiry"
    );
    assert!(db.get_at(&deleted(), after)?.is_none());
    assert!(db.get_at(&movable(), after)?.is_none());
    Ok(())
}

#[test]
fn envelope_cost_and_malformed_ttl() {
    let v = [0; 32];
    assert_eq!(envelope(&v, None).len(), 33);
    assert_eq!(envelope(&v, Some(Duration::ZERO)).len(), 45);
    for len in 0..13 {
        assert!(decode_envelope(&vec![1; len]).is_err());
    }
    let mut bad = envelope(&v, Some(Duration::ZERO));
    bad[9..13].copy_from_slice(&1_000_000_000u32.to_le_bytes());
    assert!(decode_envelope(&bad).is_err());
    assert!(decode_envelope(&[2]).is_err());
}

#[test]
fn sealed_expiry_charges_one_bounded_decision_then_survives_rollback() -> io::Result<()> {
    let tmp = TestDirectory::create()?;
    let path = tmp.0.as_path();
    let key = |n: u8| QualifiedKey(Vec::new(), vec![0, 0, 0, n]);
    let val = |s: &[u8]| Owned(s.into());
    let future = Duration::new(9, 2);
    let deadline = Duration::new(9, 1);
    let early = Duration::from_secs(8);
    let mut db = Native::open(path, true, BinaryCodec)?;
    db.apply(
        0,
        vec![
            (key(1), Some((val(b"old"), None))),
            (key(3), Some((val(b"cold"), None))),
        ],
    )?;
    db.apply(
        1,
        vec![
            (key(1), Some((val(b"expires"), Some(deadline)))),
            (key(2), Some((val(b"also expires"), Some(deadline)))),
            (key(4), Some((val(b"future"), Some(future)))),
        ],
    )?;
    drop(db);
    let mut db = Native::open(path, false, BinaryCodec)?;
    assert!(db.resident.is_empty());
    assert!(db.get_at(&key(1), deadline)?.is_none());
    assert!(db.get_at(&key(1), early)?.is_none()); // same handle cannot regain expired state
    let before = db.store.cost();
    let scan = db.seal_expiry(2, early)?; // uses the established monotone floor
    let sealed = db.store.cost();
    assert_eq!(
        scan,
        ExpiryScan {
            rows: 4,
            value_headers: 4,
            header_bytes: 40,
            expired: 2,
            expired_key_bytes: 16
        }
    );
    assert_eq!(
        (
            sealed.write - before.write,
            sealed.read - before.read,
            sealed.file_sync - before.file_sync,
            sealed.dir_sync - before.dir_sync
        ),
        (44, 0, 1, 0)
    );
    let empty = db.seal_expiry(2, early)?;
    assert_eq!(
        empty,
        ExpiryScan {
            rows: 4,
            value_headers: 2,
            header_bytes: 14,
            expired: 0,
            expired_key_bytes: 0
        }
    );
    let unchanged = db.store.cost();
    assert_eq!(
        (
            unchanged.write,
            unchanged.read,
            unchanged.file_sync,
            unchanged.dir_sync
        ),
        (sealed.write, sealed.read, sealed.file_sync, sealed.dir_sync)
    );
    let first = db.store.fold()?;
    let middle = db.store.cost();
    assert_eq!(first.retained_deletes, 2);
    let second = db.store.fold()?;
    let end = db.store.cost();
    assert_eq!(second.retained_deletes, 0);
    eprintln!(
        "expiry_checkpoint rows={} ttl_header_bytes={} expired_key_bytes={} decision_bytes={} file_sync={} dir_sync={} empty_rows={} empty_header_bytes={} empty_disk_bytes=0 fold1=read:{},write:{},fdatasync:{},dir_fsync:{} fold2=read:{},write:{},fdatasync:{},dir_fsync:{}",
        scan.rows,
        scan.header_bytes,
        scan.expired_key_bytes,
        sealed.write - before.write,
        sealed.file_sync - before.file_sync,
        sealed.dir_sync - before.dir_sync,
        empty.rows,
        empty.header_bytes,
        middle.read - sealed.read,
        middle.write - sealed.write,
        middle.file_sync - sealed.file_sync,
        middle.dir_sync - sealed.dir_sync,
        end.read - middle.read,
        end.write - middle.write,
        end.file_sync - middle.file_sync,
        end.dir_sync - middle.dir_sync
    );
    drop(db);
    for _ in 0..2 {
        let mut reopened = Native::open(path, false, BinaryCodec)?;
        assert!(reopened.get_at(&key(1), early)?.is_none());
        assert!(reopened.get_at(&key(2), early)?.is_none());
        assert_eq!(
            reopened.get_at(&key(3), early)?.unwrap().0.as_ref(),
            b"cold"
        );
        assert_eq!(
            reopened.get_at(&key(4), early)?.unwrap().0.as_ref(),
            b"future"
        );
    }
    Ok(())
}

#[test]
fn oversized_expiry_decision_leaves_both_values_and_handle_intact() -> io::Result<()> {
    let tmp = TestDirectory::create()?;
    let path = tmp.0.as_path();
    let mut db = Native::open(path, true, BinaryCodec)?;
    let early = Duration::from_secs(3);
    let later = Duration::from_secs(4);
    let make_key = |tag| {
        let mut key = vec![0; super::format::MAX / 2];
        *key.last_mut().unwrap() = tag;
        key
    };
    let wire = envelope(b"live before expiry", Some(later));
    for tag in 0..2 {
        db.store
            .commit(tag, vec![(make_key(tag as u8), Some(wire.clone()))])?;
    }
    let before = db.store.cost();
    let err = db.seal_expiry(2, later).unwrap_err();
    assert_eq!(err.to_string(), "frame too large");
    let after = db.store.cost();
    assert_eq!(
        (before.read, before.write, before.file_sync, before.dir_sync),
        (after.read, after.write, after.file_sync, after.dir_sync)
    );
    assert!(!db.poisoned);
    assert_eq!(db.clock_floor, Duration::ZERO);
    for tag in 0..2 {
        let key = BinaryCodec.parse_key(&make_key(tag))?;
        assert_eq!(
            db.get_at(&key, early)?.unwrap().0.as_ref(),
            b"live before expiry"
        );
    }
    drop(db);
    let db = Native::open(path, false, BinaryCodec)?;
    for tag in 0..2 {
        assert_eq!(
            db.store.get(&make_key(tag))?.as_deref(),
            Some(wire.as_slice())
        );
    }
    Ok(())
}
