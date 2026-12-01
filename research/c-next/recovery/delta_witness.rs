use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    time::{Duration, Instant},
};

static DENY: AtomicBool = AtomicBool::new(false);
static DECODE: AtomicUsize = AtomicUsize::new(0);
struct Value(u8, usize);
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if DENY.load(SeqCst) {
            return Err(serde::ser::Error::custom(
                "serialization forbidden by value",
            ));
        }
        s.serialize_u8(self.0)
    }
}
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self(u8::deserialize(d)?, DECODE.fetch_add(1, SeqCst) + 1))
    }
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let root = PathBuf::from(&a[1]);
    let mode = &a[2];
    let db = DurableStore::<u8, Value>::open(&root).unwrap();
    let initial = if mode == "late" {
        Some(Instant::now() + Duration::from_secs(2))
    } else {
        None
    };
    db.transaction([1, 2], |_| {
        (
            [
                Change::Put {
                    value: Value(9, 0),
                    expires_at: initial,
                },
                Change::set(Value(11, 0)),
            ],
            (),
        )
    })
    .unwrap();
    if mode == "checkpoint" {
        db.checkpoint().unwrap();
    }
    if mode == "reject" {
        DENY.store(true, SeqCst);
    }
    let before = std::fs::read(root.join("state.wal")).unwrap();
    let ack = db.set_expiration_releasing_owner(&1, None).is_ok();
    let same_wal = before == std::fs::read(root.join("state.wal")).unwrap();
    DENY.store(false, SeqCst);
    if mode == "delete" {
        drop(db.remove(1).unwrap());
        db.insert(3, Value(9, 0)).unwrap();
    }
    drop(db);
    if let Some(t) = initial {
        std::thread::sleep(t.saturating_duration_since(Instant::now()) + Duration::from_millis(10));
    }
    let db = DurableStore::<u8, Value>::open(&root);
    let ok = db.is_ok();
    let error = db.as_ref().err().map(|e| e.kind());
    let cells = db
        .as_ref()
        .ok()
        .map(|s| [1, 2, 3].map(|k| s.read(&k, |v| v.map(|x| (x.0, x.1))).unwrap()));
    println!(
        "mode={mode} renewal_ack={ack} unchanged_wal={same_wal} open={ok} error={error:?} cells={cells:?} decodes={}",
        DECODE.load(SeqCst)
    );
}
