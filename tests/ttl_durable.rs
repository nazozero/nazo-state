#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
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

#[derive(Default)]
struct Probe {
    reject_serialization: AtomicBool,
    serializations: AtomicUsize,
    drops: AtomicUsize,
}

// Deliberately not Clone. Probe state is test-only, external instrumentation;
// serialization never changes any of the stored logical fields.
#[derive(Deserialize)]
struct Native {
    id: u64,
    bytes: Vec<u8>,
    label: String,
    #[serde(skip)]
    probe: Option<Arc<Probe>>,
}

impl Native {
    fn new(id: u64, probe: Option<&Arc<Probe>>) -> Self {
        Self {
            id,
            bytes: vec![(id as u8).wrapping_add(1); 513],
            label: format!("ttl-native-{id}"),
            probe: probe.cloned(),
        }
    }

    fn check(&self, id: u64) {
        assert_eq!(self.id, id);
        assert_eq!(self.label, format!("ttl-native-{id}"));
        assert_eq!(self.bytes.len(), 513);
        assert!(self.bytes.iter().all(|&v| v == (id as u8).wrapping_add(1)));
    }

    fn addresses(&self) -> (usize, usize, usize) {
        (
            self as *const Self as usize,
            self.bytes.as_ptr() as usize,
            self.label.as_ptr() as usize,
        )
    }
}

impl Serialize for Native {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(probe) = &self.probe {
            probe.serializations.fetch_add(1, Ordering::Relaxed);
            if probe.reject_serialization.load(Ordering::Relaxed) {
                return Err(serde::ser::Error::custom(
                    "intentional TTL encoding failure",
                ));
            }
        }
        let mut state = serializer.serialize_struct("Native", 3)?;
        state.serialize_field("id", &self.id)?;
        state.serialize_field("bytes", &self.bytes)?;
        state.serialize_field("label", &self.label)?;
        state.end()
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        if let Some(probe) = &self.probe {
            probe.drops.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn deadline(store: &DurableStore<String, Native>, key: &str) -> Option<Instant> {
    store
        .update(key.to_owned(), |entry| {
            (Change::Keep, entry.unwrap().expires_at)
        })
        .unwrap()
}

#[test]
fn borrowed_persistent_ttl_observes_deadlines_without_writing_the_wal() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        // Use one inspectable journal for both ACK policies.
        drop(nazo_state::WriteStore::<String, u8>::open(&directory.0).unwrap());
        let store = nazo_state::PersistentStore::<String, u8, SYNC>::open(&directory.0).unwrap();
        let until = Instant::now() + Duration::from_secs(120);
        store.insert_until("timed".into(), 1, until).unwrap();
        store.insert("permanent".into(), 2).unwrap();
        store
            .insert_until("expired".into(), 3, Instant::now())
            .unwrap();
        let wal = directory.wal();
        let upper = until.duration_since(Instant::now());
        let ttl = store.ttl("timed").unwrap().unwrap().unwrap();
        assert!((until.duration_since(Instant::now())..=upper).contains(&ttl));
        assert_eq!(store.ttl("permanent").unwrap(), Some(None));
        assert_eq!(store.ttl("missing").unwrap(), None);
        assert_eq!(store.ttl("expired").unwrap(), None);
        assert_eq!(directory.wal(), wal);
    }
    check::<false>();
    check::<true>();
}

#[test]
fn durable_deadline_changes_preserve_native_identity_and_serialize_full_puts() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let probe = Arc::new(Probe::default());
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    store
        .insert("key".into(), Native::new(7, Some(&probe)))
        .unwrap();
    let addresses = store
        .read("key", |value| value.unwrap().addresses())
        .unwrap();
    assert_eq!(probe.serializations.load(Ordering::Relaxed), 1);
    let future = Instant::now() + Duration::from_secs(120);
    for (index, expires_at) in [Some(future), Some(future + Duration::from_secs(60)), None]
        .into_iter()
        .enumerate()
    {
        let before = directory.wal().len();
        assert!(store.set_expiration("key", expires_at).unwrap());
        assert!(directory.wal().len() > before);
        assert_eq!(deadline(&store, "key"), expires_at);
        store
            .read("key", |value| {
                let value = value.unwrap();
                value.check(7);
                assert_eq!(value.addresses(), addresses);
            })
            .unwrap();
        assert_eq!(probe.serializations.load(Ordering::Relaxed), index + 2);
        assert_eq!(probe.drops.load(Ordering::Relaxed), 0);
    }
    drop(store);
    assert_eq!(probe.drops.load(Ordering::Relaxed), 1);
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read("key", |value| value.unwrap().check(7))
        .unwrap();
    assert_eq!(deadline(&recovered, "key"), None);
}

#[test]
fn renewal_cancellation_and_shortening_recover_after_the_original_deadline() {
    let directory = Directory::new();
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    // Two seconds keeps disk scheduling out of the intended expiry boundary.
    // The test still waits for the actual monotonic deadline before reopening.
    let original_deadline = Instant::now() + Duration::from_secs(2);
    store.insert("renew".into(), Native::new(1, None)).unwrap();
    store
        .insert_until("renew".into(), Native::new(2, None), original_deadline)
        .unwrap();
    store
        .insert_until("cancel".into(), Native::new(3, None), original_deadline)
        .unwrap();
    let renewed = Instant::now() + Duration::from_secs(120);
    assert!(store.set_expiration("renew", Some(renewed)).unwrap());
    assert!(store.set_expiration("cancel", None).unwrap());
    store
        .insert("shorten".into(), Native::new(4, None))
        .unwrap();
    store
        .insert_until("shorten".into(), Native::new(5, None), renewed)
        .unwrap();
    // This is initially a live finite Put, not the immediate-Delete encoding.
    assert!(
        store
            .set_expiration("shorten", Some(original_deadline))
            .unwrap()
    );
    std::thread::sleep(
        original_deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(20),
    );
    assert!(Instant::now() > original_deadline);
    drop(store);
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read("renew", |value| value.unwrap().check(2))
        .unwrap();
    recovered
        .read("cancel", |value| value.unwrap().check(3))
        .unwrap();
    assert!(deadline(&recovered, "renew").unwrap() > Instant::now() + Duration::from_secs(60));
    assert_eq!(deadline(&recovered, "cancel"), None);
    assert!(recovered.read("shorten", |value| value.is_none()).unwrap());
}

#[test]
fn shortening_to_the_past_and_expired_replacement_never_replay_an_older_incarnation() {
    let directory = Directory::new();
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    store
        .insert("shorten".into(), Native::new(1, None))
        .unwrap();
    store
        .insert("shorten".into(), Native::new(2, None))
        .unwrap();
    store
        .insert("replace".into(), Native::new(3, None))
        .unwrap();
    let past = Instant::now() - Duration::from_secs(1);
    assert!(store.set_expiration("shorten", Some(past)).unwrap());
    store
        .insert_until("replace".into(), Native::new(4, None), past)
        .unwrap();
    for key in ["shorten", "replace"] {
        assert!(store.read(key, |value| value.is_none()).unwrap());
        assert!(!store.set_expiration(key, None).unwrap());
        assert!(
            !store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .unwrap()
        );
    }
    drop(store);
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    for key in ["shorten", "replace"] {
        assert!(recovered.read(key, |value| value.is_none()).unwrap());
    }
    // A fresh incarnation can be created, and no old timer can delete it.
    recovered
        .insert("shorten".into(), Native::new(5, None))
        .unwrap();
    recovered.sweep(1).unwrap();
    recovered
        .read("shorten", |value| value.unwrap().check(5))
        .unwrap();
}

#[test]
fn absent_and_expired_deadline_changes_do_not_append_or_serialize() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let probe = Arc::new(Probe::default());
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    store
        .insert_until(
            "expired".into(),
            Native::new(9, Some(&probe)),
            Instant::now() - Duration::from_secs(1),
        )
        .unwrap();
    let wal = directory.wal();
    let serialized = probe.serializations.load(Ordering::Relaxed);
    for key in ["absent", "expired"] {
        assert!(!store.set_expiration(key, None).unwrap());
        assert!(
            !store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .unwrap()
        );
    }
    assert_eq!(directory.wal(), wal);
    assert_eq!(probe.serializations.load(Ordering::Relaxed), serialized);
    assert_eq!(probe.drops.load(Ordering::Relaxed), 0);
    assert_eq!(store.sweep(1).unwrap().removed, 1);
    assert_eq!(probe.drops.load(Ordering::Relaxed), 1);
}

#[test]
fn serialization_failure_leaves_value_deadline_and_wal_unchanged_without_poisoning() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let probe = Arc::new(Probe::default());
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    let original = Instant::now() + Duration::from_secs(120);
    store
        .insert_until("key".into(), Native::new(7, Some(&probe)), original)
        .unwrap();
    let addresses = store
        .read("key", |value| value.unwrap().addresses())
        .unwrap();
    let wal = directory.wal();
    probe.reject_serialization.store(true, Ordering::Relaxed);
    for expires_at in [Some(original + Duration::from_secs(60)), None] {
        let error = store.set_expiration("key", expires_at).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(directory.wal(), wal);
        assert_eq!(deadline(&store, "key"), Some(original));
        store
            .read("key", |value| {
                let value = value.unwrap();
                value.check(7);
                assert_eq!(value.addresses(), addresses);
            })
            .unwrap();
        assert_eq!(probe.drops.load(Ordering::Relaxed), 0);
    }
    probe.reject_serialization.store(false, Ordering::Relaxed);
    assert!(store.set_expiration("key", None).unwrap());
    drop(store);
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read("key", |value| value.unwrap().check(7))
        .unwrap();
    assert_eq!(deadline(&recovered, "key"), None);
}

#[test]
fn mixed_transaction_encoding_failure_does_not_publish_any_change() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let probe = Arc::new(Probe::default());
    probe.reject_serialization.store(true, Ordering::Relaxed);
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    store.insert("plain".into(), Native::new(1, None)).unwrap();
    store.insert("timed".into(), Native::new(2, None)).unwrap();
    let wal = directory.wal();
    assert!(
        store
            .transaction(["plain".into(), "timed".into()], |_| {
                (
                    [
                        Change::set(Native::new(3, None)),
                        Change::until(
                            Native::new(4, Some(&probe)),
                            Instant::now() + Duration::from_secs(120),
                        ),
                    ],
                    (),
                )
            })
            .is_err()
    );
    assert_eq!(directory.wal(), wal);
    store
        .read("plain", |value| value.unwrap().check(1))
        .unwrap();
    store
        .read("timed", |value| value.unwrap().check(2))
        .unwrap();
    assert_eq!(deadline(&store, "plain"), None);
    assert_eq!(deadline(&store, "timed"), None);
    assert_eq!(probe.drops.load(Ordering::Relaxed), 1);
    assert!(store.set_expiration("timed", None).unwrap());
}

#[test]
fn failed_journal_rejects_deadline_changes_even_for_absent_keys() {
    let directory = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::<u8, u8>::open(&directory.0).unwrap());
    let probe = Arc::new(Probe::default());
    let store = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    store
        .insert("key".into(), Native::new(8, Some(&probe)))
        .unwrap();
    let wal = directory.wal();
    // An actual filesystem error poisons the same Committer used by the API.
    std::fs::create_dir(directory.0.join("checkpoint.tmp")).unwrap();
    assert!(store.checkpoint().is_err());
    let serialized = probe.serializations.load(Ordering::Relaxed);
    for key in ["key", "absent"] {
        assert!(store.ttl(key).is_err());
        assert!(store.set_expiration(key, None).is_err());
        assert!(
            store
                .set_expiration(key, Some(Instant::now() + Duration::from_secs(120)))
                .is_err()
        );
    }
    assert_eq!(probe.serializations.load(Ordering::Relaxed), serialized);
    assert_eq!(directory.wal(), wal);
    drop(store);
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read("key", |value| value.unwrap().check(8))
        .unwrap();
    assert_eq!(deadline(&recovered, "key"), None);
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
    let store = DurableStore::<String, Native>::open_with_shards(path, 1).unwrap();
    let old = Instant::now() + Duration::from_secs(120);
    store
        .insert_until("renew".into(), Native::new(6, None), old)
        .unwrap();
    store
        .insert_until("cancel".into(), Native::new(7, None), old)
        .unwrap();
    assert!(
        store
            .set_expiration("renew", Some(Instant::now() + Duration::from_secs(600)))
            .unwrap()
    );
    assert!(store.set_expiration("cancel", None).unwrap());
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
    let recovered = DurableStore::<String, Native>::open_with_shards(&directory.0, 1).unwrap();
    recovered
        .read("renew", |value| value.unwrap().check(6))
        .unwrap();
    recovered
        .read("cancel", |value| value.unwrap().check(7))
        .unwrap();
    assert!(deadline(&recovered, "renew").unwrap() > Instant::now() + Duration::from_secs(300));
    assert_eq!(deadline(&recovered, "cancel"), None);
}
