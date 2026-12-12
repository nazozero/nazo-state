use super::*;
use crate::engine::{Memory, Persisted};
use nazo_state::native::{decode_string, encode_string};
use std::{
    thread::ThreadId,
    time::{Duration, Instant},
};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-native-persistence-{}",
            crate::identity::new()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn unsupported_aof_options_are_rejected_before_opening_any_store() {
    let directory = Directory::new();
    for (flag, value) in [
        ("--appendonly", "yes"),
        ("--appendfsync", "always"),
        ("--aof-load-truncated", "yes"),
        ("--aof-load-corrupt-tail-max-size", "4096"),
        ("--aof-rewrite-incremental-fsync", "yes"),
        ("--no-appendfsync-on-rewrite", "no"),
        ("--aof-use-rdb-preamble", "yes"),
        ("--aof-timestamp-enabled", "no"),
        ("--aof-disable-auto-gc", "no"),
        ("--aof-rewrite-cpulist", "0"),
        ("--aof_rewrite_cpulist", "0"),
        ("--auto-aof-rewrite-percentage", "100"),
        ("--auto-aof-rewrite-min-size", "64mb"),
        ("--appendfilename", "foreign.aof"),
        ("--appenddirname", "foreign"),
        ("--backupdirname", "backup"),
        ("--backup-sealed-ttl", "1"),
    ] {
        let mut args = vec![
            OsString::from(flag),
            OsString::from(value),
            directory.0.clone().into_os_string(),
        ];
        assert!(
            arguments(&mut args)
                .err()
                .unwrap()
                .contains("Redis AOF persistence is not supported")
        );
        assert!(fs::read_dir(&directory.0).unwrap().next().is_none());
    }
    let mut args = vec![
        OsString::from("--appendonly"),
        OsString::from("no"),
        directory.0.clone().into_os_string(),
        OsString::from("write"),
    ];
    assert!(arguments(&mut args).is_ok());
    assert_eq!(
        args,
        [
            directory.0.clone().into_os_string(),
            OsString::from("write")
        ]
    );
}

fn native_recovery<const SYNC: bool>() {
    let directory = Directory::new();
    let native = directory.0.join("native");
    {
        let db = Persisted::<SYNC>::open(native.clone(), 1, false).unwrap();
        db.with_engine(|db| {
            db.put(b"recover:key", &encode_string(b"native"), None)
                .unwrap();
            db.barrier().unwrap();
        });
    }
    let foreign = Memory::default();
    Engine::put(&foreign, b"recover:key", &encode_string(b"foreign"), None).unwrap();
    let rdb = snapshot(&foreign).unwrap();
    fs::write(directory.0.join("dump.rdb"), &rdb).unwrap();
    let aof_directory = directory.0.join("appendonlydir");
    fs::create_dir(&aof_directory).unwrap();
    let manifest = aof_directory.join("appendonly.aof.manifest");
    let legacy = directory.0.join("appendonly.aof");
    fs::write(&manifest, b"foreign or incomplete Redis manifest\n").unwrap();
    fs::write(&legacy, b"*1\r\n$8\r\nFLUSHALL\r\n").unwrap();
    let options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let shared = Waiters::default();
    let db = Persisted::<SYNC>::open(native, 1, false).unwrap();
    db.with_engine(|db| {
        recover(db, &shared, &options).unwrap();
        db.get(b"recover:key", |raw| {
            assert_eq!(decode_string(raw.unwrap()).unwrap(), b"native");
        })
        .unwrap();
    });
    #[cfg(feature = "replication")]
    assert!(!shared.primary.active());
    assert_eq!(
        fs::read(&manifest).unwrap(),
        b"foreign or incomplete Redis manifest\n"
    );
    assert_eq!(fs::read(&legacy).unwrap(), b"*1\r\n$8\r\nFLUSHALL\r\n");
    assert_eq!(fs::read(directory.0.join("dump.rdb")).unwrap(), rdb);
}

#[test]
fn native_write_and_sync_recovery_ignore_foreign_redis_persistence_files() {
    native_recovery::<false>();
    native_recovery::<true>();
}

#[test]
fn projected_native_engine_survives_callback_unwind_and_reopens() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        let native = directory.0.join("native");
        {
            let owner = Persisted::<SYNC>::open(native.clone(), 1, false).unwrap();
            owner
                .with_engine(|db| db.put(b"unwind:key", &encode_string(b"before"), None))
                .unwrap();
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                owner.with_engine(|db| {
                    db.get::<()>(b"unwind:key", |raw| {
                        assert_eq!(decode_string(raw.unwrap()).unwrap(), b"before");
                        panic!("expected projection unwind");
                    })
                    .unwrap();
                });
            }))
            .unwrap_err();
            assert_eq!(
                panic.downcast_ref::<&str>(),
                Some(&"expected projection unwind")
            );
            owner.with_engine(|db| {
                db.put(b"unwind:key", &encode_string(b"after"), None)
                    .unwrap();
                db.barrier().unwrap();
                db.get(b"unwind:key", |raw| {
                    assert_eq!(decode_string(raw.unwrap()).unwrap(), b"after");
                })
                .unwrap();
            });
        }
        let owner = Persisted::<SYNC>::open(native, 1, false).unwrap();
        owner.with_engine(|db| {
            db.get(b"unwind:key", |raw| {
                assert_eq!(decode_string(raw.unwrap()).unwrap(), b"after");
            })
            .unwrap();
        });
    }
    check::<false>();
    check::<true>();
}

#[test]
fn standalone_memory_rdb_import_remains_a_cold_interchange_feature() {
    let directory = Directory::new();
    let source = Memory::default();
    Engine::put(&source, b"snapshot:key", &encode_string(b"snapshot"), None).unwrap();
    fs::write(directory.0.join("dump.rdb"), snapshot(&source).unwrap()).unwrap();
    let db = Memory::default();
    let shared = Waiters::default();
    let options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    recover(&db, &shared, &options).unwrap();
    Engine::get(&db, b"snapshot:key", |raw| {
        assert_eq!(decode_string(raw.unwrap()).unwrap(), b"snapshot");
    })
    .unwrap();
    #[cfg(feature = "replication")]
    assert!(!shared.primary.active());
    assert!(shared.persistence.info().contains("aof_enabled:0\r\n"));
}

const OWNER_TIMEOUT: Duration = Duration::from_secs(5);
const OWNER_BLOCKED: Duration = Duration::from_millis(50);
#[derive(Default)]
struct SnapshotGate(Mutex<bool>, Condvar);
impl SnapshotGate {
    fn wait(&self) {
        let (released, _) = self
            .1
            .wait_timeout_while(self.0.lock().unwrap(), OWNER_TIMEOUT, |v| !*v)
            .unwrap();
        assert!(*released, "snapshot source was not released");
    }
    fn release(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
}
type SnapshotExitHook = (Arc<SnapshotGate>, mpsc::Sender<()>);
struct SnapshotSource {
    inner: Arc<Persisted<true>>,
    after: Mutex<Option<Arc<SnapshotGate>>>,
    exit: Mutex<Option<SnapshotExitHook>>,
    returned: mpsc::Sender<ThreadId>,
}
struct SnapshotExit {
    _native: Arc<Persisted<true>>,
    release: Arc<SnapshotGate>,
    entered: mpsc::Sender<()>,
}
impl Drop for SnapshotExit {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        // Keep a failed oracle bounded without panicking in a TLS destructor.
        let released = self
            .release
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        drop(
            self.release
                .1
                .wait_timeout_while(released, OWNER_TIMEOUT, |v| !*v),
        );
    }
}
thread_local! {
    static SNAPSHOT_EXIT: std::cell::RefCell<Option<SnapshotExit>> = const { std::cell::RefCell::new(None) };
}
impl EngineSource for SnapshotSource {
    type View<'a>
        = crate::engine::PersistedView<'a, true>
    where
        Self: 'a;
    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let after = self.after.lock().unwrap().clone();
        let result = self.inner.with_engine(run);
        if let Some((release, entered)) = self.exit.lock().unwrap().clone() {
            SNAPSHOT_EXIT.with_borrow_mut(|slot| {
                assert!(slot.is_none());
                *slot = Some(SnapshotExit {
                    _native: self.inner.clone(),
                    release,
                    entered,
                });
            });
        }
        self.returned.send(std::thread::current().id()).unwrap();
        if let Some(after) = after {
            after.wait();
        }
        result
    }
}
fn snapshot_owner(
    directory: &Directory,
) -> (Arc<SnapshotSource>, Arc<Waiters>, mpsc::Receiver<ThreadId>) {
    let (returned, completions) = mpsc::channel();
    let db = Arc::new(SnapshotSource {
        inner: Arc::new(Persisted::open(directory.0.join("native-owner"), 1, false).unwrap()),
        after: Mutex::new(None),
        exit: Mutex::new(None),
        returned,
    });
    db.inner
        .with_engine(|db| db.put(b"snapshot:owner", &encode_string(b"native"), None))
        .unwrap();
    let shared = Arc::<Waiters>::default();
    shared.persistence.configure(Options {
        directory: directory.0.clone(),
        filename: "owner.rdb".into(),
        ..Options::default()
    });
    bind(&db, &shared).unwrap();
    assert_eq!(
        completions.recv_timeout(OWNER_TIMEOUT).unwrap(),
        std::thread::current().id()
    );
    (db, shared, completions)
}
fn background_save(db: &SnapshotSource, shared: &Waiters) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    db.inner.with_engine(|db| {
        shared.persistence.command(
            db,
            shared,
            Args::from_spans(b"BGSAVE", &[(0, 6)]),
            RespVersion::Resp2,
            &mut out,
        )
    })?;
    Ok(out)
}
fn owner_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + OWNER_TIMEOUT;
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "snapshot owner did not reach checkpoint"
        );
        std::thread::yield_now();
    }
}
fn snapshot_idle(owner: &Persistence) {
    owner_until(|| *owner.background.lock().unwrap() == 0);
}

#[test]
fn background_source_tail_retains_native_lease_until_actual_join() {
    let directory = Directory::new();
    let (db, shared, completions) = snapshot_owner(&directory);
    let source = Arc::downgrade(&db);
    let release = Arc::<SnapshotGate>::default();
    *db.after.lock().unwrap() = Some(release.clone());
    assert_eq!(
        background_save(&db, &shared).unwrap(),
        b"+Background saving started\r\n"
    );
    completions.recv_timeout(OWNER_TIMEOUT).unwrap();
    assert_eq!(*shared.persistence.background.lock().unwrap(), 1);
    assert!(directory.0.join("owner.rdb").is_file());
    shared.persistence.request_stop();
    let owner = shared.persistence.clone();
    let (done, finished) = mpsc::channel();
    let joiner = std::thread::spawn(move || done.send(owner.join()).unwrap());
    drop(db);
    assert!(matches!(
        finished.recv_timeout(OWNER_BLOCKED),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    assert!(source.upgrade().is_some());
    assert!(Persisted::<true>::open(directory.0.join("native-owner"), 1, false).is_err());
    release.release();
    finished.recv_timeout(OWNER_TIMEOUT).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(source.upgrade().is_none());
    assert_eq!(*shared.persistence.background.lock().unwrap(), 0);
    drop(Persisted::<true>::open(directory.0.join("native-owner"), 1, false).unwrap());
    shared.persistence.join().unwrap();
}

#[test]
fn zero_background_count_does_not_replace_joining_native_tls_destructors() {
    let directory = Directory::new();
    let (db, shared, completions) = snapshot_owner(&directory);
    let release = Arc::<SnapshotGate>::default();
    let (entered, exiting) = mpsc::channel();
    *db.exit.lock().unwrap() = Some((release.clone(), entered));
    background_save(&db, &shared).unwrap();
    completions.recv_timeout(OWNER_TIMEOUT).unwrap();
    snapshot_idle(&shared.persistence);
    assert_eq!(*shared.persistence.background.lock().unwrap(), 0);
    drop(db);
    let owner = shared.persistence.clone();
    let (done, finished) = mpsc::channel();
    let joiner = std::thread::spawn(move || done.send(owner.join()).unwrap());
    exiting.recv_timeout(OWNER_TIMEOUT).unwrap();
    let early = finished.recv_timeout(OWNER_BLOCKED);
    let lease_held = Persisted::<true>::open(directory.0.join("native-owner"), 1, false).is_err();
    release.release();
    assert!(matches!(early, Err(mpsc::RecvTimeoutError::Timeout)));
    assert!(lease_held);
    finished.recv_timeout(OWNER_TIMEOUT).unwrap().unwrap();
    joiner.join().unwrap();
    drop(Persisted::<true>::open(directory.0.join("native-owner"), 1, false).unwrap());
}

#[test]
fn background_save_error_can_retry_on_the_same_idle_worker() {
    let directory = Directory::new();
    let (db, shared, completions) = snapshot_owner(&directory);
    let invalid = directory.0.join("not-a-directory");
    fs::write(&invalid, b"file").unwrap();
    let mut options = shared.persistence.options();
    options.directory = invalid;
    shared.persistence.configure(options.clone());
    background_save(&db, &shared).unwrap();
    let worker = completions.recv_timeout(OWNER_TIMEOUT).unwrap();
    snapshot_idle(&shared.persistence);
    assert!(!shared.persistence.state.lock().unwrap().last_save_ok);
    assert_eq!(Arc::strong_count(&db), 1);
    options.directory = directory.0.clone();
    shared.persistence.configure(options);
    background_save(&db, &shared).unwrap();
    assert_eq!(completions.recv_timeout(OWNER_TIMEOUT).unwrap(), worker);
    snapshot_idle(&shared.persistence);
    assert!(shared.persistence.state.lock().unwrap().last_save_ok);
    assert!(directory.0.join("owner.rdb").is_file());
    assert_eq!(Arc::strong_count(&db), 1);
    shared.persistence.join().unwrap();
    assert_eq!(
        background_save(&db, &shared).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
}

#[test]
fn temporary_shutdown_drains_sources_and_failed_save_does_not_close_worker() {
    let directory = Directory::new();
    let (db, shared, completions) = snapshot_owner(&directory);
    let release = Arc::<SnapshotGate>::default();
    *db.after.lock().unwrap() = Some(release.clone());
    background_save(&db, &shared).unwrap();
    let worker = completions.recv_timeout(OWNER_TIMEOUT).unwrap();
    let epoch = shared.persistence.state.lock().unwrap().background_epoch;
    let invalid = directory.0.join("not-a-directory");
    fs::write(&invalid, b"file").unwrap();
    let mut options = shared.persistence.options();
    options.directory = invalid;
    shared.persistence.configure(options.clone());
    let source = db.clone();
    let waiters = shared.clone();
    let (done, finished) = mpsc::channel();
    let controller = std::thread::spawn(move || {
        let result = source
            .inner
            .with_engine(|db| waiters.persistence.shutdown(db, &waiters, true, false));
        done.send(result).unwrap();
    });
    owner_until(|| shared.persistence.state.lock().unwrap().background_epoch != epoch);
    assert!(matches!(
        finished.recv_timeout(OWNER_BLOCKED),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    db.after.lock().unwrap().take();
    release.release();
    assert!(finished.recv_timeout(OWNER_TIMEOUT).unwrap().is_err());
    controller.join().unwrap();
    assert!(!shared.persistence.state.lock().unwrap().closed);
    options.directory = directory.0.clone();
    shared.persistence.configure(options);
    background_save(&db, &shared).unwrap();
    assert_eq!(completions.recv_timeout(OWNER_TIMEOUT).unwrap(), worker);
    snapshot_idle(&shared.persistence);
    assert!(shared.persistence.state.lock().unwrap().last_save_ok);
    shared.persistence.join().unwrap();
}

#[test]
fn deferred_save_keeps_its_epoch_and_permanent_stop_rejects_late_batch() {
    let directory = Directory::new();
    let (db, shared, completions) = snapshot_owner(&directory);
    let batch = Batch::enter();
    assert_eq!(
        background_save(&db, &shared).unwrap(),
        b"+Background saving scheduled\r\n"
    );
    db.inner
        .with_engine(|db| shared.persistence.shutdown(db, &shared, false, false))
        .unwrap();
    drop(batch);
    assert_eq!(*shared.persistence.background.lock().unwrap(), 0);
    assert!(completions.try_recv().is_err());
    assert!(!directory.0.join("owner.rdb").exists());

    let batch = Batch::enter();
    for _ in 0..2 {
        assert_eq!(
            background_save(&db, &shared).unwrap(),
            b"+Background saving scheduled\r\n"
        );
    }
    drop(batch);
    completions.recv_timeout(OWNER_TIMEOUT).unwrap();
    snapshot_idle(&shared.persistence);
    assert!(completions.try_recv().is_err());
    assert!(directory.0.join("owner.rdb").is_file());

    let batch = Batch::enter();
    background_save(&db, &shared).unwrap();
    shared.persistence.request_stop();
    shared.persistence.join().unwrap();
    drop(batch);
    shared.persistence.join().unwrap();
    assert_eq!(*shared.persistence.background.lock().unwrap(), 0);
    assert!(completions.try_recv().is_err());
    assert!(!shared.persistence.state.lock().unwrap().saving);
    assert_eq!(
        background_save(&db, &shared).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
}

#[test]
fn background_drop_recovers_poison_during_unwind_without_clearing_it() {
    let owner = Arc::<Persistence>::default();
    *owner.background.lock().unwrap() = 1;
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _running = Background(owner.clone());
        let _counter = owner.background.lock().unwrap();
        panic!("poison snapshot background counter");
    }));
    assert!(panic.is_err());
    assert!(owner.background.is_poisoned());
    assert_eq!(*owner.background.lock().unwrap_err().into_inner(), 0);
    assert!(owner.background.lock().is_err());
    owner.join().unwrap();
}
