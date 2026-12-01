use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::cell::Cell;
use std::fs;
use std::io;
use std::path::Path;

thread_local! { static RESTORED: Cell<bool> = const { Cell::new(false) }; }

// No Clone. The registration belongs to a reconstructed native object. A
// reference checkpoint between the old and new owners can reconstruct either.
struct Lease { acquired_on_open: bool }
impl Lease { fn supplied() -> Self { Self { acquired_on_open: false } } }
impl Serialize for Lease {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        1u8.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Lease {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if u8::deserialize(deserializer)? != 1 { return Err(D::Error::custom("unknown resource")); }
        if RESTORED.with(|held| held.replace(true)) { return Err(D::Error::custom("resource is still in use")); }
        Ok(Self { acquired_on_open: true })
    }
}
impl Drop for Lease {
    fn drop(&mut self) { if self.acquired_on_open { RESTORED.set(false); } }
}
type Db = DurableStore<u8, Lease>;
fn check(dir: &Path) -> io::Result<()> {
    let db = Db::open(dir)?;
    assert!(db.read(&1, |v| v.is_none())?);
    assert!(db.read(&2, |v| v.is_some())?);
    drop(db);
    assert!(!RESTORED.get());
    Ok(())
}

fn main() -> io::Result<()> {
    let path = std::env::args_os().nth(1).expect("new output directory");
    let root = Path::new(&path);
    fs::create_dir(root)?;
    for cut in 0..=3 {
        let dir = root.join(format!("cut-{cut}"));
        let db = Db::open(&dir)?;
        for step in 0..=3 {
            if step == cut { db.checkpoint()?; }
            match step {
                0 => { db.insert(1, Lease::supplied())?; }
                1 => { db.remove(1)?; }
                2 => { db.insert(2, Lease::supplied())?; }
                _ => (),
            }
        }
        drop(db);
        check(&dir)?;
    }
    // Model only the proposed partial-cut output using the production writer:
    // A sampled before its Delete; B sampled after its Put; no Put duplicated.
    let mixed = root.join("mixed");
    let db = Db::open(&mixed)?;
    db.transaction([1, 2], |_| ([Change::set(Lease::supplied()), Change::set(Lease::supplied())], ()))?;
    db.remove(1)?;
    drop(db);
    let bytes = fs::read(mixed.join("state.wal"))?;
    for _ in 0..2 {
        let error = Db::open(&mixed).err().expect("mixed image must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!RESTORED.get());
        assert_eq!(bytes, fs::read(mixed.join("state.wal"))?);
    }
    println!("4/4 coherent checkpoint cuts opened: A absent, B present, resource released");
    println!("2/2 mixed opens rejected: each Put appears once, partial vector released its resource, WAL preserved");
    Ok(())
}
