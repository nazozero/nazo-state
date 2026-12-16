//! Shared Manager oracles over the real native access configuration.
//!
//! The adapter pauses or rejects only the Engine boundary before forwarding
//! successful requests to ByteStore::configure_access. It does not model the
//! access policy, Manager publication, row data, or the native settings.
use super::*;
use crate::engine::Memory;
use nazo_state::{Change, EntryRef};
use std::{
    sync::{
        TryLockError,
        atomic::{AtomicBool, AtomicUsize},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

const WAIT: Duration = Duration::from_secs(5);
const STALE: &str = "MEMORY_MANAGER_INITIALIZATION_RESTORED_STALE_POLICY";

struct Pause {
    entered: Sender<()>,
    resume: Receiver<()>,
}

struct Release(Option<Sender<()>>);
impl Release {
    fn release(&mut self) {
        if let Some(resume) = self.0.take() {
            let _ = resume.send(());
        }
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        self.release();
    }
}

struct AccessEngine {
    inner: Memory,
    calls: AtomicUsize,
    reject_next: AtomicBool,
    pause_next: Mutex<Option<Pause>>,
}
impl AccessEngine {
    fn new() -> Self {
        Self {
            inner: Memory::new(4),
            calls: AtomicUsize::new(0),
            reject_next: AtomicBool::new(false),
            pause_next: Mutex::new(None),
        }
    }

    fn pause_next_configuration(&self) -> (Receiver<()>, Release) {
        let (entered, observed) = mpsc::channel();
        let (resume, resumed) = mpsc::channel();
        let previous = self.pause_next.lock().unwrap().replace(Pause {
            entered,
            resume: resumed,
        });
        assert!(previous.is_none());
        (observed, Release(Some(resume)))
    }
}

impl Engine for AccessEngine {
    fn memory_view(&self) -> Option<&dyn nazo_state::MemoryIntrospection> {
        Some(&self.inner)
    }

    fn configure_access(&self, config: AccessConfig) -> io::Result<()> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        // Release the adapter mutex before parking: it must not accidentally
        // serialize the two real native configuration calls on the parent.
        let pause = self.pause_next.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.entered.send(()).unwrap();
            pause
                .resume
                .recv_timeout(WAIT)
                .expect("configuration pause");
        }
        if self.reject_next.swap(false, Ordering::Relaxed) {
            return Err(io::Error::other("injected access configuration rejection"));
        }
        self.inner.configure_access(config)
    }

    fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        Engine::get(&self.inner, key, read)
    }
    fn update<R>(
        &self,
        key: &[u8],
        edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
    ) -> io::Result<R> {
        Engine::update(&self.inner, key, edit)
    }
    fn put(&self, key: &[u8], value: &[u8], expires_at: Option<Instant>) -> io::Result<()> {
        Engine::put(&self.inner, key, value, expires_at)
    }
    fn delete(&self, key: &[u8]) -> io::Result<bool> {
        Engine::delete(&self.inner, key)
    }
    fn replace_many(&self, entries: &[(&[u8], &[u8])]) -> io::Result<()> {
        Engine::replace_many(&self.inner, entries)
    }
    fn remove_many<'a>(&self, keys: impl ExactSizeIterator<Item = &'a [u8]>) -> io::Result<usize> {
        Engine::remove_many(&self.inner, keys)
    }
    fn expire(&self, key: &[u8], expires_at: Option<Instant>) -> io::Result<bool> {
        Engine::expire(&self.inner, key, expires_at)
    }
    fn expire_if(
        &self,
        key: &[u8],
        expires_at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool> {
        Engine::expire_if(&self.inner, key, expires_at, accept)
    }
    fn sweep(&self) -> io::Result<()> {
        Engine::sweep(&self.inner)
    }
    fn read_many_dyn<R>(
        &self,
        keys: &[&[u8]],
        read: impl FnOnce(&[Option<&[u8]>]) -> R,
    ) -> io::Result<R> {
        Engine::read_many_dyn(&self.inner, keys, read)
    }
}

fn manager() -> Manager {
    let options = Options::default();
    Manager {
        options: Mutex::new(options),
        initialized: OnceLock::new(),
        limit: AtomicUsize::new(0),
        modes: OnceLock::new(),
        cursor: Mutex::new(0),
        random: AtomicU64::new(0x9e3779b97f4a7c15),
        evicted: AtomicU64::new(0),
    }
}

fn lfu() -> Options {
    Options {
        policy: "allkeys-lfu".into(),
        limit: 4096,
        lfu_log_factor: 7,
        lfu_decay_minutes: 3,
        ..Default::default()
    }
}

fn assert_configuration(manager: &Manager, db: &AccessEngine, expected: &Options) {
    let configured = manager.options();
    assert_eq!(configured.policy, expected.policy);
    assert_eq!(configured.access(), expected.access());
    assert_eq!(configured.limit, expected.limit);
    assert_eq!(manager.limit.load(Ordering::Acquire), expected.limit);
    assert_eq!(db.inner.access_config(), expected.access());
}

#[test]
fn initialization_cannot_restore_stale_policy_after_configuration() {
    let manager = manager();
    let db = AccessEngine::new();
    let value = nazo_state::native::encode_string(b"retained");
    let deadline = Instant::now() + Duration::from_secs(60);
    db.put(b"kept", &value, Some(deadline)).unwrap();
    let expected = lfu();
    let (captured, mut resume) = db.pause_next_configuration();
    let serialized = thread::scope(|scope| {
        let initializer = scope.spawn(|| manager.initialize(&db));
        captured
            .recv_timeout(WAIT)
            .expect("initializer captured policy");

        // Both arms are frozen at the same Engine call, after initialize has
        // selected its policy and before any native mutation. Inspecting the
        // existing mutex selects a possible schedule; it is not the oracle.
        // If initialize owns publication, configuration must follow it. If it
        // does not, another cold caller can finish initialization and CONFIG
        // before releasing the stale initializer. This is the same entry order
        // as EmbeddedCommands: initialize, then execute CONFIG. The final
        // native/Manager equality is identical in both.
        let serialized = match manager.options.try_lock() {
            Ok(options) => {
                drop(options);
                false
            }
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Poisoned(_)) => panic!("options unexpectedly poisoned"),
        };
        let (configured, completion) = mpsc::channel();
        let (manager_ref, db_ref, next) = (&manager, &db, expected.clone());
        let configuration = scope.spawn(move || {
            configured
                .send(
                    manager_ref
                        .initialize(db_ref)
                        .and_then(|()| manager_ref.configure(next, db_ref)),
                )
                .unwrap();
        });
        if serialized {
            resume.release();
        }
        let result = completion.recv_timeout(WAIT);
        // Always release the parked initializer before an assertion can unwind.
        resume.release();
        result.expect("configuration completion").unwrap();
        configuration.join().unwrap();
        initializer.join().unwrap().unwrap();
        eprintln!("MEMORY_MANAGER_SCHEDULE publication_owned={serialized}");
        serialized
    });
    assert!(manager.initialized.get().is_some());
    assert_eq!(
        db.calls.load(Ordering::Relaxed),
        2 + usize::from(!serialized)
    );
    assert_eq!(manager.options().access(), expected.access());
    assert_eq!(manager.limit.load(Ordering::Acquire), expected.limit);
    assert_eq!(db.inner.get_owned(b"kept").as_deref(), Some(value.as_ref()));
    assert_eq!(db.inner.expiration(b"kept"), Some(Some(deadline)));
    assert_eq!(
        db.inner.access_config(),
        expected.access(),
        "{STALE}: Manager and the native store must retain the published policy"
    );
}

#[test]
fn failed_initialization_can_retry_real_native_configuration() {
    let manager = manager();
    let db = AccessEngine::new();
    let before = db.inner.access_config();
    db.reject_next.store(true, Ordering::Relaxed);
    let error = manager.initialize(&db).unwrap_err();
    assert_eq!(error.to_string(), "injected access configuration rejection");
    assert!(manager.initialized.get().is_none());
    assert_eq!(db.inner.access_config(), before);
    assert_eq!(manager.limit.load(Ordering::Acquire), 0);
    assert_eq!(manager.options().access(), Options::default().access());
    manager.initialize(&db).unwrap();
    assert!(manager.initialized.get().is_some());
    assert_configuration(&manager, &db, &Options::default());
    assert_eq!(db.calls.load(Ordering::Relaxed), 2);
}

#[test]
fn failed_configuration_preserves_native_policy_options_and_limit() {
    let manager = manager();
    let db = AccessEngine::new();
    manager.initialize(&db).unwrap();
    db.reject_next.store(true, Ordering::Relaxed);
    let error = manager.configure(lfu(), &db).unwrap_err();
    assert_eq!(error.to_string(), "injected access configuration rejection");
    assert!(manager.initialized.get().is_some());
    assert_configuration(&manager, &db, &Options::default());
    manager.configure(lfu(), &db).unwrap();
    assert_configuration(&manager, &db, &lfu());
    assert_eq!(db.calls.load(Ordering::Relaxed), 3);
}

#[test]
fn completed_initialization_does_not_acquire_options_or_reconfigure() {
    let manager = manager();
    let db = AccessEngine::new();
    manager.initialize(&db).unwrap();
    thread::scope(|scope| {
        let options = manager.options.lock().unwrap();
        let (completed, completion) = mpsc::channel();
        let (manager_ref, db_ref) = (&manager, &db);
        let worker = scope.spawn(move || completed.send(manager_ref.initialize(db_ref)).unwrap());
        let result = completion.recv_timeout(WAIT);
        // An incorrect added hot-path lock must fail cleanly, without leaving a
        // scoped worker parked behind the test's own options guard.
        drop(options);
        worker.join().unwrap();
        result
            .expect("MEMORY_MANAGER_INITIALIZED_PATH_ACQUIRED_OPTIONS")
            .unwrap();
    });
    assert_eq!(db.calls.load(Ordering::Relaxed), 1);
    assert_configuration(&manager, &db, &Options::default());
}

#[test]
fn configuration_before_first_initialization_keeps_its_policy() {
    let manager = manager();
    let db = AccessEngine::new();
    manager.configure(lfu(), &db).unwrap();
    manager.initialize(&db).unwrap();
    assert_configuration(&manager, &db, &lfu());
    assert!(manager.initialized.get().is_some());
}
