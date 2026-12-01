// Legal resource identity can be encoded more than once while only one object exists.
use nazo_state::DurableStore;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static LIVE: AtomicBool = AtomicBool::new(false);
static DECODES: AtomicUsize = AtomicUsize::new(0);
static OVERLAPS: AtomicUsize = AtomicUsize::new(0);
struct Unique;
impl Unique {
    fn acquire() -> Result<Self, &'static str> {
        LIVE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Self).map_err(|_| "duplicate simultaneously live owner")
    }
}
impl Drop for Unique {
    fn drop(&mut self) { assert!(LIVE.swap(false, Ordering::SeqCst)); }
}
impl Serialize for Unique {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_u8(42) }
}
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let id = u8::deserialize(d)?;
        if id != 42 { return Err(serde::de::Error::custom("invalid resource id")); }
        DECODES.fetch_add(1, Ordering::SeqCst);
        Self::acquire().map_err(|reason| {
            OVERLAPS.fetch_add(1, Ordering::SeqCst);
            serde::de::Error::custom(reason)
        })
    }
}
fn main() {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(1).unwrap());
    let mode = std::env::args().nth(2).unwrap();
    let store = DurableStore::<u8, Unique>::open(&dir).unwrap();
    assert!(store.insert(1, Unique::acquire().unwrap()).unwrap().is_none());
    if mode != "one_put" {
        assert!(store.set_expiration(&1, Some(Instant::now() + Duration::from_secs(86400))).unwrap());
    }
    if mode == "checkpoint" { store.checkpoint().unwrap(); }
    if mode == "delete_after_renewal" { drop(store.remove(1).unwrap()); }
    drop(store);
    assert!(!LIVE.load(Ordering::SeqCst));
    let wal = std::fs::read(dir.join("state.wal")).unwrap();
    let opened = DurableStore::<u8, Unique>::open(&dir);
    match mode.as_str() {
        "one_put" | "checkpoint" => {
            let reopened = opened.unwrap();
            assert!(reopened.read(&1, |v| v.is_some()).unwrap());
        }
        "two_puts" | "delete_after_renewal" => {
            let error = opened.err().expect("expected duplicate-construction error");
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert_eq!(OVERLAPS.load(Ordering::SeqCst), 1);
            println!("reopen_error_kind={:?} message={error}", error.kind());
        }
        _ => panic!("unsupported case"),
    }
    assert!(!LIVE.load(Ordering::SeqCst));
    assert_eq!(wal, std::fs::read(dir.join("state.wal")).unwrap());
    println!("mode={mode} WAL_bytes={} deserializations={} rejected_duplicate_owners={} live_after_close=false", wal.len(), DECODES.load(Ordering::SeqCst), OVERLAPS.load(Ordering::SeqCst));
}
