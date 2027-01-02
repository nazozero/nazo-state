use super::*;
use crate::test_directory::Directory as TestDirectory;
use std::io::BufRead;
use std::process::{Command, Stdio};

pub(crate) type SnapshotPayload<'a> = dyn FnMut(&mut File) -> io::Result<(u64, u32)> + 'a;

pub(crate) fn write_snapshot_frame<const N: usize>(
    file: &mut File,
    payload: &mut SnapshotPayload<'_>,
    header: impl FnOnce(u64, u32) -> [u8; N],
) -> io::Result<()> {
    let position = file.stream_position()?;
    file.seek_relative(N as i64)?;
    let (length, checksum) = payload(file)?;
    file.seek(SeekFrom::Start(position))?;
    file.write_all(&header(length, checksum))?;
    // The single-file journal appends through this descriptor after publication.
    file.seek(SeekFrom::End(0))?;
    Ok(())
}

pub(crate) fn snapshot_bytes(bytes: &[u8]) -> impl FnMut(&mut File) -> io::Result<(u64, u32)> + '_ {
    |file| {
        file.write_all(bytes)?;
        Ok((bytes.len() as u64, crc32fast::hash(bytes)))
    }
}

impl Journal {
    pub(crate) fn checkpoint(&mut self, payload: &mut SnapshotPayload<'_>) -> io::Result<()> {
        self.check_healthy()?;
        self.poisoned = true;
        // Embedded callers already own an exact cut and exclude appenders.
        // Use the same intent, exchange, and publication as an online scan.
        let (mut plan, _, mut output) =
            crate::commit::seal::Plan::prepare(self.directory_path().to_owned())?;
        write_snapshot_frame(&mut output, payload, frame_header_from_parts)?;
        let end = self.end()?;
        if let Some(next) = plan.prepare_switch()? {
            self.swap_file(next).sync_data()?;
        }
        plan.publish(end, output)?.retire();
        self.poisoned = false;
        Ok(())
    }
}

impl TestDirectory {
    fn wal(&self) -> PathBuf {
        self.0.join(WAL_NAME)
    }

    fn open(&self) -> Journal {
        Journal::open(&self.0, |_| Ok(())).unwrap()
    }

    pub(crate) fn replay(&self) -> io::Result<Vec<Vec<u8>>> {
        let mut frames = Vec::new();
        let _journal = Journal::open(&self.0, |payload| {
            frames.push(payload.to_vec());
            Ok(())
        })?;
        Ok(frames)
    }
}

#[test]
fn append_replays_each_frame_including_empty_payload() {
    let dir = TestDirectory::new();
    {
        let mut journal = dir.open();
        journal.append(b"first").unwrap();
        journal.append(b"").unwrap();
        journal.append(b"last").unwrap();
    }
    assert_eq!(
        dir.replay().unwrap(),
        [b"first".to_vec(), vec![], b"last".to_vec()]
    );
}

#[test]
fn gathered_short_and_interrupted_writes_cross_frame_and_chunk_boundaries() {
    struct Short(Vec<u8>, bool);
    impl Write for Short {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let len = data.len().min(7);
            self.0.extend_from_slice(&data[..len]);
            Ok(len)
        }
        fn write_vectored(&mut self, parts: &[io::IoSlice<'_>]) -> io::Result<usize> {
            self.1 = !self.1;
            if self.1 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let bytes = parts.iter().flat_map(|p| p.iter()).take(11).copied();
            let before = self.0.len();
            self.0.extend(bytes);
            Ok(self.0.len() - before)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let payloads: Vec<_> = (0..35).map(|n| vec![n; (n % 5) as usize]).collect();
    let framed: Vec<_> = payloads.iter().map(|p| wrap_frame(p)).collect();
    let mut expected = vec![];
    for p in &payloads {
        expected.extend(frame_header(p));
        expected.extend(p);
    }
    let mut short = Short(vec![], false);
    write_framed_group(&mut short, framed.iter(), 16).unwrap();
    assert_eq!(short.0, expected);
}

#[test]
fn write_and_sync_match_wire_bytes_across_gather_boundaries() {
    let payloads = [
        0,
        1,
        SMALL_FRAME - FRAME_HEADER_LEN - 1,
        SMALL_FRAME - FRAME_HEADER_LEN,
        SMALL_FRAME - FRAME_HEADER_LEN + 1,
        2048 - FRAME_HEADER_LEN,
        2048 - FRAME_HEADER_LEN + 1,
        65536,
    ]
    .map(|len| vec![0xa5; len]);
    let frames = payloads.each_ref().map(|p| wrap_frame(p));
    let sync_dir = TestDirectory::new();
    let write_dir = TestDirectory::new();
    {
        let mut sync = sync_dir.open();
        let mut write = write_dir.open();
        sync.append_framed_gathered::<true>(frames.iter(), None)
            .unwrap();
        write
            .append_framed_gathered::<false>(frames.iter(), None)
            .unwrap();
        assert_eq!(sync.sync_count(), 1);
        assert_eq!(write.sync_count(), 0);
    }
    // Build the expected wire bytes independently of wrap_frame and seal_frame.
    let mut expected = b"NZSTLOG1".to_vec();
    for payload in &payloads {
        let length = payload.len() as u64;
        expected.extend(length.to_le_bytes());
        expected.extend((!length).to_le_bytes());
        expected.extend(crc32fast::hash(payload).to_le_bytes());
        expected.extend(payload);
    }
    for dir in [sync_dir, write_dir] {
        assert_eq!(fs::read(dir.wal()).unwrap(), expected);
        assert_eq!(dir.replay().unwrap(), payloads);
    }
}

#[test]
fn batch_keeps_frame_boundaries_and_uses_one_sync() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    let frames = [b"first".as_slice(), b"", b"last"].map(wrap_frame);
    journal
        .append_framed_gathered::<true>(frames.iter(), None)
        .unwrap();
    assert_eq!(journal.sync_count(), 1);
    drop(journal);
    assert_eq!(
        dir.replay().unwrap(),
        [b"first".to_vec(), vec![], b"last".to_vec()]
    );
}

#[test]
fn truncates_only_incomplete_tail_and_can_append_again() {
    // Every possible cut of the final frame, including its header.
    for tail_length in 1..FRAME_HEADER_LEN + 6 {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"good").unwrap();
        let valid_length = journal.file.metadata().unwrap().len();
        journal.append(b"broken").unwrap();
        journal
            .file
            .set_len(valid_length + tail_length as u64)
            .unwrap();
        journal.file.sync_all().unwrap();
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"good".to_vec()]);
        assert_eq!(fs::metadata(dir.wal()).unwrap().len(), valid_length);
        let mut journal = dir.open();
        journal.append(b"next").unwrap();
        drop(journal);
        assert_eq!(dir.replay().unwrap(), [b"good".to_vec(), b"next".to_vec()]);
    }
}

#[test]
fn rejects_complete_corrupt_frames_without_truncating() {
    for corrupt_offset in [0, 8, 16, FRAME_HEADER_LEN] {
        let dir = TestDirectory::new();
        let mut journal = dir.open();
        journal.append(b"payload").unwrap();
        drop(journal);
        let mut bytes = fs::read(dir.wal()).unwrap();
        bytes[MAGIC.len() + corrupt_offset] ^= 1;
        fs::write(dir.wal(), &bytes).unwrap();
        assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
    }
}

#[test]
fn rejects_incomplete_or_unknown_file_header() {
    let dir = TestDirectory::new();
    drop(dir.open());
    for bytes in [
        b"".as_slice(),
        &MAGIC[..7],
        b"BADMAGIC",
        b"NZSTWAL1",
        b"NZSTPAR1",
    ] {
        fs::write(dir.wal(), bytes).unwrap();
        assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(dir.wal()).unwrap(), bytes);
    }
}

#[test]
fn an_interrupted_checkpoint_body_preserves_the_published_root() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"committed").unwrap();
    let before = fs::read(dir.wal()).unwrap();
    let err = journal
        .checkpoint(&mut |file| {
            file.write_all(b"partial replacement")?;
            Err(io::Error::from(io::ErrorKind::WriteZero))
        })
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::WriteZero);
    assert!(journal.append(b"later").is_err());
    assert_eq!(fs::read(dir.wal()).unwrap(), before);
    drop(journal);
    assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
}

#[test]
fn checkpoint_replaces_history_and_preserves_directory_lock() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"old").unwrap();
    assert_eq!(
        Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    journal
        .checkpoint(&mut crate::journal::snapshot_bytes(b"snapshot"))
        .unwrap();
    assert_eq!(
        Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    journal.append(b"new").unwrap();
    drop(journal);
    assert_eq!(
        dir.replay().unwrap(),
        [b"snapshot".to_vec(), b"new".to_vec()]
    );
}

#[cfg(unix)]
#[test]
fn dropping_journal_releases_lock_with_duplicated_descriptor() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"committed").unwrap();
    // dup shares the open file description, just as a concurrent fork
    // can before exec closes inherited close-on-exec descriptors.
    let inherited = journal._lock.0.try_clone().unwrap();
    assert_eq!(
        Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    drop(journal);

    let mut frames = Vec::new();
    let journal = Journal::open(&dir.0, |payload| {
        frames.push(payload.to_vec());
        Ok(())
    })
    .unwrap();
    assert_eq!(frames, [b"committed".to_vec()]);
    drop(inherited);
    // Closing the old description cannot unlock the new writer.
    assert_eq!(
        Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    drop(journal);
    assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
}

#[test]
fn abandoned_checkpoint_does_not_replace_committed_wal() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"committed").unwrap();
    drop(journal);
    fs::write(dir.0.join(TEMP_NAME), b"incomplete checkpoint").unwrap();
    assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
    // There is no owned generation directory yet.
    assert!(dir.0.join(TEMP_NAME).is_file());
    let mut journal = dir.open();
    journal
        .checkpoint(&mut crate::journal::snapshot_bytes(b"replacement"))
        .unwrap();
    drop(journal);
    fs::write(dir.0.join(TEMP_NAME), b"next unfinished checkpoint").unwrap();
    assert_eq!(dir.replay().unwrap(), [b"replacement".to_vec()]);
    assert!(!dir.0.join(TEMP_NAME).exists());
}

#[test]
fn append_failure_poisons_the_handle() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    // A read-only descriptor makes the actual write fail without a mock I/O layer.
    journal.file = File::open(dir.wal()).unwrap();
    assert!(journal.append(b"fail").is_err());
    journal.file = OpenOptions::new().append(true).open(dir.wal()).unwrap();
    assert!(journal.append(b"must not continue").is_err());
    assert!(
        journal
            .checkpoint(&mut crate::journal::snapshot_bytes(b"must not continue"))
            .is_err()
    );
    drop(journal);
    assert!(dir.replay().unwrap().is_empty());
}

#[test]
fn checkpoint_failure_poisons_the_handle() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"committed").unwrap();
    // A directory at the temporary filename makes creation fail.
    fs::create_dir(dir.0.join(TEMP_NAME)).unwrap();
    assert!(
        journal
            .checkpoint(&mut crate::journal::snapshot_bytes(b"fail"))
            .is_err()
    );
    fs::remove_dir(dir.0.join(TEMP_NAME)).unwrap();
    assert!(journal.append(b"must not continue").is_err());
    drop(journal);
    assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
}

#[test]
fn failed_checkpoint_rename_does_not_allow_later_writes() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"committed").unwrap();
    let backup = dir.0.join("saved.wal");
    fs::rename(dir.wal(), &backup).unwrap();
    fs::create_dir(dir.wal()).unwrap();
    assert!(
        journal
            .checkpoint(&mut crate::journal::snapshot_bytes(b"fail"))
            .is_err()
    );
    fs::remove_dir(dir.wal()).unwrap();
    fs::rename(backup, dir.wal()).unwrap();
    assert!(journal.append(b"must not continue").is_err());
    drop(journal);
    assert_eq!(dir.replay().unwrap(), [b"committed".to_vec()]);
}

#[test]
fn rejected_replay_releases_lock_and_preserves_wal() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal.append(b"first").unwrap();
    drop(journal);
    let length = fs::metadata(dir.wal()).unwrap().len();
    assert!(Journal::open(&dir.0, |_| Err(io::Error::other("rejected payload"))).is_err());
    assert_eq!(fs::metadata(dir.wal()).unwrap().len(), length);
    assert_eq!(dir.replay().unwrap(), [b"first".to_vec()]);
}

#[test]
fn creates_nested_directory() {
    let dir = TestDirectory::new();
    let nested = dir.0.join("nested").join("again");
    let mut journal = Journal::open(&nested, |_| Ok(())).unwrap();
    journal.append(b"nested payload").unwrap();
    drop(journal);
    let mut seen = false;
    let _journal = Journal::open(&nested, |payload| {
        assert_eq!(payload, b"nested payload");
        seen = true;
        Ok(())
    })
    .unwrap();
    assert!(seen);
}

#[test]
#[ignore = "subprocess entrypoint for acknowledged_frames_survive_process_kill"]
fn crash_writer_subprocess() {
    let dir = PathBuf::from(std::env::var_os("NAZO_JOURNAL_CHILD_DIRECTORY").unwrap());
    let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
    for i in 0u64..64 {
        journal.append(&i.to_le_bytes()).unwrap();
    }
    println!("journal-acknowledged");
    io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}

#[test]
fn acknowledged_frames_survive_process_kill() {
    let dir = TestDirectory::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "journal::tests::crash_writer_subprocess",
            "--nocapture",
        ])
        .env("NAZO_JOURNAL_CHILD_DIRECTORY", &dir.0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        assert_ne!(output.read_line(&mut line).unwrap(), 0, "child failed");
        if line.contains("journal-acknowledged") {
            break;
        }
        line.clear();
    }
    assert_eq!(
        Journal::open(&dir.0, |_| Ok(())).err().unwrap().kind(),
        io::ErrorKind::WouldBlock
    );
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    let frames = dir.replay().unwrap();
    assert_eq!(frames.len(), 64);
    for (i, payload) in frames.iter().enumerate() {
        assert_eq!(payload, &(i as u64).to_le_bytes());
    }
}

#[test]
fn refuses_legacy_suffix_before_replaying_or_creating_the_root() {
    let dir = TestDirectory::new();
    let parts = dir.0.join(".nazo-parts");
    fs::create_dir_all(&parts).unwrap();
    fs::write(parts.join("base"), b"legacy").unwrap();
    let assert_refused = || {
        let lock = File::create(dir.0.join(LOCK_NAME)).unwrap();
        lock.try_lock().unwrap();
        let result = Journal::open_locked(dir.0.clone(), DirectoryLock(lock), |_| {
            panic!("legacy suffix must be rejected before replay")
        });
        assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::InvalidData));
    };
    assert_refused();
    assert!(!dir.wal().exists());

    fs::write(dir.wal(), MAGIC).unwrap();
    assert_refused();
    assert_eq!(fs::read(dir.wal()).unwrap(), MAGIC);
}

#[test]
fn sync_gather_handles_2048b_boundary_and_mixed_small_large_frames() {
    let dir = TestDirectory::new();
    let boundary = 2048 - FRAME_HEADER_LEN;
    let payloads = [64, boundary, boundary + 1, 128, 8192].map(|len| vec![b'x'; len]);
    let frames = payloads.each_ref().map(|p| wrap_frame(p));
    let mut journal = dir.open();
    journal
        .append_framed_gathered::<true>(frames.iter(), None)
        .unwrap();
    assert_eq!(journal.syncs, 1);
    drop(journal);
    assert_eq!(dir.replay().unwrap(), payloads);
}

#[test]
fn wal_boundary_torn_tail_only_replays_the_complete_prefix() {
    let dir = TestDirectory::new();
    let mut j = dir.open();
    let large = vec![17; 1024 * 1024];
    j.append(&large).unwrap();
    j.append(b"committed").unwrap();
    let end = j.end().unwrap();
    // Model an interrupted write, not a truncate: the storage past the
    // interrupted frame must not turn its missing bytes into written bytes.
    let frame = wrap_frame(b"interrupted");
    j.file.write_all(&frame[..FRAME_HEADER_LEN + 1]).unwrap();
    j.file.sync_all().unwrap();
    drop(j);
    assert_eq!(dir.replay().unwrap(), [large, b"committed".to_vec()]);
    assert_eq!(fs::metadata(dir.wal()).unwrap().len(), end);
}

#[test]
fn wal_boundary_growth_error_fences_all_later_io() {
    let dir = TestDirectory::new();
    let mut j = dir.open();
    let large = vec![47; 1024 * 1024];
    j.append(&large).unwrap();
    j.fail_writes();
    j.file.seek(SeekFrom::End(0)).unwrap();
    assert!(j.append(b"next").is_err());
    assert!(j.check_healthy().is_err());
    assert!(j.sync().is_err());
    assert!(j.append(b"later").is_err());
    drop(j);
    assert_eq!(dir.replay().unwrap(), [large]);
}

#[test]
fn wal_boundary_zeroed_full_header_is_corruption() {
    let dir = TestDirectory::new();
    let mut j = dir.open();
    j.append(b"before").unwrap();
    j.file.write_all(&[0; FRAME_HEADER_LEN]).unwrap();
    drop(j);
    let before = fs::read(dir.wal()).unwrap();
    assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(fs::read(dir.wal()).unwrap(), before);
}

#[test]
fn grouped_writes_keep_exact_eof_across_growth_and_checkpoint() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    let frame = wrap_frame(&vec![0x5a; 128 * 1024]);
    let mut end = MAGIC.len() as u64;
    // Cross 1, 5 and 9 MiB. The physical end is also the recovery limit.
    for _ in 0..3 {
        journal
            .append_framed_gathered::<true>(std::iter::repeat_n(&frame, 25), None)
            .unwrap();
        end += 25 * frame.len() as u64;
        assert_eq!(journal.end().unwrap(), end);
        assert_eq!(journal.file.metadata().unwrap().len(), end);
    }
    journal
        .checkpoint(&mut snapshot_bytes(b"checkpoint"))
        .unwrap();
    journal.append(b"after").unwrap();
    assert_eq!(
        journal.file.metadata().unwrap().len(),
        journal.end().unwrap()
    );
    drop(journal);
    assert_eq!(
        dir.replay().unwrap(),
        [b"checkpoint".to_vec(), b"after".to_vec()]
    );
}
