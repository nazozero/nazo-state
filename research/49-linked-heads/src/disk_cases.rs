use super::disk::Disk;
use super::format::{Bucket, Cell, encode};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

const SCHEMA: u64 = 49;
const N: u32 = 4;
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "linked-heads-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let (disk, mut rows) = Disk::create(&path, N, SCHEMA).unwrap();
        for b in &mut rows[..3] {
            b.generation = 1;
            b.entries.insert(
                vec![b.id as u8],
                Cell {
                    value: vec![11],
                    expiry: None,
                },
            );
        }
        disk.publish(&rows[..3]).unwrap();
        drop(disk);
        Self(path)
    }
    fn open(&self) -> (Disk, Vec<Bucket>) {
        Disk::open(&self.0, N, SCHEMA).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn next(rows: &mut [Bucket]) {
    for b in &mut rows[..3] {
        b.generation += 1;
        if b.id == 1 {
            b.entries.clear();
        } else {
            b.entries.get_mut(&vec![b.id as u8]).unwrap().value = vec![22];
        }
    }
}
fn assert_three(rows: &[Bucket], new: bool) {
    for b in &rows[..3] {
        assert_eq!(b.generation, if new { 2 } else { 1 });
        if new && b.id == 1 {
            assert!(b.entries.is_empty());
        } else {
            assert_eq!(
                b.entries[&vec![b.id as u8]].value,
                vec![if new { 22 } else { 11 }]
            );
        }
    }
    assert!(rows[3].entries.is_empty());
}
fn kill_at(stage: &str, id: u32, wanted: &str) -> io::Result<()> {
    if format!("{stage}-{id}") == wanted {
        // Terminate the actual worker without drops, clean exit or Rust unwinding.
        unsafe {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
        panic!("SIGKILL did not terminate worker");
    }
    Ok(())
}
#[test]
#[ignore]
fn process_worker() {
    let dir = std::env::var_os("LINKED_HEADS_DIR").unwrap();
    let cut = std::env::var("LINKED_HEADS_CUT").unwrap();
    let mode = std::env::var("LINKED_HEADS_MODE").unwrap();
    if mode == "create" {
        Disk::create_with(Path::new(&dir), N, SCHEMA, |s| kill_at(s, 0, &cut)).unwrap();
    } else if mode == "repair" {
        Disk::open_with(Path::new(&dir), N, SCHEMA, |s, i| kill_at(s, i, &cut)).unwrap();
    } else {
        let (disk, mut rows) = Disk::open(Path::new(&dir), N, SCHEMA).unwrap();
        next(&mut rows);
        disk.publish_with(&rows[..3], |s, i| kill_at(s, i, &cut))
            .unwrap();
        // ACK is written by the caller after the actual publication returned.
        if mode == "ack" {
            fs::write(Path::new(&dir).with_extension("ack"), b"accepted").unwrap();
        }
        kill_at("returned", 0, &cut).unwrap();
    }
}
fn kill_worker(path: &Path, mode: &str, cut: &str) {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "disk_cases::process_worker"])
        .env("LINKED_HEADS_DIR", path)
        .env("LINKED_HEADS_CUT", cut)
        .env("LINKED_HEADS_MODE", mode)
        .output()
        .unwrap();
    assert_eq!(
        out.status.signal(),
        Some(libc::SIGKILL),
        "{mode} {cut}: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}
#[test]
fn sigkill_foreground_and_confirmed_caller() {
    for (cut, new) in [
        ("create-0", false),
        ("write-0", false),
        ("data-0", false),
        ("link-1", false),
        ("link-2", false),
        ("rename-0", true),
        ("rename-1", true),
        ("rename-2", true),
        ("seal-0", true),
        ("returned-0", true),
    ] {
        let f = Fixture::new();
        kill_worker(&f.0, if cut == "returned-0" { "ack" } else { "write" }, cut);
        if cut == "returned-0" {
            let ack = f.0.with_extension("ack");
            assert_eq!(fs::read(&ack).unwrap(), b"accepted");
            fs::remove_file(ack).unwrap();
        }
        let (disk, rows) = f.open();
        assert_three(&rows, new);
        drop(disk);
        assert_three(&f.open().1, new);
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), N as usize + 1);
    }
}
#[test]
fn sigkill_during_repair_then_overwrite_last_original_witness() {
    for cut in [
        "repair-link-1",
        "repair-rename-1",
        "repair-link-2",
        "repair-rename-2",
        "repair-seal-0",
    ] {
        let f = Fixture::new();
        kill_worker(&f.0, "write", "rename-0");
        kill_worker(&f.0, "repair", cut);
        let (disk, mut rows) = f.open();
        assert_three(&rows, true);
        rows[0].generation += 1;
        rows[0].entries.clear();
        disk.publish(&rows[..1]).unwrap();
        drop(disk);
        let (_, rows) = f.open();
        assert!(rows[0].entries.is_empty());
        assert!(rows[1].entries.is_empty());
        assert_eq!(rows[2].entries[&vec![2]].value, [22]);
    }
}
#[test]
fn injected_io_error_poison_reopen_and_check_full_image() {
    for cut in [
        "create-0", "write-0", "data-0", "link-1", "link-2", "rename-0", "rename-1", "rename-2",
        "seal-0",
    ] {
        let f = Fixture::new();
        let (disk, mut rows) = f.open();
        next(&mut rows);
        let err = disk
            .publish_with(&rows[..3], |s, i| {
                if format!("{s}-{i}") == cut {
                    Err(io::Error::from_raw_os_error(libc::EIO))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert_eq!(err.raw_os_error(), Some(libc::EIO));
        assert!(disk.healthy().is_err());
        assert!(disk.publish(&rows[..1]).is_err());
        drop(disk);
        assert_three(
            &f.open().1,
            cut.starts_with("rename") || cut.starts_with("seal"),
        );
    }
}
#[test]
fn disjoint_publish_finishes_while_first_file_stalled() {
    let f = Fixture::new();
    let (disk, mut rows) = f.open();
    next(&mut rows);
    let (mut stalled, mut independent) = (rows[0].clone(), rows[3].clone());
    stalled.entries.clear();
    independent.generation += 1;
    independent.entries.insert(
        vec![3],
        Cell {
            value: vec![33],
            expiry: None,
        },
    );
    std::thread::scope(|scope| {
        let (ready_rx_tx, ready) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let held = &disk;
        scope.spawn(move || {
            held.publish_with(&[stalled], |s, _| {
                if s == "write" {
                    ready_rx_tx.send(()).unwrap();
                    release_rx.recv_timeout(Duration::from_secs(10)).unwrap();
                }
                Ok(())
            })
            .unwrap()
        });
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        disk.publish(&[independent]).unwrap();
        release.send(()).unwrap();
    });
    drop(disk);
    let (_, rows) = f.open();
    assert!(rows[0].entries.is_empty());
    assert_eq!(rows[3].entries[&vec![3]].value, [33]);
}
#[test]
fn fixed_topology_lock_integrity_and_generation_alias_errors() {
    let f = Fixture::new();
    let (disk, _) = f.open();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err());
    drop(disk);
    assert!(Disk::open(&f.0, N - 1, SCHEMA).is_err());
    assert!(Disk::open(&f.0, N, 123).is_err());
    let path = f.0.join("h-2");
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err());
    fs::write(&path, &bytes).unwrap();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err()); // same bytes, two owners
    fs::remove_file(&path).unwrap();
    fs::hard_link(f.0.join("h-3"), &path).unwrap();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err()); // valid object at wrong home
    fs::remove_file(&path).unwrap();
    fs::hard_link(f.0.join("h-0"), &path).unwrap();
    let mut bad = bytes.clone();
    bad[19] ^= 1;
    fs::write(&path, bad).unwrap();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err());
    fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(Disk::open(&f.0, N, SCHEMA).is_err());
}
#[test]
fn inode_lifetime_and_empty_bucket_prevent_resurrection() {
    let f = Fixture::new();
    let (disk, mut rows) = f.open();
    let path = f.0.join("h-0");
    let old = fs::File::open(&path).unwrap();
    assert_eq!(old.metadata().unwrap().nlink(), 3);
    for id in [1, 0, 2] {
        rows[id].generation += 1;
        rows[id].entries.clear();
        disk.publish(std::slice::from_ref(&rows[id])).unwrap();
    }
    assert_eq!(old.metadata().unwrap().nlink(), 0);
    drop(old);
    drop(disk);
    let (_, rows) = f.open();
    assert!(
        rows[..3]
            .iter()
            .all(|b| b.entries.is_empty() && b.generation == 2)
    );
}
#[test]
fn rollback_pair_identical_recovery_input() {
    let old = Fixture::new();
    let hist = Fixture::new();
    let (disk, mut rows) = hist.open();
    next(&mut rows);
    disk.publish(&rows[..3]).unwrap();
    drop(disk);
    // Simulate correlated rollback (outside the ordered-crash model), restoring
    // one old inode group including name aliases. No private high water survives.
    let old_bytes = fs::read(old.0.join("h-0")).unwrap();
    let reset = hist.0.join("restore");
    fs::write(&reset, old_bytes).unwrap();
    for id in 0..3 {
        let dest = hist.0.join(format!("h-{id}"));
        fs::remove_file(&dest).unwrap();
        fs::hard_link(&reset, dest).unwrap();
    }
    fs::remove_file(reset).unwrap();
    for name in ["FORMAT", "h-0", "h-1", "h-2", "h-3"] {
        assert_eq!(
            fs::read(old.0.join(name)).unwrap(),
            fs::read(hist.0.join(name)).unwrap()
        );
    }
    let topology = |f: &Fixture| {
        (0..N)
            .map(|i| {
                (0..N)
                    .map(|j| {
                        let ino = |a| fs::metadata(f.0.join(format!("h-{a}"))).unwrap().ino();
                        ino(i) == ino(j)
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(topology(&old), topology(&hist));
    assert_eq!(old.open().1, hist.open().1);
}
#[test]
fn unrelated_valid_pending_bytes_are_not_a_decision() {
    let f = Fixture::new();
    let (disk, mut rows) = f.open();
    next(&mut rows);
    drop(disk);
    fs::write(f.0.join("work-0"), encode(SCHEMA, &rows[..3]).unwrap()).unwrap();
    assert_three(&f.open().1, false);
}
#[test]
fn coherent_one_head_loss_erases_a_precondition_of_a_surviving_ack() {
    let a = Fixture::new();
    let (disk, mut rows) = a.open();
    let predecessor = fs::read(a.0.join("h-0")).unwrap();
    rows[0].generation += 1;
    rows[0].entries.get_mut(&vec![0]).unwrap().value = vec![77];
    disk.publish(&rows[..1]).unwrap();
    // A declared read-only participant is kept. Its successor's effect is durable.
    assert_eq!(rows[0].entries[&vec![0]].value, [77]);
    rows[3].generation += 1;
    rows[3].entries.insert(
        vec![3],
        Cell {
            value: vec![99],
            expiry: None,
        },
    );
    disk.publish(&rows[3..]).unwrap();
    drop(disk);
    // Older h-1 still points to the original shared version of A.
    // Restore that exact inode to h-0, preserving all link identity evidence.
    assert_eq!(fs::read(a.0.join("h-1")).unwrap(), predecessor);
    fs::hard_link(a.0.join("h-1"), a.0.join("swap")).unwrap();
    fs::rename(a.0.join("swap"), a.0.join("h-0")).unwrap();
    let (_, observed) = a.open();
    assert_eq!(observed[0].entries[&vec![0]].value, [11]);
    assert_eq!(observed[3].entries[&vec![3]].value, [99]);
    let legal = Fixture::new();
    let (disk, mut other) = legal.open();
    other[3] = observed[3].clone();
    disk.publish(&other[3..]).unwrap();
    drop(disk);
    for name in ["FORMAT", "h-0", "h-1", "h-2", "h-3"] {
        assert_eq!(
            fs::read(a.0.join(name)).unwrap(),
            fs::read(legal.0.join(name)).unwrap()
        );
    }
    assert_eq!(legal.open().1, observed);
}

#[test]
fn independent_ack_and_read_dependent_ack_survive_unrelated_eio() {
    let f = Fixture::new();
    let (disk, mut rows) = f.open();
    rows[0].generation += 1;
    rows[0].entries.clear();
    rows[1].generation += 1;
    rows[1].entries.get_mut(&vec![1]).unwrap().value = vec![42];
    rows[3].generation += 1;
    let old_a = rows[0].clone();
    std::thread::scope(|threads| {
        let (entered, stalled) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let borrowed = &disk;
        let a = threads.spawn(move || {
            borrowed.publish_with(&[old_a], |s, _| {
                if s == "write" {
                    entered.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(10)).unwrap();
                    return Err(io::Error::from_raw_os_error(libc::EIO));
                }
                Ok(())
            })
        });
        stalled.recv_timeout(Duration::from_secs(10)).unwrap();
        disk.publish(&rows[1..2]).unwrap();
        let observed = rows[1].entries[&vec![1]].value.clone();
        rows[3].entries.insert(
            vec![3],
            Cell {
                value: observed,
                expiry: None,
            },
        );
        disk.publish(&rows[3..]).unwrap();
        release.send(()).unwrap();
        assert_eq!(
            a.join().unwrap().unwrap_err().raw_os_error(),
            Some(libc::EIO)
        );
    });
    drop(disk);
    let (recovered, r) = f.open();
    assert_eq!(r[0].entries[&vec![0]].value, [11]);
    assert_eq!(r[1].entries[&vec![1]].value, [42]);
    assert_eq!(r[3].entries[&vec![3]].value, [42]);
    drop(recovered);
    assert_eq!(f.open().1, r);
}

#[test]
fn interrupted_create_exposes_only_a_sealed_format_file() {
    for (cut, visible) in [
        ("config-write-0", false),
        ("config-data-0", false),
        ("config-name-0", true),
    ] {
        let dir = std::env::temp_dir().join(format!(
            "linked-heads-bootstrap-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let f = Fixture(dir);
        kill_worker(&f.0, "create", cut);
        assert_eq!(f.0.join("FORMAT").exists(), visible);
        let opened = Disk::open(&f.0, N, SCHEMA);
        if visible {
            let (disk, rows) = opened.unwrap();
            assert!(
                rows.iter()
                    .all(|b| b.generation == 0 && b.entries.is_empty())
            );
            drop(disk);
            assert!(Disk::open(&f.0, N, SCHEMA).is_ok());
        } else {
            assert!(opened.is_err());
        }
    }
}
