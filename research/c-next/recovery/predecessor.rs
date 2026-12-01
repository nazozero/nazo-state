use nazo_state::DurableStore;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

// A rotation can register its successor only while the previous owner is live.
static DECODES: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
struct Registration;
impl Drop for Registration {
    fn drop(&mut self) {
        assert!(LIVE.fetch_sub(1, SeqCst) > 0);
    }
}
impl Serialize for Registration {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(23)
    }
}
impl<'de> Deserialize<'de> for Registration {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if u8::deserialize(d)? != 23 {
            return Err(serde::de::Error::custom("bad registration id"));
        }
        let n = DECODES.fetch_add(1, SeqCst);
        if n > 0 && LIVE.load(SeqCst) == 0 {
            return Err(serde::de::Error::custom("missing predecessor"));
        }
        LIVE.fetch_add(1, SeqCst);
        Ok(Self)
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let db = DurableStore::<u8, Registration>::open(&args[1]).unwrap();
    LIVE.fetch_add(1, SeqCst);
    db.insert(1, Registration).unwrap();
    db.set_expiration(&1, Some(Instant::now() + Duration::from_secs(86400)))
        .unwrap();
    drop(db);
    let opened = DurableStore::<u8, Registration>::open(&args[1]);
    let ok = opened.is_ok();
    let outcome = opened.err().map(|e| e.to_string());
    println!(
        "ok={ok} error={outcome:?} decodes={} live_after_close={}",
        DECODES.load(SeqCst),
        LIVE.load(SeqCst)
    );
    assert_eq!(LIVE.load(SeqCst), 0);
}
