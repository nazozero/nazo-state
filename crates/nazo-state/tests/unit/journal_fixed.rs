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
fn intent_with_empty_successor_and_torn_active_tail() {
    for tail in [false, true] {
        let d = fixture("intent");
        data(&wal(&d, 1), b"old");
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
        assert_eq!(replay(&d).unwrap(), expected);
        fs::remove_dir_all(d).unwrap();
    }
}
#[test]
fn retry_offset_must_be_a_frame_boundary_and_root_is_not_overwritten_on_error() {
    let d = fixture("offset");
    let length = data(&snapshot(&d, 1), b"snapshot");
    let start = data(&wal(&d, 2), b"covered");
    let mut f = OpenOptions::new().append(true).open(wal(&d, 2)).unwrap();
    write_frame::<true>(&mut f, b"suffix").unwrap();
    let root = Root {
        snapshot: 1,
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

pub(crate) fn at(stage: &str) -> io::Result<()> {
    if std::env::var_os("NAZO_TEST_FIXED_KILL").is_some_and(|v| v == stage) {
        std::process::Command::new("kill")
            .args(["-KILL", &std::process::id().to_string()])
            .status()?;
        panic!("SIGKILL did not terminate child");
    }
    Ok(())
}

#[test]
fn fixed_publication_crash_matrix() -> io::Result<()> {
    use std::os::unix::process::ExitStatusExt;
    if let Some(path) = std::env::var_os("NAZO_TEST_FIXED_CHILD") {
        let wal =
            crate::commit::Committer::<false>::new(Journal::open(Path::new(&path), |_| Ok(()))?);
        wal.append(b"prior".to_vec())?;
        wal.sync_dirty()?;
        let (mut plan, input, mut out) = wal.fixed_plan()?;
        let (end, _) = wal.seal(&mut plan)?;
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
        plan.publish(end, out)?;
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
        "discarding",
    ] {
        let d = fixture(point);
        fs::remove_dir(d.join(DIR))?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .arg("fixed_publication_crash_matrix")
            .env("NAZO_TEST_FIXED_CHILD", &d)
            .env("NAZO_TEST_FIXED_KILL", point)
            .status()?;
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
    use std::os::unix::fs::MetadataExt;
    if let Some(sender) = CLOSING.get() {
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
    fs::remove_dir(d.join(DIR))?;
    let wal = crate::commit::Committer::<false>::new(Journal::open(&d, |_| Ok(()))?);
    let checkpoint = |id| -> io::Result<()> {
        let (mut plan, input, mut out) = wal.fixed_plan()?;
        let (end, _) = wal.seal(&mut plan)?;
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
        plan.publish(end, out)?;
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
