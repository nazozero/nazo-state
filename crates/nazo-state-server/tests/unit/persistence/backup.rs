use super::*;

fn command(shared: &Waiters, db: &impl Engine, sub: &[u8], ver: RespVersion) -> Vec<u8> {
    let mut out = Vec::new();
    assert!(
        shared
            .persistence
            .command(db, shared, Args::Borrowed(&[b"BACKUP", sub]), ver, &mut out)
            .unwrap()
    );
    out
}

#[test]
fn sealed_backup_restores_the_seal_boundary() {
    for ver in [RespVersion::Resp2, RespVersion::Resp3] {
        let root = Directory::new();
        let shared = Waiters::default();
        let db = Memory::default();
        let mut options = Options {
            directory: root.0.clone(),
            ..Options::default()
        };
        options
            .set(b"backupdirname", b"images", false)
            .unwrap()
            .unwrap();
        shared.persistence.configure(options.clone());
        let run = |sub: &[u8]| command(&shared, &db, sub, ver);
        let header = match ver {
            RespVersion::Resp2 => b"*8\r\n",
            RespVersion::Resp3 => b"%4\r\n",
        };
        assert!(run(b"STATUS").starts_with(header));
        assert_eq!(run(b"LIST"), b"*0\r\n");
        assert!(run(b"SEAL").starts_with(b"-ERR No backup ready"));
        let large = vec![3; 100_000];
        Engine::put(&db, b"blob", &encode_string(&large), None).unwrap();
        assert_eq!(run(b"START"), resp::OK);
        assert!(run(b"LIST").starts_with(b"*1\r\n"));
        assert!(run(b"START").starts_with(b"-ERR A backup is already"));
        assert!(run(b"CLEANUP").starts_with(b"-ERR Backup is in progress"));
        let dir = root.0.join("images");
        assert_eq!(
            fs::read(dir.join("base.rdb")).unwrap(),
            snapshot(&db).unwrap()
        );
        Engine::put(&db, b"point", &encode_string(b"seal"), None).unwrap();
        assert_eq!(run(b"SEAL"), resp::OK);
        assert!(run(b"LIST").starts_with(b"*3\r\n"));
        assert!(run(b"START").starts_with(b"-ERR A sealed"));
        assert!(run(b"ABORT").starts_with(b"-ERR No backup"));
        Engine::put(&db, b"point", &encode_string(b"later"), None).unwrap();
        options.directory = dir.clone();
        options.filename = "final.rdb".into();
        let restored = Memory::default();
        recover(&restored, &shared, &options).unwrap();
        Engine::get(&restored, b"point", |raw| {
            assert_eq!(decode_string(raw.unwrap()).unwrap(), b"seal")
        })
        .unwrap();
        Engine::get(&restored, b"blob", |raw| {
            assert_eq!(decode_string(raw.unwrap()).unwrap(), large)
        })
        .unwrap();
        fs::write(dir.join("foreign"), b"kept").unwrap();
        assert_eq!(run(b"CLEANUP"), resp::OK);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(run(b"START").starts_with(b"-ERR Backup directory"));
        assert_eq!(fs::read(dir.join("foreign")).unwrap(), b"kept");
    }
}

#[test]
fn backup_abort_and_failed_seal_preserve_unowned_files() {
    let root = Directory::new();
    let shared = Waiters::default();
    let db = Memory::default();
    let mut options = Options {
        directory: root.0.clone(),
        ..Options::default()
    };
    for name in [b"..".as_slice(), b".", b"../target", b"/tmp", b"x\\y", b""] {
        assert!(options.set(b"backupdirname", name, false).unwrap().is_err());
    }
    assert!(
        options
            .set(b"backupdirname", b"dir", true)
            .unwrap()
            .is_err()
    );
    shared.persistence.configure(options);
    let run = |sub: &[u8]| command(&shared, &db, sub, RespVersion::Resp2);
    assert_eq!(run(b"START"), resp::OK);
    assert_eq!(run(b"ABORT"), resp::OK);
    assert!(String::from_utf8_lossy(&run(b"STATUS")).contains("aborted by user"));
    assert_eq!(run(b"START"), resp::OK);
    let dir = root.0.join("backupdir");
    fs::write(dir.join("final.rdb"), b"foreign").unwrap();
    assert!(run(b"SEAL").starts_with(b"-ERR"));
    assert!(String::from_utf8_lossy(&run(b"STATUS")).contains("failed"));
    assert_eq!(run(b"CLEANUP"), resp::OK);
    assert_eq!(fs::read(dir.join("final.rdb")).unwrap(), b"foreign");
    assert!(!dir.join("base.rdb").exists());
}

#[cfg(unix)]
#[test]
fn backup_refuses_symlinked_directory() {
    let root = Directory::new();
    let other = Directory::new();
    std::os::unix::fs::symlink(&other.0, root.0.join("backupdir")).unwrap();
    let shared = Waiters::default();
    shared.persistence.configure(Options {
        directory: root.0.clone(),
        ..Options::default()
    });
    assert!(
        command(&shared, &Memory::default(), b"START", RespVersion::Resp2).starts_with(b"-ERR")
    );
    assert!(fs::read_dir(&other.0).unwrap().next().is_none());
}

#[test]
fn runtime_ttl_expires_sealed_files_without_command_traffic() {
    let root = Directory::new();
    let shared = Waiters::default();
    let db = Memory::default();
    let mut options = Options {
        directory: root.0.clone(),
        ..Options::default()
    };
    shared.persistence.configure(options.clone());
    let run = |sub: &[u8]| command(&shared, &db, sub, RespVersion::Resp2);
    assert_eq!(run(b"START"), resp::OK);
    assert_eq!(run(b"SEAL"), resp::OK);
    let dir = root.0.join("backupdir");
    fs::write(dir.join("foreign"), b"kept").unwrap();
    options
        .set(b"backup-sealed-ttl", b"1", true)
        .unwrap()
        .unwrap();
    shared.persistence.configure(options);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while dir.join("base.rdb").exists() {
        assert!(std::time::Instant::now() < limit);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(run(b"LIST"), b"*0\r\n");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn replacing_a_backup_file_neither_seals_it_nor_deletes_it() {
    let root = Directory::new();
    let shared = Waiters::default();
    shared.persistence.configure(Options {
        directory: root.0.clone(),
        ..Options::default()
    });
    let db = Memory::default();
    let run = |sub: &[u8]| command(&shared, &db, sub, RespVersion::Resp2);
    let dir = root.0.join("backupdir");
    assert_eq!(run(b"START"), resp::OK);
    let base = dir.join("base.rdb");
    fs::rename(&base, root.0.join("saved-base")).unwrap();
    fs::write(&base, b"foreign").unwrap();
    assert!(run(b"SEAL").starts_with(b"-ERR Backup base"));
    assert!(!dir.join("backup.manifest").exists());
    assert_eq!(run(b"CLEANUP"), resp::OK);
    assert_eq!(fs::read(&base).unwrap(), b"foreign");
    fs::remove_file(base).unwrap();
    assert_eq!(run(b"START"), resp::OK);
    assert_eq!(run(b"SEAL"), resp::OK);
    let final_image = dir.join("final.rdb");
    fs::rename(&final_image, root.0.join("saved-final")).unwrap();
    fs::write(&final_image, b"unrelated").unwrap();
    assert_eq!(run(b"CLEANUP"), resp::OK);
    assert_eq!(fs::read(final_image).unwrap(), b"unrelated");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn multi_chunk_backup_matches_snapshot_and_propagates_write_errors() {
    let db = Memory::default();
    let bytes = vec![7; 128 * 1024];
    let value = encode_string(&bytes);
    for i in 0..19_u8 {
        Engine::put(&db, &[b'k', i], &value, None).unwrap();
    }
    let expected = snapshot(&db).unwrap();
    let mut bytes = Vec::new();
    crate::rdb::write_snapshot(&db, &mut bytes).unwrap();
    assert_eq!(bytes, expected);
    let mut short = [0u8; 256];
    let error = crate::rdb::write_snapshot(&db, &mut short.as_mut_slice()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
    assert_eq!(snapshot(&db).unwrap(), expected);
}
