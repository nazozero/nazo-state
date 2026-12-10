use super::*;
use crate::transaction::test_support::{RejectScope, command, session};
use nazo_state::{
    ByteStore,
    native::{decode_string, encode_string},
};
use std::{cell::Cell, collections::BTreeMap};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-exec-aof-{}",
            crate::replication::primary::id()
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
fn files(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(directory.join("appendonlydir")) {
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_file() {
                files.insert(path.clone(), fs::read(path).unwrap());
            }
        }
    }
    files
}
fn setup(db: &ByteStore, waiters: &Waiters, directory: &Path, enabled: bool) {
    Engine::put(db, b"counter", &encode_string(b"0"), None).unwrap();
    let mut options = waiters.persistence.options();
    options.directory = directory.to_path_buf();
    options.appendonly = enabled;
    options.fsync = Fsync::No;
    waiters.primary.persistence(waiters.persistence.clone());
    waiters.persistence.configure(options, db, waiters).unwrap();
}
fn queue(
    db: &impl Engine,
    session: &mut crate::session::Session,
    waiters: &Waiters,
    toggles: &[bool],
) {
    let mut out = Vec::new();
    command(db, session, waiters, &[b"MULTI"], &mut out).unwrap();
    for &enabled in toggles {
        command(db, session, waiters, &[b"INCR", b"counter"], &mut out).unwrap();
        command(
            db,
            session,
            waiters,
            &[
                b"CONFIG",
                b"SET",
                b"appendonly",
                if enabled { b"yes" } else { b"no" },
            ],
            &mut out,
        )
        .unwrap();
    }
    command(db, session, waiters, &[b"INCR", b"counter"], &mut out).unwrap();
}
fn counter(db: &ByteStore) -> Option<Vec<u8>> {
    Engine::get(db, b"counter", |value| {
        value.map(|value| decode_string(value).unwrap().to_vec())
    })
    .unwrap()
}

#[test]
fn exec_aof_native_failure_retains_the_previous_recovery_root() {
    for (initial, toggles) in [
        (false, &[true][..]),
        (true, &[false][..]),
        (true, &[false, true][..]),
        (false, &[true, false][..]),
    ] {
        let directory = Directory::new();
        let db = ByteStore::new(4);
        let waiters = Waiters::default();
        setup(&db, &waiters, &directory.0, initial);
        let previous = files(&directory.0);
        let checked = Cell::new(false);
        let before_commit = || {
            let current = files(&directory.0);
            for (path, bytes) in &previous {
                assert_eq!(current.get(path), Some(bytes));
            }
            let final_enabled = *toggles.last().unwrap();
            assert_eq!(waiters.persistence.enabled(), final_enabled);
            assert_eq!(
                waiters.persistence.options.lock().unwrap().appendonly,
                initial
            );
            if final_enabled {
                assert!(!waiters.persistence.acknowledged(0));
                assert_eq!(current.len(), previous.len() + 2);
            } else {
                assert_eq!(current, previous);
            }
            checked.set(true);
            Err(io::Error::other("rejected native WAL commit"))
        };
        let guarded = RejectScope {
            inner: &db,
            before_commit: &before_commit,
        };
        let mut session = session(&waiters);
        queue(&guarded, &mut session, &waiters, toggles);
        let mut out = b"+previous pipeline response\r\n".to_vec();
        let error = command(&guarded, &mut session, &waiters, &[b"EXEC"], &mut out).unwrap_err();
        assert_eq!(error.to_string(), "rejected native WAL commit");
        assert!(checked.get());
        assert_eq!(out, b"+previous pipeline response\r\n");
        assert_eq!(counter(&db).as_deref(), Some(b"0".as_slice()));
        assert_eq!(waiters.persistence.enabled(), initial);
        assert_eq!(files(&directory.0), previous);
        assert!(waiters.persistence.health().is_ok());
    }
}

#[test]
fn exec_aof_restart_snapshots_final_values_without_replaying_its_effects() {
    for (initial, toggles) in [
        (false, &[true][..]),
        (true, &[true][..]),
        (true, &[false][..]),
        (true, &[false, true][..]),
        (false, &[true, false][..]),
        (true, &[false, true, false][..]),
        (false, &[true, false, true][..]),
    ] {
        let directory = Directory::new();
        let db = ByteStore::new(4);
        let waiters = Waiters::default();
        setup(&db, &waiters, &directory.0, initial);
        let mut session = session(&waiters);
        queue(&db, &mut session, &waiters, toggles);
        command(&db, &mut session, &waiters, &[b"EXEC"], &mut Vec::new()).unwrap();
        if let Some(mut history) = waiters.primary.lock_if_active() {
            waiters.primary.capture(&mut history, &db);
        }
        waiters.persistence.health().unwrap();
        let live = (toggles.len() + 1).to_string().into_bytes();
        assert_eq!(counter(&db), Some(live.clone()));
        let enabled = *toggles.last().unwrap();
        assert_eq!(waiters.persistence.enabled(), enabled);
        if !initial && !enabled {
            assert!(files(&directory.0).is_empty());
        }
        let mut options = waiters.persistence.options();
        options.appendonly = true;
        let recovered = ByteStore::new(4);
        let recovery = Waiters::default();
        journal::recover(&recovered, &recovery, &options).unwrap();
        let expected = if enabled {
            Some(live)
        } else if initial {
            Some(b"0".to_vec())
        } else {
            None
        };
        assert_eq!(
            counter(&recovered),
            expected,
            "initial={initial}, toggles={toggles:?}"
        );
    }
}

#[test]
fn exec_aof_manifest_failure_withholds_success_after_native_commit() {
    let directory = Directory::new();
    let db = ByteStore::new(4);
    let waiters = Waiters::default();
    setup(&db, &waiters, &directory.0, false);
    let manifest = directory.0.join("appendonlydir/appendonly.aof.manifest");
    let before_commit = || {
        assert!(!manifest.exists());
        fs::create_dir(&manifest)
    };
    let guarded = RejectScope {
        inner: &db,
        before_commit: &before_commit,
    };
    let mut session = session(&waiters);
    queue(&guarded, &mut session, &waiters, &[true]);
    let mut out = b"+previous pipeline response\r\n".to_vec();
    assert!(command(&guarded, &mut session, &waiters, &[b"EXEC"], &mut out).is_err());
    assert_eq!(out, b"+previous pipeline response\r\n");
    assert_eq!(counter(&db).as_deref(), Some(b"2".as_slice()));
    assert!(manifest.is_dir());
    assert_eq!(files(&directory.0).len(), 2);
    assert!(waiters.persistence.health().is_err());
}

#[test]
fn exec_aof_enable_preserves_backup_effects_and_stop_invalidates_the_backup() {
    for initial in [false, true] {
        let directory = Directory::new();
        let db = ByteStore::new(4);
        let waiters = Waiters::default();
        setup(&db, &waiters, &directory.0, initial);
        waiters.primary.enable(&db).unwrap();
        let backup = directory.0.join("backup.incr.aof");
        {
            let mut state = waiters.persistence.state.lock().unwrap();
            state.backup.phase = "incrementing";
            state.backup.writer = Some(File::create(&backup).unwrap());
            state.backup.writer_path = Some(backup.clone());
            waiters.persistence.note_recording(&state);
        }
        let mut session = session(&waiters);
        let toggles: &[bool] = if initial { &[false, true] } else { &[true] };
        queue(&db, &mut session, &waiters, toggles);
        command(&db, &mut session, &waiters, &[b"EXEC"], &mut Vec::new()).unwrap();
        let state = waiters.persistence.state.lock().unwrap();
        assert_eq!(fs::read(&state.aof.as_ref().unwrap().incr).unwrap(), b"");
        if initial {
            assert_eq!(state.backup.phase, "failed");
            assert_eq!(state.backup.error, "appendonly is stopped");
            assert!(!backup.exists());
        } else {
            assert_eq!(state.backup.phase, "incrementing");
            let bytes = fs::read(&backup).unwrap();
            assert_eq!(
                bytes
                    .windows(b"INCR".len())
                    .filter(|part| *part == b"INCR")
                    .count(),
                2
            );
            assert!(bytes.ends_with(b"*1\r\n$4\r\nEXEC\r\n"));
        }
    }
}
