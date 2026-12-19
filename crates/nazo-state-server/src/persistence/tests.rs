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
                .and_then(|mut o| o.resolve(dir.then(|| "db".into()), None))
                .is_err()
        );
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
    let options = Options {
        directory: directory.0.clone(),
        ..Options::default()
    };
    let shared = Waiters::default();
    let db = Persisted::<SYNC>::open(native).unwrap();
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
