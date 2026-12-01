use nazo_state::DurableStore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Key(u8);
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool { self.0.eq_ignore_ascii_case(&other.0) }
}
impl Eq for Key {}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) { self.0.to_ascii_lowercase().hash(state); }
}

fn native_key(root: &Path) -> io::Result<()> {
    let all = root.join("all-puts");
    let winner = root.join("winner-only");
    for (dir, include_first, expected) in [(&all, true, b'A'), (&winner, false, b'a')] {
        let db = DurableStore::open(dir)?;
        if include_first { db.insert(Key(b'A'), 1u8)?; }
        db.insert(Key(b'a'), 2u8)?;
        drop(db);
        let db = DurableStore::<Key, u8>::open(dir)?;
        assert_eq!(db.resident_len()?, 1);
        assert_eq!(db.read(&Key(b'A'), |v| v.copied())?, Some(2));
        db.checkpoint()?;
        drop(db);
        let image = fs::read(dir.join("state.wal"))?;
        // Single Put, one-byte fields, no TTL. Outer magic + header = 28 bytes.
        assert_eq!(&image[28..], &[1, 0, expected, 2, 0]);
        println!("{:?}: live_keys=1 value=2 checkpoint_key={expected}", dir.file_name().unwrap());
    }
    Ok(())
}

fn schema_boundaries(root: &Path) -> io::Result<()> {
    let left = root.join("two-byte-key");
    let right = root.join("one-byte-key");
    let db = DurableStore::open(&left)?;
    db.insert([7u8, 1], 41u8)?;
    db.insert([7u8, 2], 42u8)?;
    drop(db);
    let db = DurableStore::open(&right)?;
    db.insert(7u8, [1u8, 41])?;
    db.insert(7u8, [2u8, 42])?;
    drop(db);
    let wal = fs::read(left.join("state.wal"))?;
    assert_eq!(wal, fs::read(right.join("state.wal"))?);
    // Each writer reopens with exactly its own original schema.
    let two = DurableStore::<[u8; 2], u8>::open(left)?;
    let one = DurableStore::<u8, [u8; 2]>::open(right)?;
    assert_eq!((two.resident_len()?, one.resident_len()?), (2, 1));
    assert_eq!(two.read(&[7, 1], |v| v.copied())?, Some(41));
    assert_eq!(two.read(&[7, 2], |v| v.copied())?, Some(42));
    assert_eq!(one.read(&7, |v| v.copied())?, Some([2, 42]));
    println!("two legal same-schema reopens, identical {} bytes, live_keys=2,1", wal.len());
    Ok(())
}
fn main() -> io::Result<()> {
    let path = std::env::args_os().nth(1).expect("new output directory");
    let root = Path::new(&path);
    fs::create_dir(root)?;
    native_key(root)?;
    schema_boundaries(root)
}
