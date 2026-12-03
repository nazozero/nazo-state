#![cfg(target_os = "linux")]

use nazo_shard_persistence::{CheckpointMode, Config, Engine};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "nazo-seal-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn config() -> Config {
    Config {
        shards: 1,
        ..Config::default()
    }
}
fn open(path: &Path) -> Engine {
    Engine::open_sealed(path, config()).unwrap()
}

#[test]
fn both_arms_reject_same_size_divergent_wal_after_restore_fork() {
    for mode in [CheckpointMode::FullCopy, CheckpointMode::ReuseSnapshot] {
        let d = Dir::new();
        let live = d.0.join("source");
        let archive = d.0.join("archive");
        let donor = d.0.join("branch");
        let source = open(&live);
        source.try_put(b"k".to_vec(), vec![0]).unwrap();
        source.save_checkpoint_with(&archive, mode).unwrap();
        let restored = Engine::restore_checkpoint(&archive, &donor, config()).unwrap();
        source.try_put(b"k".to_vec(), vec![1]).unwrap();
        restored.try_put(b"k".to_vec(), vec![2]).unwrap();
        source.flush_shard(0).unwrap();
        restored.close().unwrap();
        let name = "shard-0/wal.0";
        let wrong = fs::read(donor.join(name)).unwrap();
        assert_eq!(
            wrong.len() as u64,
            fs::metadata(live.join(name)).unwrap().len()
        );
        fs::write(live.join(name), &wrong).unwrap();
        assert_eq!(
            source
                .save_checkpoint_with(&archive, mode)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        source.close().unwrap();
        assert!(
            matches!(Engine::open_sealed(&live,config()), Err(e) if e.kind()==ErrorKind::InvalidData)
        );
        assert_eq!(wrong, fs::read(live.join(name)).unwrap());
        let still_old = Engine::restore_checkpoint(&archive, d.0.join("again"), config()).unwrap();
        still_old.read(b"k", |v| assert_eq!(v, Some(&[0u8][..])));
    }
}

#[test]
fn selected_archive_snapshot_has_one_or_two_inodes_according_to_policy() {
    for (mode, linked) in [
        (CheckpointMode::FullCopy, false),
        (CheckpointMode::ReuseSnapshot, true),
    ] {
        let d = Dir::new();
        let source = open(&d.0.join("live"));
        let archive = d.0.join("archive");
        source.try_put(b"k".to_vec(), vec![0]).unwrap();
        source.save_checkpoint_with(&archive, mode).unwrap();
        source.try_put(b"k".to_vec(), vec![2]).unwrap();
        source.save_checkpoint_with(&archive, mode).unwrap();
        let a = archive.join("image.1/shard-0/snapshot.0");
        let b = archive.join("image.0/shard-0/snapshot.0");
        assert_eq!(
            fs::metadata(a).unwrap().ino() == fs::metadata(&b).unwrap().ino(),
            linked
        );
        let prior_root = fs::read(archive.join("epoch.root")).unwrap();
        let mut bytes = fs::read(&b).unwrap();
        bytes[0] ^= 1;
        fs::write(b, bytes).unwrap();
        assert_eq!(
            source
                .save_checkpoint_with(&archive, mode)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(prior_root, fs::read(archive.join("epoch.root")).unwrap());
    }
}

#[test]
fn sealed_reopen_discards_only_bytes_beyond_the_installed_witness() {
    let d = Dir::new();
    let l = d.0.join("live");
    let source = open(&l);
    source.try_put(b"k".to_vec(), vec![1]).unwrap();
    source.flush_shard(0).unwrap();
    let path = l.join("state.wal/layout-v1-1-sealed/seal-0.0");
    let cut1 = fs::read(&path).unwrap();
    source.try_put(b"k".to_vec(), vec![2]).unwrap();
    source.flush_shard(0).unwrap();
    let cut2 = fs::read(&path).unwrap();
    source.close().unwrap();
    // Reproduce the on-disk state between flushing batch 2 and its selector rename.
    fs::write(&path, cut1).unwrap();
    let old = open(&l);
    assert_eq!(old.stats(0).sequence, 1);
    assert!(old.stats(0).repaired_bytes > 0);
    old.read(b"k", |v| assert_eq!(v, Some(&[1u8][..])));
    old.close().unwrap();
    // Missing bytes *inside* the witnessed prefix cannot be trimmed/accepted.
    fs::write(&path, cut2).unwrap();
    assert!(matches!(Engine::open_sealed(&l,config()),Err(e) if e.kind()==ErrorKind::InvalidData));
}

#[test]
fn established_sealed_shard_cannot_reinitialize_and_legacy_cannot_be_blessed() {
    let d = Dir::new();
    let sealed = d.0.join("sealed");
    let s = open(&sealed);
    s.try_put(b"k".to_vec(), vec![9]).unwrap();
    s.close().unwrap();
    let shard = sealed.join("shard-0");
    fs::remove_dir_all(&shard).unwrap();
    fs::create_dir(shard).unwrap();
    assert!(
        matches!(Engine::open_sealed(&sealed,config()),Err(e) if e.kind()==ErrorKind::InvalidData)
    );
    let old = d.0.join("old");
    let db = Engine::open(&old, config()).unwrap();
    db.try_put(b"k".to_vec(), vec![1]).unwrap();
    db.close().unwrap();
    assert!(Engine::open_sealed(&old, config()).is_err());
    assert!(Engine::open(&sealed, config()).is_err());
}
