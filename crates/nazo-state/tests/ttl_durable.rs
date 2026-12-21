#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-ttl-durable-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn wal(&self) -> Vec<u8> {
        std::fs::read(self.0.join("state.wal")).unwrap()
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn payload(id: u8) -> Vec<u8> {
    vec![id; 513]
}

fn deadline(store: &DurableStore, key: &[u8]) -> Option<Instant> {
    store
        .update(key, |entry| (Change::Keep, entry.unwrap().expires_at))
        .unwrap()
}

#[test]
fn borrowed_persistent_ttl_observes_deadlines_without_writing_the_wal() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        // Use one inspectable journal for both ACK policies.
        drop(nazo_state::WriteStore::open(&directory.0).unwrap());
        let store = nazo_state::PersistentStore::<SYNC>::open(&directory.0).unwrap();
        let until = Instant::now() + Duration::from_secs(120);
        store.insert_until(b"timed".into(), vec![1], until).unwrap();
        store.insert(b"permanent".into(), vec![2]).unwrap();
        store
            .insert_until(b"expired".into(), vec![3], Instant::now())
            .unwrap();
        let wal = directory.wal();
        let upper = until.duration_since(Instant::now());
        let ttl = store.ttl(b"timed").unwrap().unwrap().unwrap();
        assert!((until.duration_since(Instant::now())..=upper).contains(&ttl));
        assert_eq!(store.ttl(b"permanent").unwrap(), Some(None));
        assert_eq!(store.ttl(b"missing").unwrap(), None);
        assert_eq!(store.ttl(b"expired").unwrap(), None);
        assert_eq!(directory.wal(), wal);
    }
    check::<false>();
    check::<true>();
}

#[test]
fn durable_deadline_changes_keep_bytes_and_write_bounded_records() {
    let directory = Directory::new();
    drop(nazo_state::WriteStore::open(&directory.0).unwrap());
    let db = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    let value = payload(7);
    db.insert(b"key".to_vec(), value.clone()).unwrap();
    let future = Instant::now() + Duration::from_secs(120);
    for at in [Some(future), Some(future + Duration::from_secs(60)), None] {
        let previous = directory.wal().len();
        assert!(db.set_expiration(b"key", at).unwrap());
        let wal = directory.wal();
        let frame_size = wal.len() - previous;
        assert!((1..value.len()).contains(&frame_size));
        assert_eq!(deadline(&db, b"key"), at);
    }
    drop(db);
    let recovered = DurableStore::open(&directory.0).unwrap();
    assert_eq!(deadline(&recovered, b"key"), None);
    recovered
        .read(b"key", |v| assert_eq!(v.unwrap(), value))
        .unwrap();
}
#[test]
fn renewal_cancellation_and_shortening_recover_after_the_original_deadline() {
    let directory = Directory::new();
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    // Two seconds keeps disk scheduling out of the intended expiry boundary.
    // The test still waits for the actual monotonic deadline before reopening.
    let original_deadline = Instant::now() + Duration::from_secs(2);
    store.insert(b"renew".into(), payload(1)).unwrap();
    store
        .insert_until(b"renew".into(), payload(2), original_deadline)
        .unwrap();
    store
        .insert_until(b"cancel".into(), payload(3), original_deadline)
        .unwrap();
    let renewed = Instant::now() + Duration::from_secs(120);
    assert!(store.set_expiration(b"renew", Some(renewed)).unwrap());
    assert!(store.set_expiration(b"cancel", None).unwrap());
    store.insert(b"shorten".into(), payload(4)).unwrap();
    store
        .insert_until(b"shorten".into(), payload(5), renewed)
        .unwrap();
    // This is initially a live finite Put, not the immediate-Delete encoding.
    assert!(
        store
            .set_expiration(b"shorten", Some(original_deadline))
            .unwrap()
    );
    std::thread::sleep(
        original_deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(20),
    );
    assert!(Instant::now() > original_deadline);
    drop(store);
    let recovered = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read(b"renew", |value| assert_eq!(value.unwrap(), payload(2)))
        .unwrap();
    recovered
        .read(b"cancel", |value| assert_eq!(value.unwrap(), payload(3)))
        .unwrap();
    assert!(deadline(&recovered, b"renew").unwrap() > Instant::now() + Duration::from_secs(60));
    assert_eq!(deadline(&recovered, b"cancel"), None);
    assert!(recovered.read(b"shorten", |value| value.is_none()).unwrap());
}

#[test]
fn shortening_to_the_past_and_expired_replacement_never_replay_an_older_incarnation() {
    let directory = Directory::new();
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    store.insert(b"shorten".into(), payload(1)).unwrap();
    store.insert(b"shorten".into(), payload(2)).unwrap();
    store.insert(b"replace".into(), payload(3)).unwrap();
    let past = Instant::now() - Duration::from_secs(1);
    assert!(store.set_expiration(b"shorten", Some(past)).unwrap());
    store
        .insert_until(b"replace".into(), payload(4), past)
        .unwrap();
    for key in [&b"shorten"[..], b"replace"] {
        assert!(store.read(key, |value| value.is_none()).unwrap());
        assert!(!store.set_expiration(key, None).unwrap());
        assert!(
            !store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .unwrap()
        );
    }
    drop(store);
    let recovered = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    for key in [&b"shorten"[..], b"replace"] {
        assert!(recovered.read(key, |value| value.is_none()).unwrap());
    }
    // A fresh incarnation can be created, and no old timer can delete it.
    recovered.insert(b"shorten".into(), payload(5)).unwrap();
    recovered.sweep(1).unwrap();
    recovered
        .read(b"shorten", |value| assert_eq!(value.unwrap(), payload(5)))
        .unwrap();
}

#[test]
fn absent_and_expired_deadline_changes_do_not_append_or_serialize() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&directory.0).unwrap());
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    store
        .insert_until(
            b"expired".into(),
            payload(9),
            Instant::now() - Duration::from_secs(1),
        )
        .unwrap();
    let wal = directory.wal();
    for key in [&b"absent"[..], b"expired"] {
        assert!(!store.set_expiration(key, None).unwrap());
        assert!(
            !store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .unwrap()
        );
    }
    assert_eq!(directory.wal(), wal);
    assert_eq!(store.sweep(1).unwrap().removed, 1);
}

#[test]
fn failed_journal_rejects_deadline_changes_even_for_absent_keys() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&directory.0).unwrap());
    let store = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    store.insert(b"key".into(), payload(8)).unwrap();
    let wal = directory.wal();
    // An actual filesystem error poisons the same Committer used by the API.
    std::fs::create_dir(directory.0.join("checkpoint.tmp")).unwrap();
    assert!(store.checkpoint().is_err());
    for key in [&b"key"[..], b"absent"] {
        assert!(store.ttl(key).is_err());
        assert!(store.set_expiration(key, None).is_err());
        assert!(
            store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .is_err()
        );
    }
    assert_eq!(directory.wal(), wal);
    drop(store);
    let recovered = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read(b"key", |value| assert_eq!(value.unwrap(), payload(8)))
        .unwrap();
    assert_eq!(deadline(&recovered, b"key"), None);
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "subprocess entrypoint for acknowledged_deadline_changes_survive_process_kill"]
fn deadline_ack_writer() {
    let path = PathBuf::from(std::env::var_os("NAZO_TTL_CRASH_DIRECTORY").unwrap());
    let store = DurableStore::open_with_shards(path, 1).unwrap();
    let old = Instant::now() + Duration::from_secs(120);
    store
        .insert_until(b"renew".into(), payload(6), old)
        .unwrap();
    store
        .insert_until(b"cancel".into(), payload(7), old)
        .unwrap();
    assert!(
        store
            .set_expiration(b"renew", Some(Instant::now() + Duration::from_secs(600)))
            .unwrap()
    );
    assert!(store.set_expiration(b"cancel", None).unwrap());
    println!("TTL_ACK");
    std::io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}

#[test]
fn acknowledged_deadline_changes_survive_process_kill() {
    let directory = Directory::new();
    let mut child = ChildGuard(
        Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "deadline_ack_writer", "--nocapture"])
            .env("NAZO_TTL_CRASH_DIRECTORY", &directory.0)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let output = child.0.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if line.unwrap() == "TTL_ACK" {
                sender.send(()).unwrap();
                break;
            }
        }
    });
    receiver.recv_timeout(Duration::from_secs(20)).unwrap();
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    reader.join().unwrap();
    let recovered = DurableStore::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read(b"renew", |value| assert_eq!(value.unwrap(), payload(6)))
        .unwrap();
    recovered
        .read(b"cancel", |value| assert_eq!(value.unwrap(), payload(7)))
        .unwrap();
    assert!(deadline(&recovered, b"renew").unwrap() > Instant::now() + Duration::from_secs(300));
    assert_eq!(deadline(&recovered, b"cancel"), None);
}

#[test]
fn rejecting_a_predicate_across_expiry_retains_the_resident_row_and_wal() {
    let directory = Directory::new();
    let store = nazo_state::WriteStore::open_with_shards(&directory.0, 1).unwrap();
    // The predicate deliberately crosses the deadline, but insertion and the
    // WAL snapshot must finish before it starts, including on loaded CI disks.
    let started = Instant::now();
    let at = started + Duration::from_secs(5);
    store
        .insert_until(b"k".to_vec(), b"v".to_vec(), at)
        .unwrap();
    let before = directory.wal();
    let mut ran = false;
    assert!(
        !store
            .set_expiration_if(b"k", None, |observed| {
                assert_eq!(observed, Some(at));
                ran = true;
                std::thread::sleep(
                    at.saturating_duration_since(Instant::now()) + Duration::from_millis(20),
                );
                assert!(Instant::now() >= at, "predicate must cross the deadline");
                false
            })
            .unwrap()
    );
    assert!(
        ran,
        "predicate was never admitted; elapsed {:?}, deadline {:?} after start",
        started.elapsed(),
        at - started
    );
    assert_eq!(directory.wal(), before);
    // Inspect residency before an observing read can reclaim the expired row.
    assert_eq!(store.resident_len().unwrap(), 1);
    assert_eq!(store.sweep(1).unwrap().removed, 1);
    assert_eq!(store.resident_len().unwrap(), 0);
    assert_eq!(store.ttl(b"k").unwrap(), None);
}

#[test]
fn conditional_take_validates_before_logging_and_transfers_a_large_value() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        drop(nazo_state::WriteStore::open(&directory.0).unwrap());
        let store = nazo_state::PersistentStore::<SYNC>::open(&directory.0).unwrap();
        let key = b"live";
        let value = vec![73; 512 << 10];
        let at = Instant::now() + Duration::from_secs(60);
        store.insert_until(key.to_vec(), value, at).unwrap();
        let initial = directory.wal();
        assert_eq!(store.try_take(b"missing", |_| panic!()).unwrap(), None);
        assert_eq!(
            store
                .try_take(key, |_| Err(std::io::Error::other("rejected")))
                .unwrap_err()
                .to_string(),
            "rejected"
        );
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = store.try_take(key, |_| panic!("reject before commit"));
        }));
        assert!(panic.is_err());
        assert!(store.ttl(key).unwrap().unwrap().is_some());
        assert_eq!(directory.wal(), initial);
        let mut predecessor = std::ptr::null();
        let taken = store
            .try_take(key, |v| {
                predecessor = v.as_ptr();
                Ok(())
            })
            .unwrap()
            .unwrap();
        assert_eq!(taken.as_ptr(), predecessor);
        assert_eq!(taken.len(), 512 << 10);
        assert!(taken.iter().all(|&b| b == 73));
        assert!(directory.wal().len() > initial.len());
        drop(store);
        let reopened = nazo_state::WriteStore::open(&directory.0).unwrap();
        reopened.read(key, |v| assert!(v.is_none())).unwrap();
    }
    check::<false>();
    check::<true>();
}
