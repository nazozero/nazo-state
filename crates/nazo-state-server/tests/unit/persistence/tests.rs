mod backup;
use super::*;
use crate::engine::{Memory, Persisted};
use nazo_state::native::{decode_string, encode_string};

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
}

#[test]
fn reject_inconsistent_native_wal_options() {
    for (flag, value, dir) in [
        ("--appendonly", "no", true),
        ("--appendonly", "yes", false),
        ("--appendfsync", "no", false),
        ("--ack-after-write", "yes", false),
        ("--appendfsync", "write", true),
        ("--ack-after-write", "maybe", true),
    ] {
        let mut args = vec![flag.into(), value.into()];
        assert!(
            arguments(&mut args)
                .and_then(|mut o| o.resolve(dir.then(|| "db".into())))
                .is_err()
        );
    }
}

#[test]
fn wal_defaults_and_overrides_report_the_effective_policy() {
    let persistence = Arc::new(Persistence::default());
    for (flags, policy, ack) in [
        ("", "everysec", "no"),
        ("--appendonly yes", "everysec", "no"),
        ("--appendfsync everysec", "everysec", "no"),
        ("--ack-after-write yes", "everysec", "yes"),
        ("--appendfsync no", "no", "yes"),
        ("--appendfsync no --ack-after-write no", "no", "no"),
        ("--appendfsync always --ack-after-write no", "always", "yes"),
    ] {
        let mut args = flags.split_whitespace().map(OsString::from).collect();
        let mut options = arguments(&mut args).unwrap();
        options.resolve(Some("db".into())).unwrap();
        persistence.configure(options);
        let rows = persistence.config_rows();
        assert!(rows.contains(&(b"appendfsync", policy.into())), "{flags}");
        assert!(rows.contains(&(b"ack-after-write", ack.into())), "{flags}");
    }
}

fn native_recovery<const SYNC: bool>() {
    let directory = Directory::new();
    let native = directory.0.join("native");
    {
        let db = Persisted::<SYNC>::open(native.clone()).unwrap();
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
    let mut options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let shared = Waiters::default();
    let db = Persisted::<SYNC>::open(native).unwrap();
    db.with_engine(|db| {
        recover(db, &shared, &options).unwrap();
        options.filename = "appendonlydir".into();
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

fn shutdown_before_group_submission<const SYNC: bool>() -> io::Result<()> {
    let directory = Directory::new();
    let path = directory.0.join("native");
    let value = encode_string(b"admitted");
    {
        let owner = Persisted::<SYNC>::open(path.clone())?;
        let wal = path.join("state.wal");
        let before = fs::metadata(&wal)?.len();
        owner.with_engine(|db| {
            // Quiescing excludes new commands. The reactor may still own the
            // ticket of a completed command until it submits its group.
            let (result, ticket, control) = db.turn_group(
                &mut (),
                |_| db.put(b"k", &value, None),
                |_, _| unreachable!(),
            );
            result?;
            assert!(ticket != 0 && !control);
            let shared = Waiters::default();
            shared.persistence.shutdown(db, &shared, false, false)
        })?;
        // Check the barrier itself before the WAL worker shuts down.
        assert!(fs::metadata(wal)?.len() > before);
    }
    let reopened = Persisted::<SYNC>::open(path)?;
    reopened.with_engine(|db| db.get(b"k", |raw| assert_eq!(raw, Some(value.as_ref()))))
}

#[test]
fn buffered_shutdown_covers_unsubmitted_group() -> io::Result<()> {
    shutdown_before_group_submission::<false>()
}

#[test]
fn synchronous_shutdown_covers_unsubmitted_group() -> io::Result<()> {
    shutdown_before_group_submission::<true>()
}

#[test]
fn projected_native_engine_survives_callback_unwind_and_reopens() {
    fn check<const SYNC: bool>() {
        let directory = Directory::new();
        let native = directory.0.join("native");
        {
            let owner = Persisted::<SYNC>::open(native.clone()).unwrap();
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
        let owner = Persisted::<SYNC>::open(native).unwrap();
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
fn save_owns_the_snapshot_until_publication_and_releases_it_on_error() {
    fn run(shared: &Waiters, db: &impl Engine, name: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        assert!(
            shared
                .persistence
                .command(db, Args::Borrowed(&[name]), RespVersion::Resp2, &mut out,)
                .unwrap()
        );
        out
    }

    struct Capture<'a> {
        store: Memory,
        shared: &'a Waiters,
    }
    impl Engine for Capture<'_> {
        fn command_scope<R>(
            &self,
            capture: impl FnOnce(
                &dyn nazo_state::TransactionRead,
            )
                -> io::Result<(Vec<(Vec<u8>, nazo_state::TransactionEdit)>, R)>,
        ) -> io::Result<R> {
            let image = Engine::command_scope(&self.store, capture)?;
            // Another reactor can write after capture, before the old image is published.
            Engine::put(&self.store, b"k", &encode_string(b"new"), None)?;
            for name in [b"SAVE".as_slice(), b"BGSAVE"] {
                assert_eq!(
                    run(self.shared, &self.store, name),
                    b"-ERR Save already in progress\r\n"
                );
            }
            Ok(image)
        }
        fn get<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
            Engine::get(&self.store, key, read)
        }
        crate::test_engine::forward_mutations_and_reads!(store);
    }

    let dir = Directory::new();
    let shared = Waiters::default();
    let db = Capture {
        store: Memory::default(),
        shared: &shared,
    };
    let options = Options {
        directory: dir.0.clone(),
        ..Options::default()
    };
    shared.persistence.configure(options.clone());
    let path = dir.0.join(&options.filename);
    fs::create_dir(&path).unwrap();
    assert_eq!(run(&shared, &db.store, b"SAVE"), b"-ERR\r\n");
    fs::remove_dir(&path).unwrap();
    assert_eq!(run(&shared, &db, b"SAVE"), resp::OK);
    assert_eq!(run(&shared, &db.store, b"SAVE"), resp::OK);
    let restored = Memory::default();
    recover(&restored, &shared, &options).unwrap();
    Engine::get(&restored, b"k", |raw| {
        assert_eq!(decode_string(raw.unwrap()).unwrap(), b"new")
    })
    .unwrap();
}

#[cfg(any(feature = "replication", feature = "lua"))]
#[test]
fn exec_rejects_save_and_defers_bgsave_until_later_writes_commit() {
    use crate::transaction::test_support;
    let directory = Directory::new();
    let options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let shared = Arc::new(Waiters::default());
    let db = Arc::new(Memory::default());
    shared.persistence.configure(options.clone());
    bind(&db, &shared).unwrap();
    let mut session = test_support::session(&shared);
    let mut run = |args: &[&[u8]]| {
        let mut out = Vec::new();
        test_support::command(&*db, &mut session, &shared, args, &mut out).unwrap();
        out
    };
    assert_eq!(run(&[b"MULTI"]), resp::OK);
    assert_eq!(
        run(&[b"sAvE"]),
        b"-ERR Command not allowed inside a transaction\r\n"
    );
    assert_eq!(run(&[b"DISCARD"]), resp::OK);
    assert_eq!(run(&[b"MULTI"]), resp::OK);
    assert_eq!(run(&[b"bGsAvE"]), b"+QUEUED\r\n");
    assert_eq!(run(&[b"SET", b"later", b"v"]), b"+QUEUED\r\n");
    assert_eq!(
        run(&[b"EXEC"]),
        b"*2\r\n+Background saving scheduled\r\n+OK\r\n"
    );

    let owner = &shared.persistence;
    let (active, _) = owner
        .background_done
        .wait_timeout_while(
            owner.background.lock().unwrap(),
            std::time::Duration::from_secs(5),
            |jobs| *jobs != 0,
        )
        .unwrap();
    assert_eq!(*active, 0);
    drop(active);
    let restored = Memory::default();
    recover(&restored, &shared, &options).unwrap();
    assert!(Engine::contains_key(&restored, b"later").unwrap());
}

#[test]
fn memory_recovery_rejects_a_directory_at_the_optional_snapshot_path() {
    let directory = Directory::new();
    let options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let db = Memory::default();
    let shared = Waiters::default();
    recover(&db, &shared, &options).unwrap();
    fs::create_dir(directory.0.join(&options.filename)).unwrap();
    assert_eq!(
        recover(&db, &shared, &options).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}

#[cfg(unix)]
#[test]
fn memory_recovery_follows_snapshot_links_and_reports_lookup_errors() {
    use std::os::unix::fs::symlink;

    let directory = Directory::new();
    let mut options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let db = Memory::default();
    let shared = Waiters::default();
    symlink("target.rdb", directory.0.join(&options.filename)).unwrap();
    assert_eq!(
        recover(&db, &shared, &options).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    let target = directory.0.join("target.rdb");
    fs::write(&target, snapshot(&db).unwrap()).unwrap();
    Engine::put(&db, b"later", &encode_string(b"value"), None).unwrap();
    recover(&db, &shared, &options).unwrap();
    assert!(!Engine::contains_key(&db, b"later").unwrap());
    options.directory = target;
    assert_eq!(
        recover(&db, &shared, &options).unwrap_err().kind(),
        io::ErrorKind::NotADirectory
    );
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
