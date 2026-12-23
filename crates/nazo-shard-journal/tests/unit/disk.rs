use super::*;
use std::collections::BTreeMap;
#[cfg(unix)]
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::time::{Duration, Instant};

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "nazo-shard-disk-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

type Map = BTreeMap<Vec<u8>, Vec<u8>>;
fn open(path: &Path) -> (Disk, Map) {
    let mut map = Map::new();
    let disk = Disk::open(path, 0, 1, true, |_, k, v| {
        if let Some(v) = v {
            map.insert(k.to_vec(), v.to_vec());
        } else {
            map.remove(k);
        }
    })
    .unwrap();
    (disk, map)
}

#[test]
fn castagnoli_matches_reference_for_unaligned_and_split_input() {
    assert_eq!(!crc(!0, b"123456789"), 0xe306_9283);
    let bytes: Vec<_> = (0..4097).map(|i| ((i * 41 + i / 7) % 256) as u8).collect();
    for off in 0..8 {
        for n in [0, 1, 7, 8, 9, 31, 32, 63, 64, 65, 1023, 4089] {
            let input = &bytes[off..off + n];
            let mut reference = !0u32;
            for &byte in input {
                reference ^= byte as u32;
                for _ in 0..8 {
                    reference = (reference >> 1) ^ (0x82f6_3b78 & 0u32.wrapping_sub(reference & 1));
                }
            }
            assert_eq!(portable_crc(!0, input), reference);
            assert_eq!(crc(crc(!0, &input[..n / 2]), &input[n / 2..]), reference);
        }
    }
}

#[test]
fn every_partial_tail_and_interior_bad_crc_repair_the_prefix() {
    let d = Dir::new();
    let (mut disk, _) = open(&d.0);
    disk.append(1, b"k", Some(b"old")).unwrap();
    disk.flush(false).unwrap();
    let first = HEADER + disk.wal_bytes() as usize;
    disk.append(2, b"k", Some(b"new")).unwrap();
    disk.append(3, b"k", None).unwrap();
    disk.flush(true).unwrap();
    drop(disk);
    let wal = d.0.join("wal_0.log");
    let complete = fs::read(&wal).unwrap();
    for cut in first + 1..first + (WAL_FIELDS + 1 + 3 + 4) {
        fs::write(&wal, &complete[..cut]).unwrap();
        let (disk, map) = open(&d.0);
        assert_eq!(disk.repaired_bytes(), (cut - first) as u64);
        assert_eq!(disk.last_seq(), 1);
        assert_eq!(map[b"k".as_slice()], b"old");
        assert_eq!(fs::metadata(&wal).unwrap().len(), first as u64);
    }
    let mut broken = complete.clone();
    broken[first + WAL_FIELDS + 1] ^= 0x44;
    fs::write(&wal, broken).unwrap();
    let (mut disk, map) = open(&d.0);
    assert_eq!(disk.repaired_bytes(), (complete.len() - first) as u64);
    assert_eq!(map[b"k".as_slice()], b"old");
    disk.append(2, b"k", None).unwrap();
    disk.append(3, b"", Some(b"")).unwrap();
    disk.flush(false).unwrap();
    drop(disk);
    let (disk, map) = open(&d.0);
    assert_eq!(disk.repaired_bytes(), 0);
    assert_eq!(disk.last_seq(), 3);
    assert_eq!(map.len(), 1);
    assert_eq!(map[b"".as_slice()], Vec::<u8>::new());
}

#[test]
fn checkpoint_can_subsume_queued_tail_and_retires_all_old_generations() {
    let d = Dir::new();
    let (mut disk, _) = open(&d.0);
    disk.append(1, b"gone", Some(b"v")).unwrap();
    for cut in [3, 3, 4, 5, 6, 7] {
        disk.checkpoint(cut, cut % 2 == 0, |emit| emit(b"new", &cut.to_le_bytes()))
            .unwrap();
        assert_eq!(disk.last_seq(), cut);
        assert_eq!(disk.wal_bytes(), 0);
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 3);
    }
    assert!(disk.append(7, b"", None).is_err());
    disk.append(8, b"z", Some(b"after")).unwrap();
    disk.flush(true).unwrap();
    drop(disk);
    let (disk, map) = open(&d.0);
    assert_eq!(disk.last_seq(), 8);
    assert_eq!(map.len(), 2);
    assert_eq!(map[b"new".as_slice()], 7u64.to_le_bytes());
}

#[cfg(target_os = "linux")]
#[test]
fn pinned_checkpoint_ignores_later_appends_and_multiple_slot_reuses() {
    use std::os::unix::fs::MetadataExt;
    let source = Dir::new();
    let target = Dir::new();
    let (mut disk, _) = open(&source.0);
    disk.checkpoint(1, false, |emit| emit(b"k", b"base"))
        .unwrap();
    disk.append(2, b"k", Some(b"captured")).unwrap();
    disk.flush(false).unwrap();
    let (seq, pinned) = disk.pin_checkpoint().unwrap();
    let inode = pinned.wal.metadata().unwrap().ino();
    disk.append(3, b"k", Some(b"later")).unwrap();
    disk.flush(false).unwrap();
    assert!(pinned.wal.metadata().unwrap().len() > pinned.wal_len);
    for cut in 4..=7 {
        disk.checkpoint(cut, false, |emit| emit(b"k", b"rotated"))
            .unwrap();
    }
    assert_ne!(
        fs::metadata(source.0.join("wal_1.log")).unwrap().ino(),
        inode
    );
    assert_eq!(pinned.wal.metadata().unwrap().nlink(), 0);
    assert_eq!(pinned.snapshot.metadata().unwrap().nlink(), 0);
    pinned.publishable_copy(&target.0, seq).unwrap();
    let (restored, map) = open(&target.0);
    assert_eq!(restored.last_seq(), 2);
    assert_eq!(restored.repaired_bytes(), 0);
    assert_eq!(map[b"k".as_slice()], b"captured");
}

#[test]
fn interrupted_stream_keeps_selected_snapshot_and_wal() {
    let d = Dir::new();
    let (mut disk, _) = open(&d.0);
    disk.append(1, b"A", Some(b"old")).unwrap();
    assert!(
        disk.checkpoint(2, false, |emit| {
            emit(b"A", b"new")?;
            Err(io::Error::other("snapshot source interrupted"))
        })
        .is_err()
    );
    assert!(disk.append(2, b"B", Some(b"new")).is_err());
    drop(disk);
    let (disk, map) = open(&d.0);
    assert_eq!(disk.last_seq(), 1);
    assert_eq!(&map[b"A".as_slice()], b"old");
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 3);
}

#[test]
fn corrupt_selected_snapshot_manifest_or_wal_header_fail_without_repair() {
    for (name, footer) in [(SNAPSHOT, false), (SNAPSHOT, true), ("wal_1.log", false)] {
        let d = Dir::new();
        let (mut disk, _) = open(&d.0);
        disk.checkpoint(1, false, |emit| emit(b"", b"v")).unwrap();
        drop(disk);
        let path = d.0.join(name);
        let mut bytes = fs::read(&path).unwrap();
        let pos = if footer { bytes.len() - 1 } else { 0 };
        bytes[pos] ^= 8;
        fs::write(&path, &bytes).unwrap();
        assert!(Disk::open(&d.0, 0, 1, true, |_, _, _| {}).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn changing_mode_count_or_id_cannot_silently_reinitialize() {
    let d = Dir::new();
    let mut disk = Disk::open(&d.0, 0, 2, false, |_, _, _| {}).unwrap();
    assert!(Disk::open(&d.0, 0, 2, false, |_, _, _| {}).is_err());
    disk.checkpoint(8, true, |emit| emit(b"k", b"v")).unwrap();
    assert!(!d.0.join("wal_1.log").exists());
    let path = d.0.join(SNAPSHOT);
    let bytes = fs::read(&path).unwrap();
    drop(disk);
    for (id, n, wal) in [(0, 2, true), (1, 2, false), (0, 3, false)] {
        assert!(Disk::open(&d.0, id, n, wal, |_, _, _| {}).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    fs::remove_file(path).unwrap();
    assert!(Disk::open(&d.0, 0, 2, false, |_, _, _| {}).is_err());
}

#[test]
#[ignore = "entry point for parent-controlled process kill"]
fn child_checkpoint_publication() {
    let path = PathBuf::from(std::env::var_os("NAZO_SHARD_DISK_TEST_PATH").unwrap());
    let (mut disk, _) = open(&path);
    let sync_generation = std::env::var("NAZO_SHARD_DISK_TEST_SYNC").unwrap() == "true";
    disk.checkpoint(4, sync_generation, |emit| {
        emit(b"a", b"4")?;
        emit(b"b", b"4")
    })
    .unwrap();
}

#[cfg(unix)]
#[test]
fn process_kill_on_both_sides_of_shard_manifest_rename() {
    for sync_generation in [false, true] {
        for (stage, want, seq) in [("before-rename", b"2", 2), ("after-rename", b"4", 4)] {
            let parent = Dir::new();
            let d = parent.0.join("shard");
            let ready = parent.0.join("ready");
            let (mut disk, _) = open(&d);
            disk.append(1, b"a", Some(b"2")).unwrap();
            disk.append(2, b"b", Some(b"2")).unwrap();
            disk.flush(false).unwrap();
            drop(disk);
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "child_checkpoint_publication"])
                .env("NAZO_SHARD_DISK_TEST_STAGE", stage)
                .env("NAZO_SHARD_DISK_TEST_SYNC", sync_generation.to_string())
                .env("NAZO_SHARD_DISK_TEST_READY", &ready)
                .env("NAZO_SHARD_DISK_TEST_PATH", &d)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let stop = Instant::now() + Duration::from_secs(10);
            while !ready.exists() && Instant::now() < stop {
                if let Some(status) = child.try_wait().unwrap() {
                    panic!("child exited with {status}");
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(ready.exists());
            let (disk, map) = open(&d);
            assert_eq!(disk.last_seq(), seq);
            assert_eq!(map[b"a".as_slice()], want);
            assert_eq!(map[b"b".as_slice()], want);
            assert_eq!(fs::read_dir(&d).unwrap().count(), 3);
        }
    }
}
