#![cfg(all(feature = "sharded-bytes", target_os = "linux"))]

use nazo_state::sharded_bytes;
use std::{fs, io, path::PathBuf};

struct Directory(PathBuf);

impl Directory {
    fn new(case: &str) -> io::Result<Self> {
        let path =
            std::env::temp_dir().join(format!("nazo-byte-product-{}-{case}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn default_byte_opener_recovers_eight_shards_and_a_separate_saved_cut() -> io::Result<()> {
    let parent = Directory::new("cut")?;
    let live = parent.0.join("live");
    let archive = parent.0.join("archive");
    let db = sharded_bytes::open(&live)?;
    let key = [0, 255, 0];
    db.try_put(key.into(), vec![]).unwrap();
    let cut = db.save_checkpoint(&archive)?;
    assert_eq!(cut.len(), 8);
    assert_eq!(cut.iter().sum::<u64>(), 1);
    db.try_delete(key.into()).unwrap();
    db.close()?;
    assert!(live.join("state.wal").is_dir());
    for id in 0..8 {
        let shard = live.join(format!("shard_{id}"));
        assert!(shard.join("snapshot.bin").is_file());
        assert!(shard.join("wal_0.log").is_file());
    }
    let db = sharded_bytes::open(&live)?;
    db.read(&key, |value| assert!(value.is_none()));
    db.close()?;
    let restored = sharded_bytes::Engine::restore_checkpoint(
        &archive,
        parent.0.join("restored"),
        Default::default(),
    )?;
    restored.read(&key, |value| assert_eq!(value, Some([].as_slice())));
    restored.close()
}

#[cfg(feature = "persistence")]
#[test]
fn typed_and_sharded_openers_reject_each_others_directories() -> io::Result<()> {
    use nazo_state::{DurableStore, WriteStore};
    let parent = Directory::new("formats")?;
    let old = parent.0.join("typed");
    let new = parent.0.join("bytes");
    let typed = DurableStore::<u64, u64>::open(&old)?;
    typed.insert(3, 19)?;
    drop(typed);
    let wal = fs::read(old.join("state.wal"))?;
    assert!(sharded_bytes::open(&old).is_err());
    assert_eq!(fs::read(old.join("state.wal"))?, wal);
    let typed = WriteStore::<u64, u64>::open(&old)?;
    assert_eq!(typed.read(&3, |v| v.copied())?, Some(19));
    drop(typed);
    let db = sharded_bytes::open(&new)?;
    db.try_put(vec![3], vec![19]).unwrap();
    db.close()?;
    assert!(DurableStore::<u64, u64>::open(&new).is_err());
    assert!(WriteStore::<u64, u64>::open(&new).is_err());
    let db = sharded_bytes::open(&new)?;
    db.read(&[3], |v| assert_eq!(v, Some([19].as_slice())));
    db.close()
}
