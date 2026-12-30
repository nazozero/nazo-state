use super::*;

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "nazo-fixed-{}-{name}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join(DIR)).unwrap();
    fs::write(dir.join(DIR).join("owner"), ROOT).unwrap();
    dir
}
fn data(path: &Path, payload: &[u8]) -> u64 {
    let mut f = Journal::new_generation(path).unwrap();
    write_frame::<true>(&mut f, payload).unwrap();
    f.stream_position().unwrap()
}
fn replay(dir: &Path) -> io::Result<Vec<Vec<u8>>> {
    let mut rows = vec![];
    Journal::open(dir, |row| {
        rows.push(row.to_vec());
        Ok(())
    })?;
    Ok(rows)
}
#[test]
fn missing_or_unknown_root_never_initializes_a_fresh_store() {
    let d = fixture("missing");
    assert!(replay(&d).is_err());
    let path = d.join(WAL_NAME);
    assert!(!path.exists());
    fs::write(&path, b"OBSOLETE").unwrap();
    assert!(replay(&d).is_err());
    assert_eq!(fs::read(path).unwrap(), b"OBSOLETE");
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn unavailable_generation_directory_cannot_create_a_new_wal() {
    let dir = fixture("unavailable");
    fs::rename(dir.join(DIR), dir.join("offline")).unwrap();
    std::os::unix::fs::symlink("missing", dir.join(DIR)).unwrap();
    assert_eq!(replay(&dir).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(!dir.join(WAL_NAME).exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn intent_with_empty_successor_and_torn_active_tail() {
    for tail in [false, true] {
        let d = fixture("intent");
        let original = d.join(WAL_NAME);
        data(&original, b"old");
        prepare(&d).unwrap();
        let active = wal(&d, 2);
        if tail {
            data(&active, b"next");
            OpenOptions::new()
                .append(true)
                .open(&active)
                .unwrap()
                .write_all(b"torn")
                .unwrap();
        } else {
            Journal::new_generation(&active).unwrap();
            OpenOptions::new()
                .append(true)
                .open(original)
                .unwrap()
                .write_all(b"torn")
                .unwrap();
        }
        Root {
            snapshot: 0,
            length: 0,
            previous: 1,
            active: 2,
            start: HEADER,
        }
        .publish(&d)
        .unwrap();
        let mut expected = vec![b"old".to_vec()];
        if tail {
            expected.push(b"next".to_vec());
        }
        assert_eq!(replay(&d).unwrap(), expected);
        if !tail {
            let mut next = OpenOptions::new().append(true).open(&active).unwrap();
            write_frame::<true>(&mut next, b"after").unwrap();
            expected.push(b"after".to_vec());
        }
        assert_eq!(replay(&d).unwrap(), expected);
        fs::remove_dir_all(d).unwrap();
    }
}
#[test]
fn retry_offset_must_be_a_frame_boundary_and_root_is_not_overwritten_on_error() {
    let d = fixture("offset");
    let length = data(&snapshot(&d, 2), b"snapshot");
    let start = data(&wal(&d, 2), b"covered");
    let mut f = OpenOptions::new().append(true).open(wal(&d, 2)).unwrap();
    write_frame::<true>(&mut f, b"suffix").unwrap();
    let root = Root {
        snapshot: 2,
        length,
        previous: 0,
        active: 2,
        start,
    };
    Root {
        start: start - 1,
        ..root
    }
    .publish(&d)
    .unwrap();
    let file = d.join(WAL_NAME);
    let mut bytes = fs::read(&file).unwrap();
    assert!(replay(&d).is_err());
    assert_eq!(fs::read(&file).unwrap(), bytes);
    bytes[12] ^= 1;
    fs::write(&file, bytes).unwrap();
    assert!(replay(&d).is_err());
    root.publish(&d).unwrap();
    assert!(
        scan(
            &mut File::open(&file).unwrap(),
            52,
            &mut |_, _, _, _| Ok(())
        )
        .is_err()
    );
    assert_eq!(
        replay(&d).unwrap(),
        [b"snapshot".to_vec(), b"suffix".to_vec()]
    );
    fs::remove_dir_all(d).unwrap();
}

type StageHook = Box<dyn FnMut(&str) -> io::Result<()>>;

std::thread_local! {
    static STAGE_HOOK: std::cell::RefCell<Option<StageHook>> = std::cell::RefCell::new(None);
}

pub(crate) fn with_stage_hook<R>(
    hook: impl FnMut(&str) -> io::Result<()> + 'static,
    f: impl FnOnce() -> R,
) -> R {
    STAGE_HOOK.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            STAGE_HOOK.with(|slot| *slot.borrow_mut() = None);
        }
    }
    let _reset = Reset;
    f()
}

pub(crate) fn at(stage: &str) -> io::Result<()> {
    STAGE_HOOK.with(|slot| {
        if let Some(hook) = slot.borrow_mut().as_mut() {
            hook(stage)
        } else {
            Ok(())
        }
    })?;
    if std::env::var_os("NAZO_TEST_FIXED_KILL").is_some_and(|v| v == stage) {
        #[cfg(windows)]
        std::process::exit(137);
        #[cfg(unix)]
        std::process::Command::new("kill")
            .args(["-KILL", &std::process::id().to_string()])
            .status()?;
        #[cfg(unix)]
        panic!("SIGKILL did not terminate child");
    }
    Ok(())
}

#[test]
fn fixed_publication_crash_matrix() -> io::Result<()> {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    if let Some(path) = std::env::var_os("NAZO_TEST_FIXED_CHILD") {
        let wal =
            crate::commit::Committer::<false>::new(Journal::open(Path::new(&path), |_| Ok(()))?);
        wal.append(b"prior".to_vec())?;
        wal.sync_dirty()?;
        let (mut plan, input, mut out) = wal.fixed_plan()?;
        let (end, _, _) = wal.seal(&mut plan)?;
        wal.append(b"later".to_vec())?;
        wal.sync_dirty()?;
        write_frame::<false>(&mut out, b"prior")?;
        at("projecting")?;
        let retiring = matches!(
            std::env::var("NAZO_TEST_FIXED_KILL").unwrap().as_str(),
            "closing" | "discarding"
        );
        drop(input);
        if retiring {
            // A sparse, already sealed WAL exercises the large-file threshold.
            OpenOptions::new()
                .write(true)
                .open(self::wal(Path::new(&path), 1))?
                .set_len(64 << 20)?;
        }
        plan.publish(end, out)?.retire();
        if retiring {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        panic!("missed injection");
    }
    for point in [
        "prebuilt",
        "intent",
        "exchanged",
        "projecting",
        "synced",
        "renamed",
        "published",
        "retired",
        "closing",
        #[cfg(target_os = "linux")]
        "discarding",
    ] {
        let d = fixture(point);
        fs::remove_file(d.join(DIR).join("owner"))?;
        fs::remove_dir(d.join(DIR))?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .arg("fixed_publication_crash_matrix")
            .env("NAZO_TEST_FIXED_CHILD", &d)
            .env("NAZO_TEST_FIXED_KILL", point)
            .status()?;
        #[cfg(windows)]
        assert_eq!(status.code(), Some(137));
        #[cfg(unix)]
        assert_eq!(status.signal(), Some(9), "{point} {d:?}");
        let mut expected = vec![b"prior".to_vec()];
        if !matches!(point, "prebuilt" | "intent" | "exchanged") {
            expected.push(b"later".to_vec());
        }
        assert_eq!(replay(&d)?, expected, "{point} {d:?}");
        assert_eq!(replay(&d)?, expected);
        fs::remove_dir_all(d)?;
    }
    Ok(())
}

static CLOSING: std::sync::OnceLock<std::sync::mpsc::Sender<std::thread::Thread>> =
    std::sync::OnceLock::new();

pub(crate) fn before_close(files: &[Option<File>; 2]) {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(not(unix))]
    let _ = files;
    if let Some(sender) = CLOSING.get() {
        #[cfg(unix)]
        assert!(
            files
                .iter()
                .all(|f| f.as_ref().unwrap().metadata().unwrap().nlink() == 0)
        );
        sender.send(std::thread::current()).unwrap();
        std::thread::park_timeout(std::time::Duration::from_secs(10));
    }
    at("closing").unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn one_background_generation_and_synchronous_overflow() -> io::Result<()> {
    // Isolate the process-wide permit and the test barrier from other tests.
    if std::env::var_os("NAZO_TEST_RETIRE_CHILD").is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe()?)
                .arg("one_background_generation_and_synchronous_overflow")
                .env("NAZO_TEST_RETIRE_CHILD", "1")
                .status()?
                .success()
        );
        return Ok(());
    }
    let d = fixture("close");
    fs::remove_file(d.join(DIR).join("owner"))?;
    fs::remove_dir(d.join(DIR))?;
    let wal = crate::commit::Committer::<false>::new(Journal::open(&d, |_| Ok(()))?);
    let checkpoint = |id| -> io::Result<()> {
        let (mut plan, input, mut out) = wal.fixed_plan()?;
        let (end, _, _) = wal.seal(&mut plan)?;
        drop(input);
        write_frame::<false>(&mut out, b"image")?;
        let log = self::wal(&d, id);
        let image = snapshot(&d, id);
        if id > 1 {
            assert!(image.exists());
            OpenOptions::new()
                .write(true)
                .open(&log)?
                .set_len(64 << 20)?;
        }
        plan.publish(end, out)?.retire();
        assert!(!log.exists() && !image.exists());
        Ok(())
    };
    checkpoint(1)?;
    let (tx, rx) = std::sync::mpsc::channel();
    CLOSING.set(tx).unwrap();
    checkpoint(2)?;
    let closer = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    checkpoint(3)?;
    let deleted = || {
        fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|e| fs::read_link(e.path()).ok())
            .filter(|p| p.starts_with(&d) && p.to_string_lossy().ends_with(" (deleted)"))
            .count()
    };
    assert_eq!(deleted(), 2);
    closer.unpark();
    for _ in 0..1000 {
        if deleted() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(deleted(), 0);
    drop(wal);
    assert_eq!(replay(&d)?, [b"image".to_vec()]);
    fs::remove_dir_all(d)
}
