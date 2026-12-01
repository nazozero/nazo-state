#![cfg(unix)]

use local_decision::{Changes, Disk, leaf_for};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const LEAVES: u32 = 2;
const SCHEMA: u64 = 17;
const EXPIRY: Option<(u64, u32)> = Some((4_100_000_000, 123_456_789));
const CUTS: [&str; 6] = ["create", "partial", "written", "data", "renamed", "sealed"];
const WORKER_PATH: &str = "NAZO_LOCAL_DECISION_CUT_PATH";
const WORKER_OPERATION: &str = "NAZO_LOCAL_DECISION_CUT_OPERATION";
const WORKER_CUT: &str = "NAZO_LOCAL_DECISION_CUT_POINT";

// fork/exec can briefly carry another thread's open file description (and
// therefore its flock) into the child. Serialize this binary's disk users so
// assertions after dropping a store do not race that transient duplicate.
static TEST_DISKS: Mutex<()> = Mutex::new(());

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let name = format!(
                "nazo-local-decision-cut-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("could not create test directory: {e}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Keys {
    hot: Vec<u8>,
    cold: Vec<u8>,
    deleted: Vec<u8>,
}

impl Keys {
    fn new() -> Self {
        fn at(prefix: &str, leaf: u32) -> Vec<u8> {
            (0..10_000)
                .map(|i| format!("{prefix}-{i}").into_bytes())
                .find(|k| leaf_for(k, LEAVES) == leaf)
                .expect("no matching key found")
        }
        Self {
            hot: at("hot", 2),
            cold: at("cold", 3),
            deleted: at("deleted", 2),
        }
    }

    fn new_transaction(&self) -> Changes {
        BTreeMap::from([
            (self.hot.clone(), (Some(vec![5; 251]), None)),
            (self.cold.clone(), (Some(vec![3; 53]), EXPIRY)),
        ])
    }

    fn seed(&self, path: &Path) -> io::Result<()> {
        let mut disk = Disk::create(path, LEAVES, SCHEMA)?;
        disk.commit(BTreeMap::from([
            (self.hot.clone(), (Some(vec![1]), None)),
            (self.cold.clone(), (Some(vec![1]), None)),
            (self.deleted.clone(), (Some(vec![9]), None)),
        ]))?;
        disk.commit(BTreeMap::from([
            (self.hot.clone(), (Some(vec![2]), None)),
            (self.cold.clone(), (Some(vec![2; 39]), EXPIRY)),
            (self.deleted.clone(), (None, None)),
        ]))?;
        // A leaf now owns hot@4. The root still owns cold@2 and its live tombstone.
        for value in [3, 4] {
            disk.commit(BTreeMap::from([(
                self.hot.clone(),
                (Some(vec![value]), None),
            )]))?;
        }
        Ok(())
    }

    fn assert_state(&self, disk: &Disk, new: bool) -> io::Result<()> {
        let hot = disk.get(&self.hot)?.expect("hot record");
        let cold = disk.get(&self.cold)?.expect("cold record");
        let deleted = disk.get(&self.deleted)?.expect("tombstone");
        let hot_value = if new { vec![5; 251] } else { vec![4] };
        let cold_value = if new { vec![3; 53] } else { vec![2; 39] };
        assert_eq!(hot.value, Some(hot_value));
        assert_eq!(cold.value, Some(cold_value));
        assert_eq!(hot.revision, if new { 5 } else { 4 });
        assert_eq!(cold.revision, if new { 3 } else { 2 });
        assert_eq!(hot.expiry, None);
        assert_eq!(cold.expiry, EXPIRY);
        assert_eq!(deleted.value, None);
        assert_eq!(deleted.revision, 2);
        Ok(())
    }
}

// The parent sends SIGKILL after reading this marker. The child's blocked stdin
// prevents any further protocol step. No injected panic or normal destructor runs.
#[test]
fn child_worker() -> io::Result<()> {
    let Some(path) = std::env::var_os(WORKER_PATH) else {
        return Ok(());
    };
    let cut = std::env::var(WORKER_CUT).expect("worker cut");
    let operation = std::env::var(WORKER_OPERATION).expect("worker operation");
    let mut disk = Disk::open(Path::new(&path), LEAVES, SCHEMA)?;
    let pause = |stage: &str| -> io::Result<()> {
        if stage == cut {
            let mut out = io::stdout().lock();
            writeln!(out, "CUT-READY/{stage}")?;
            out.flush()?;
            io::stdin().read_exact(&mut [0])?;
            return Err(io::Error::other("unexpected input after cut"));
        }
        Ok(())
    };
    match operation.as_str() {
        "commit" => disk.commit_with(Keys::new().new_transaction(), pause)?,
        "vacuum" => {
            disk.vacuum_with(1, pause)?;
        }
        _ => panic!("invalid crash operation {operation}"),
    }
    panic!("operation returned without reaching {cut}");
}

fn kill_at(path: &Path, operation: &str, cut: &str) -> io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "child_worker", "--nocapture"])
        .env(WORKER_PATH, path)
        .env(WORKER_OPERATION, operation)
        .env(WORKER_CUT, cut)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let marker = format!("CUT-READY/{cut}");
    let mut reader = BufReader::new(child.stdout.take().expect("child stdout"));
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            panic!(
                "{operation}/{cut} exited before marker with {}",
                child.wait()?
            );
        }
        if line.trim_end().ends_with(&marker) {
            break;
        }
    }
    child.kill()?;
    assert_eq!(child.wait()?.signal(), Some(9), "{operation}/{cut}");
    Ok(())
}

#[test]
fn sigkill_commit_and_gc_then_reopen_and_collect() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let keys = Keys::new();
    for operation in ["commit", "vacuum"] {
        for cut in CUTS {
            let dir = Scratch::new();
            let path = dir.0.join("database");
            keys.seed(&path)?;
            kill_at(&path, operation, cut)?;
            let new = operation == "commit" && matches!(cut, "renamed" | "sealed");
            for _ in 0..2 {
                let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
                // On the first reopen, immediately collect without retrying the
                // interrupted transaction and without running any application reads.
                for home in 1..2 * LEAVES {
                    disk.vacuum(home)?;
                }
                keys.assert_state(&disk, new)?;
            }
            let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
            disk.commit(BTreeMap::from([(
                keys.deleted.clone(),
                (Some(vec![7]), None),
            )]))?;
            drop(disk);
            let disk = Disk::open(&path, LEAVES, SCHEMA)?;
            let revived = disk.get(&keys.deleted)?.expect("reinserted record");
            assert_eq!(revived.revision, 3);
            assert_eq!(revived.value, Some(vec![7]));
        }
    }
    Ok(())
}

#[test]
fn valid_and_malformed_abandoned_stage_do_not_replay() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let dir = Scratch::new();
    let path = dir.0.join("database");
    let keys = Keys::new();
    keys.seed(&path)?;
    let old = fs::read(path.join("h-1"))?;
    let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
    disk.commit(keys.new_transaction())?;
    drop(disk);
    assert_ne!(fs::read(path.join("h-1"))?, old);
    for stage in [&old[..], &b"torn bytes"[..]] {
        fs::write(path.join("stage-1"), stage)?;
        let disk = Disk::open(&path, LEAVES, SCHEMA)?;
        keys.assert_state(&disk, true)?;
    }
    Ok(())
}

#[test]
fn corrupted_selected_extent_with_valid_old_stage_fails_and_preserves_bytes() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let keys = Keys::new();
    for damage in ["body-bit", "checksum-bit", "short-file"] {
        let dir = Scratch::new();
        let path = dir.0.join("database");
        keys.seed(&path)?;
        let head = path.join("h-1");
        let stage = path.join("stage-1");
        let old = fs::read(&head)?;
        let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
        disk.commit(keys.new_transaction())?;
        drop(disk);
        let mut bad = fs::read(&head)?;
        match damage {
            "body-bit" => {
                let i = bad.len() / 2;
                bad[i] ^= 1;
            }
            "checksum-bit" => *bad.last_mut().expect("nonempty encoding") ^= 1,
            _ => bad.truncate(bad.len() / 2),
        }
        fs::write(&stage, &old)?;
        fs::write(&head, &bad)?;
        let Err(error) = Disk::open(&path, LEAVES, SCHEMA) else {
            panic!("{damage}: selected damage was accepted");
        };
        assert!(matches!(
            error.kind(),
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
        ));
        assert_eq!(fs::read(head)?, bad);
        assert_eq!(fs::read(stage)?, old);
    }
    Ok(())
}

fn recovery_input(path: &Path) -> io::Result<BTreeMap<std::ffi::OsString, Vec<u8>>> {
    fs::read_dir(path)?
        .map(|entry| {
            let entry = entry?;
            Ok((entry.file_name(), fs::read(entry.path())?))
        })
        .collect()
}

#[test]
fn complete_rollback_is_indistinguishable_when_no_newer_witness_survives() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let dir = Scratch::new();
    let never = dir.0.join("never");
    let rolled = dir.0.join("rolled");
    let keys = Keys::new();
    keys.seed(&never)?;
    let before = recovery_input(&never)?;
    fs::create_dir(&rolled)?;
    for (name, bytes) in &before {
        fs::write(rolled.join(name), bytes)?;
    }
    let old = fs::read(rolled.join("h-1"))?;
    let mut disk = Disk::open(&rolled, LEAVES, SCHEMA)?;
    disk.commit(keys.new_transaction())?;
    drop(disk);
    let disk = Disk::open(&rolled, LEAVES, SCHEMA)?;
    keys.assert_state(&disk, true)?;
    drop(disk);
    // Fault model extension: restore a complete older *selected* inode's bytes
    // after ACK. The regular strong-sync contract disallows this rollback.
    fs::write(rolled.join("h-1"), old)?;
    assert_eq!(before, recovery_input(&rolled)?);
    for path in [never, rolled] {
        let disk = Disk::open(&path, LEAVES, SCHEMA)?;
        keys.assert_state(&disk, false)?;
    }
    Ok(())
}

#[test]
fn hook_eio_returns_uncertain_error_and_fences_the_handle() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let keys = Keys::new();
    for operation in ["commit", "vacuum"] {
        for cut in CUTS {
            let dir = Scratch::new();
            let path = dir.0.join("database");
            keys.seed(&path)?;
            let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
            let inject = |stage: &str| {
                if stage == cut {
                    Err(io::Error::from_raw_os_error(5))
                } else {
                    Ok(())
                }
            };
            let error = if operation == "commit" {
                disk.commit_with(keys.new_transaction(), inject)
                    .unwrap_err()
            } else {
                disk.vacuum_with(1, inject).unwrap_err()
            };
            assert_eq!(error.raw_os_error(), Some(5), "{operation}/{cut}");
            assert!(disk.get(&keys.cold).is_err());
            assert!(disk.commit(BTreeMap::new()).is_err());
            assert!(disk.vacuum(1).is_err());
            drop(disk);
            let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
            disk.vacuum(1)?;
            drop(disk);
            let disk = Disk::open(&path, LEAVES, SCHEMA)?;
            let new = operation == "commit" && matches!(cut, "renamed" | "sealed");
            keys.assert_state(&disk, new)?;
        }
    }
    Ok(())
}

#[test]
fn observing_live_media_damage_fences_reads_and_gc_on_disjoint_paths() -> io::Result<()> {
    let _guard = TEST_DISKS.lock().unwrap();
    let keys = Keys::new();
    for observer in ["get", "commit", "vacuum"] {
        let dir = Scratch::new();
        let path = dir.0.join("database");
        keys.seed(&path)?;
        let mut disk = Disk::open(&path, LEAVES, SCHEMA)?;
        // Extra fault model: a selected, already checked leaf changes underneath
        // the handle. The normal single-writer protocol never modifies it this way.
        let hot_leaf = path.join("h-2");
        let mut damaged = fs::read(&hot_leaf)?;
        *damaged.last_mut().expect("nonempty leaf encoding") ^= 1;
        fs::write(&hot_leaf, &damaged)?;
        // Cold uses [3,1], disjoint from the physically damaged home 2.
        assert!(disk.get(&keys.cold)?.is_some());
        let first = match observer {
            "get" => disk.get(&keys.hot).map(|_| ()),
            "commit" => disk.commit(BTreeMap::from([(keys.hot.clone(), (None, None))])),
            _ => disk.vacuum(2).map(|_| ()),
        };
        assert_eq!(first.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(disk.get(&keys.cold).is_err(), "{observer}");
        assert!(disk.vacuum(3).is_err(), "{observer}");
        assert!(disk.commit(BTreeMap::new()).is_err(), "{observer}");
        drop(disk);
        assert!(Disk::open(&path, LEAVES, SCHEMA).is_err());
        assert_eq!(fs::read(&hot_leaf)?, damaged);
    }
    Ok(())
}
