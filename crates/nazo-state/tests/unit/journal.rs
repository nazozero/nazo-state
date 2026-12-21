use super::*;
use std::io::BufRead;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        Self(parent.join(format!("nazo-journal-{}-{id}", std::process::id())))
    }

    fn wal(&self) -> PathBuf {
        self.0.join(WAL_NAME)
    }

    fn open(&self) -> Journal {
        Journal::open(&self.0, |_| Ok(())).unwrap()
    }

    fn replay(&self) -> io::Result<Vec<Vec<u8>>> {
        let mut frames = Vec::new();
        let _journal = Journal::open(&self.0, |payload| {
            frames.push(payload.to_vec());
            Ok(())
        })?;
        Ok(frames)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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
    let mut expected = vec![];
    for p in &payloads {
        expected.extend(frame_header(p));
        expected.extend(p);
    }
    let mut short = Short(vec![], false);
    write_group(&mut short, payloads.iter(), 16).unwrap();
    assert_eq!(short.0, expected);
}

#[test]
fn write_matches_sync_bytes_across_the_stack_frame_boundary() {
    let payloads = [
        0,
        1,
        SMALL_PAYLOAD - 1,
        SMALL_PAYLOAD,
        SMALL_PAYLOAD + 1,
        65536,
    ]
    .map(|len| vec![0xa5; len]);
    let sync_dir = TestDirectory::new();
    let write_dir = TestDirectory::new();
    {
        let mut sync = sync_dir.open();
        let mut write = write_dir.open();
        sync.append_batch(payloads.iter().map(Vec::as_slice))
            .unwrap();
        write.append_batch_with_sync::<false>(&payloads).unwrap();
        assert_eq!(sync.sync_count(), 1);
        assert_eq!(write.sync_count(), 0);
    }
    assert_eq!(
        fs::read(sync_dir.wal()).unwrap(),
        fs::read(write_dir.wal()).unwrap()
    );
    assert_eq!(write_dir.replay().unwrap(), payloads);
}

#[test]
fn batch_keeps_frame_boundaries_and_uses_one_sync() {
    let dir = TestDirectory::new();
    let mut journal = dir.open();
    journal
        .append_batch([b"first".as_slice(), b"", b"last"])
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
    let mut journal = dir.open();
    journal
        .checkpoint(&mut crate::journal::snapshot_bytes(b"replacement"))
        .unwrap();
    drop(journal);
    assert_eq!(dir.replay().unwrap(), [b"replacement".to_vec()]);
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

#[cfg(target_os = "linux")]
mod rotation {
    use super::*;

    fn roll(j: &mut Journal, index: u64) {
        let f = segments::prepare(&j.path, index).unwrap();

        let old = j
            .switch(
                f,
                Box::new(segments::Segment {
                    index,
                    through: index,
                    offset: 0,
                    left: segments::LIMIT,
                }),
            )
            .unwrap();

        old.sync_data().unwrap();
    }

    #[test]
    fn replay_multiple_segments_and_discard_only_torn_tail() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"root").unwrap();
        roll(&mut j, 1);
        j.append(b"a").unwrap();
        roll(&mut j, 2);
        j.append(b"b").unwrap();
        j.file.write_all(&[9; 11]).unwrap();
        drop(j);
        for _ in 0..2 {
            assert_eq!(
                dir.replay().unwrap(),
                [b"root".to_vec(), b"a".to_vec(), b"b".to_vec()]
            );
        }
    }

    #[test]
    fn never_replay_an_unreferenced_segment() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"root").unwrap();
        let parts = dir.0.join(".nazo-parts");
        fs::create_dir(&parts).unwrap();
        fs::write(parts.join("0000000000000001"), b"orphan").unwrap();
        assert!(segments::prepare(&j.path, 1).is_err());
        assert!(!parts.join("base").exists());
        drop(j);
        assert_eq!(dir.replay().unwrap(), [b"root"]);
    }

    #[test]
    fn crash_between_directory_sync_and_switch() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"a").unwrap();
        drop(segments::prepare(&j.path, 1).unwrap());
        j.append(b"b").unwrap();
        drop(j);
        assert_eq!(dir.replay().unwrap(), [b"a", b"b"]);
    }

    #[test]
    fn reject_missing_predecessor_and_interior_truncation() {
        for remove in [false, true] {
            let dir = TestDirectory::new();
            let mut j = dir.open();
            j.append(b"safe").unwrap();
            roll(&mut j, 1);
            j.append(b"middle").unwrap();
            let first = j.active();
            roll(&mut j, 2);
            j.append(b"last").unwrap();
            drop(j);
            if remove {
                fs::remove_file(first).unwrap()
            } else {
                File::options()
                    .write(true)
                    .open(first)
                    .unwrap()
                    .set_len(16)
                    .unwrap()
            }
            assert_eq!(dir.replay().unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn published_snapshot_invalidates_the_previous_chain() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"root").unwrap();
        roll(&mut j, 1);
        j.append(b"old").unwrap();
        j.checkpoint(&mut crate::journal::snapshot_bytes(b"snapshot"))
            .unwrap();
        j.append(b"tail").unwrap();
        drop(j);
        assert_eq!(
            dir.replay().unwrap(),
            [b"snapshot".to_vec(), b"tail".to_vec()]
        );
    }

    #[test]
    fn checkpoint_reads_one_logical_range_across_two_rotations() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"base").unwrap();
        let (mut r, start) = j.checkpoint_source().unwrap();
        let mut tail = r.try_clone().unwrap();
        r.seek(SeekFrom::Start(start)).unwrap();
        for i in 1..=2 {
            roll(&mut j, i);
            j.append(&[i as u8]).unwrap();
        }
        let end = j.end().unwrap();
        let mut b = Vec::new();
        r.take(end - start).read_to_end(&mut b).unwrap();
        assert_eq!(b.len(), 2 * (FRAME_HEADER_LEN + 1));
        assert_eq!(b[FRAME_HEADER_LEN], 1);
        assert_eq!(b.last(), Some(&2));
        tail.seek(SeekFrom::Start(end)).unwrap();
        roll(&mut j, 3);
        j.append(b"tail").unwrap();
        b.clear();
        tail.take(j.end().unwrap() - end)
            .read_to_end(&mut b)
            .unwrap();
        assert_eq!(&b[FRAME_HEADER_LEN..], b"tail");
    }
    #[test]
    fn explicit_sync_releases_the_unsynced_byte_budget_without_rotation() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.segment = Some(segments::Segment::base());
        j.segment.as_mut().unwrap().left = FRAME_HEADER_LEN + 1;
        j.append_batch_with_sync::<false>([b"a"]).unwrap();
        assert_eq!(j.segment.as_ref().unwrap().left, 0);
        j.sync().unwrap();
        j.append_batch_with_sync::<false>([b"b"]).unwrap();
        drop(j);
        assert_eq!(dir.replay().unwrap(), [b"a", b"b"]);
    }

    #[test]
    fn everysec_budget_fences_before_writing_a_small_frame() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.segment = Some(segments::Segment::base());
        j.segment.as_mut().unwrap().left = FRAME_HEADER_LEN + 1;
        let end = j.end().unwrap();
        assert!(j.append_batch_with_sync::<false>([b"ab"]).is_err());
        assert!(j.append(b"a").is_err());
        assert_eq!(j.end().unwrap(), end);
    }
    #[test]
    fn retirement_preserves_replacement_chain() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"base").unwrap();
        roll(&mut j, 1);
        j.append(b"old").unwrap();
        j.checkpoint(&mut snapshot_bytes(b"new")).unwrap();
        let mut retire = segments::Retire::default();
        retire.detach(&j.path).unwrap();
        j.append(b"a").unwrap();
        roll(&mut j, 1);
        j.append(b"b").unwrap();
        drop(retire);
        drop(j);
        assert_eq!(
            dir.replay().unwrap(),
            [b"new".to_vec(), b"a".to_vec(), b"b".to_vec()]
        );
    }

    #[test]
    fn split_write_budget_error_leaves_only_a_recoverable_torn_tail() {
        let dir = TestDirectory::new();
        let mut j = dir.open();
        j.append(b"keep").unwrap();
        j.segment = Some(segments::Segment::base());
        j.segment.as_mut().unwrap().left = FRAME_HEADER_LEN + 1;
        assert!(j.append(b"ab").is_err());
        assert!(j.append(b"a").is_err());
        drop(j);
        assert_eq!(dir.replay().unwrap(), [b"keep".to_vec()]);
    }
}
