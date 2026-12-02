#![cfg(all(unix, feature = "command-aof"))]

use nazo_state::DurableStore;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "nazo-indexed-aof-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, SeqCst)
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Lease;
static CLAIMED: AtomicBool = AtomicBool::new(false);
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

impl Lease {
    fn claim() -> Result<Self, &'static str> {
        if CLAIMED.swap(true, SeqCst) {
            Err("exclusive resource already held")
        } else {
            Ok(Self)
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        assert!(CLAIMED.swap(false, SeqCst));
    }
}
impl Serialize for Lease {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(17)
    }
}
impl<'de> Deserialize<'de> for Lease {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if u8::deserialize(d)? != 17 {
            return Err(D::Error::custom("wrong lease id"));
        }
        ATTEMPTS.fetch_add(1, SeqCst);
        Self::claim().map_err(D::Error::custom)
    }
}

type LeaseStore = DurableStore<String, Lease>;
fn lease_case(open: impl Fn(&Path) -> io::Result<LeaseStore>) -> io::Result<usize> {
    let dir = Directory::new();
    let db = open(&dir.0)?;
    let expires = Instant::now() + Duration::from_millis(175);
    db.insert_until("expired".into(), Lease::claim().unwrap(), expires)?;
    std::thread::sleep(
        expires.saturating_duration_since(Instant::now()) + Duration::from_millis(5),
    );
    assert_eq!(db.sweep(32)?.removed, 1);
    db.insert("retained".into(), Lease::claim().unwrap())?;
    drop(db);
    ATTEMPTS.store(0, SeqCst);
    let db = open(&dir.0)?;
    assert!(!db.read("expired", |value| value.is_some())?);
    assert!(db.read("retained", |value| value.is_some())?);
    Ok(ATTEMPTS.load(SeqCst))
}

#[test]
fn dead_value_does_not_claim_the_live_value_resource_on_reopen() {
    assert_eq!(
        lease_case(|path| LeaseStore::open_with_shards(path, 32)).unwrap(),
        2
    );
    let result = lease_case(|path| LeaseStore::open_aof_with_shards(path, 32));
    assert_eq!(result.unwrap(), 1);

    for indexed in [false, true] {
        let dir = Directory::new();
        let open = || {
            if indexed {
                LeaseStore::open_aof_with_shards(&dir.0, 32)
            } else {
                LeaseStore::open_with_shards(&dir.0, 32)
            }
        };
        let db = open().unwrap();
        db.insert("renew".into(), Lease::claim().unwrap()).unwrap();
        assert!(
            db.set_expiration("renew", Some(Instant::now() + Duration::from_secs(30)))
                .unwrap()
        );
        assert!(db.set_expiration("renew", None).unwrap());
        drop(db);
        ATTEMPTS.store(0, SeqCst);
        let reopened = open();
        if indexed {
            let db = reopened.unwrap();
            assert!(db.read("renew", |v| v.is_some()).unwrap());
            assert_eq!(ATTEMPTS.load(SeqCst), 1);
        } else {
            assert_eq!(reopened.err().unwrap().kind(), io::ErrorKind::InvalidData);
            assert_eq!(ATTEMPTS.load(SeqCst), 2);
        }
    }
}

#[derive(Serialize)]
struct Ordered(u8);
static DECODE_ORDER: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(d)?;
        DECODE_ORDER.lock().unwrap().push(value);
        Ok(Self(value))
    }
}

#[test]
fn only_final_values_decode_in_their_record_order() {
    type Db = DurableStore<String, Ordered>;
    let dir = Directory::new();
    let db = Db::open_aof_with_shards(&dir.0, 16).unwrap();
    db.insert("a".into(), Ordered(1)).unwrap();
    db.insert("b".into(), Ordered(2)).unwrap();
    db.insert("a".into(), Ordered(3)).unwrap();
    drop(db);
    let db = Db::open_aof_with_shards(&dir.0, 16).unwrap();
    assert_eq!(*DECODE_ORDER.lock().unwrap(), [2, 3]);
    assert_eq!(db.read("a", |v| v.unwrap().0).unwrap(), 3);
}

#[test]
fn integer_updates_use_scalar_after_images_and_overflow_writes_nothing() {
    use nazo_state::Change;
    type Db = DurableStore<[u8; 16], i64>;
    for indexed in [false, true] {
        let dir = Directory::new();
        let open = || {
            if indexed {
                Db::open_aof_with_shards(&dir.0, 16)
            } else {
                Db::open_with_shards(&dir.0, 16)
            }
        };
        let db = open().unwrap();
        let key = [31; 16];
        db.insert(key, 0).unwrap();
        let log = dir.0.join("state.wal");
        let size = || fs::metadata(&log).unwrap().len();
        let old = size();
        for result in [1, 64, 16384, i64::MAX] {
            db.update(key, |entry| {
                let old = *entry.as_ref().unwrap().value;
                assert!(old < result);
                (Change::set(result), ())
            })
            .unwrap();
        }
        let written = size();
        let result = db
            .update(key, |entry| {
                let next = entry.as_ref().unwrap().value.checked_add(1);
                match next {
                    Some(value) => (Change::set(value), next),
                    None => (Change::Keep, None),
                }
            })
            .unwrap();
        assert_eq!(result, None);
        assert_eq!(size(), written);
        println!(
            "indexed={indexed} four_integer_update_frame_bytes={}",
            written - old
        );
        drop(db);
        assert_eq!(
            open().unwrap().read(&key, |v| v.copied()).unwrap(),
            Some(i64::MAX)
        );
    }
}

#[test]
fn indexed_history_skips_dead_value_decoding_but_checks_its_frame() {
    type Db = DurableStore<String, Vec<u8>>;
    let dir = Directory::new();
    let db = Db::open_aof_with_shards(&dir.0, 16).unwrap();
    let obsolete: Vec<_> = (0..512u16)
        .flat_map(|x| x.wrapping_mul(571).to_le_bytes())
        .collect();
    db.insert("x".into(), obsolete.clone()).unwrap();
    db.insert("x".into(), vec![99; 320]).unwrap();
    drop(db);
    let log = dir.0.join("state.wal");
    let mut damaged = fs::read(&log).unwrap();
    let at = damaged
        .windows(obsolete.len())
        .position(|w| w == obsolete)
        .unwrap();
    damaged[at + 30] ^= 1;
    damaged.extend_from_slice(b"torn");
    fs::write(&log, &damaged).unwrap();
    let result = Db::open_aof_with_shards(&dir.0, 16);
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(log).unwrap(), damaged);
}

#[test]
fn aof_refuses_a_legacy_header_and_an_out_of_frame_extent() {
    type Db = DurableStore<String, Vec<u8>>;
    let dir = Directory::new();
    let log = dir.0.join("state.wal");
    fs::write(&log, b"NZAOF001").unwrap();
    let result = Db::open_aof_with_shards(&dir.0, 16);
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(&log).unwrap(), b"NZAOF001");

    // Put tag, String key "x", no deadline, an extent claiming seven
    // bytes when the containing transaction has only one remaining.
    let mut payload = vec![0, 1, b'x', 0];
    payload.extend_from_slice(&7u64.to_le_bytes());
    payload.push(5);
    let size = payload.len() as u64;
    let mut complete = b"NZAOF002".to_vec();
    complete.extend_from_slice(&size.to_le_bytes());
    complete.extend_from_slice(&(!size).to_le_bytes());
    complete.extend_from_slice(&crc32fast::hash(&payload).to_le_bytes());
    complete.extend_from_slice(&payload);
    complete.extend_from_slice(b"torn");
    fs::write(&log, &complete).unwrap();
    let result = Db::open_aof_with_shards(&dir.0, 16);
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(log).unwrap(), complete);
}
