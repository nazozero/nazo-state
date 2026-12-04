//! End-to-end controls through the public engine, using independent real directories.
use nazo_shard_persistence::{
    Config, Engine, EngineWith, FlushPolicy, MemoryShard, Mode, ShardState, WriteError,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "nazo-shard-api-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        }
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn config(shards: usize) -> Config {
    Config {
        shards,
        ..Default::default()
    }
}
fn on_shard<S: ShardState>(db: &EngineWith<S>, shard: usize, serial: u32) -> Vec<u8> {
    for suffix in 0..u32::MAX {
        let key = [serial.to_le_bytes(), suffix.to_le_bytes()].concat();
        if db.shard_for(&key) == shard {
            return key;
        }
    }
    unreachable!()
}
#[test]
fn waiting_writers_complete_on_a_one_slot_shard_and_recover() {
    let dir = Directory::new();
    let mut cfg = config(1);
    cfg.queue_capacity = 1;
    cfg.queue_bytes = 16;
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    assert_eq!(db.put(vec![0], vec![0; 16]), Err(WriteError::TooLarge));
    assert_eq!(db.stats(0).sequence, 0);
    thread::scope(|scope| {
        for key in 0..4u8 {
            let db = &db;
            scope.spawn(move || {
                for value in 0..64u8 {
                    db.put(vec![key], vec![value]).unwrap();
                }
            });
        }
    });
    db.flush_shard(0).unwrap();
    assert_eq!(db.stats(0).sequence, 256);
    db.close().unwrap();
    let db = Engine::open(&dir.0, cfg).unwrap();
    for key in 0..4u8 {
        assert_eq!(value(&db, &[key]), Some(vec![63]));
    }
}

fn value<S: ShardState>(db: &EngineWith<S>, key: &[u8]) -> Option<Vec<u8>> {
    db.read(key, |v| v.map(<[u8]>::to_vec))
}
fn wait_for(reason: &str, mut condition: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < until, "timed out waiting for {reason}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// These controls deliberately park an I/O worker or delay snapshot scanning.
/// The parent owns the directory and enforces a timeout even if a faulty engine
/// were to deadlock while dropping its worker handles.
fn isolated(test: &str, run: impl FnOnce(&Path)) {
    const CHILD: &str = "NAZO_AUTONOMY_CONTROL_DIR";
    if let Some(path) = std::env::var_os(CHILD) {
        run(Path::new(&path));
        return;
    }
    let dir = Directory::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, &dir.0)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if Instant::now() >= until {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("timed out in {test}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn default_wal_recovers_empty_bytes_deletes_and_the_sequence_of_each_shard() {
    let dir = Directory::new();
    let cfg = config(2);
    assert_eq!(cfg.mode, Mode::AsyncWalAndSnapshot);
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    let deleted = on_shard(&db, 0, 1);
    let empty = on_shard(&db, 1, 2);
    db.try_put(deleted.clone(), vec![8]).unwrap();
    db.try_put_shared(&Arc::from(empty.clone()), &Arc::new(vec![]))
        .unwrap();
    db.try_delete(deleted.clone()).unwrap();
    db.try_put(vec![], vec![1, 0, 255]).unwrap();
    let seq = [db.stats(0).sequence, db.stats(1).sequence];
    db.close().unwrap();
    let db = Engine::open(&dir.0, cfg).unwrap();
    assert_eq!([db.stats(0).sequence, db.stats(1).sequence], seq);
    assert_eq!(value(&db, &deleted), None);
    assert_eq!(value(&db, &empty), Some(vec![]));
    assert_eq!(value(&db, &[]), Some(vec![1, 0, 255]));
    db.close().unwrap();
}

#[test]
fn disabled_never_creates_a_persistence_directory() {
    let parent = Directory::new();
    let path = parent.0.join("unused");
    let cfg = Config {
        mode: Mode::Disabled,
        ..config(2)
    };
    let db = Engine::open(&path, cfg.clone()).unwrap();
    db.try_put(vec![3], vec![7]).unwrap();
    assert_eq!(value(&db, &[3]), Some(vec![7]));
    db.flush_shard(0).unwrap();
    db.close().unwrap();
    let reopened = Engine::open(&path, cfg).unwrap();
    assert_eq!(value(&reopened, &[3]), None);
    reopened.close().unwrap();
    assert!(!path.exists());
}

fn mirror_shard_files(from: &Path, to: &Path) {
    let marker = to.join("state.wal");
    fs::create_dir(&marker).unwrap();
    for entry in fs::read_dir(from.join("state.wal")).unwrap() {
        fs::create_dir(marker.join(entry.unwrap().file_name())).unwrap();
    }
    let out = to.join("shard_0");
    fs::create_dir(&out).unwrap();
    for e in fs::read_dir(from.join("shard_0")).unwrap() {
        let e = e.unwrap();
        if e.file_name() != ".lock" {
            fs::copy(e.path(), out.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn idle_snapshot_only_timer_publishes_with_no_wal_or_flush_request() {
    let dir = Directory::new();
    let mirror = Directory::new();
    let cfg = Config {
        mode: Mode::SnapshotOnly,
        snapshot_interval: Duration::from_millis(10),
        ..config(1)
    };
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    db.try_put(b"until-timer".to_vec(), vec![42]).unwrap();
    wait_for("periodic snapshot", || db.stats(0).snapshots > 0);
    // No further writes; the dirty-only timer cannot start a new generation.
    mirror_shard_files(&dir.0, &mirror.0);
    let reopened = Engine::open(&mirror.0, cfg).unwrap();
    assert_eq!(value(&reopened, b"until-timer"), Some(vec![42]));
    let shard = dir.0.join("shard_0");
    assert!(!shard.join("wal_0.log").exists() && !shard.join("wal_1.log").exists());
    assert_eq!(db.stats(0).wal_records, 0);
    reopened.close().unwrap();
    db.close().unwrap();
}

// This adapter makes scanning pause *between* successful chunks. While the
// gate is held, each scan method returns immediately without retaining the
// shard lock; this test checks the COW cut, independent of I/O speed.
static SCAN_GATE: AtomicU8 = AtomicU8::new(0);
#[derive(Default)]
struct Stepped(MemoryShard);
impl ShardState for Stepped {
    fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.0.get(key)
    }
    fn apply(&mut self, k: Arc<[u8]>, v: Option<Arc<Vec<u8>>>) {
        self.0.apply(k, v);
    }
    fn begin_snapshot(&mut self) {
        self.0.begin_snapshot();
    }
    fn snapshot_chunk(&mut self, limit: usize, out: &mut Vec<(Arc<[u8]>, Arc<Vec<u8>>)>) -> bool {
        if SCAN_GATE.load(Ordering::Acquire) == 1 {
            return false;
        }
        let done = self.0.snapshot_chunk(limit, out);
        if !done {
            let _ = SCAN_GATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
        }
        done
    }
    fn end_snapshot(&mut self) -> impl Send + 'static {
        self.0.end_snapshot()
    }
}

#[test]
fn concurrent_writes_and_deletes_restore_the_complete_original_shard_cut() {
    isolated(
        "concurrent_writes_and_deletes_restore_the_complete_original_shard_cut",
        |path| {
            let cfg = Config {
                mode: Mode::SnapshotOnly,
                snapshot_interval: Duration::from_secs(3600),
                snapshot_chunk_slots: 1,
                ..config(1)
            };
            let db = EngineWith::<Stepped>::open_with_state(path, cfg.clone()).unwrap();
            for key in 0..8 {
                db.try_put(vec![key], vec![key]).unwrap();
            }
            thread::scope(|scope| {
                let save = scope.spawn(|| db.flush_shard(0));
                wait_for("first captured row", || {
                    SCAN_GATE.load(Ordering::Acquire) == 1
                });
                db.try_delete(vec![0]).unwrap(); // already scanned slot
                db.try_delete(vec![3]).unwrap(); // unscanned slot + moved tail
                db.try_put(vec![4], vec![10]).unwrap();
                db.try_put(vec![4], vec![11]).unwrap();
                db.try_put(vec![3], vec![12]).unwrap();
                db.try_put(vec![8], vec![8]).unwrap();
                SCAN_GATE.store(2, Ordering::Release);
                save.join().unwrap().unwrap();
            });
            assert_eq!(value(&db, &[4]), Some(vec![11]));
            let mirror = Directory::new();
            mirror_shard_files(path, &mirror.0);
            let saved = Engine::open(&mirror.0, cfg.clone()).unwrap();
            assert_eq!(saved.stats(0).sequence, 8);
            for key in 0..8 {
                assert_eq!(value(&saved, &[key]), Some(vec![key]));
            }
            assert_eq!(value(&saved, &[8]), None);
            saved.close().unwrap();
            db.flush_shard(0).unwrap();
            db.close().unwrap();
            let newest = Engine::open(path, cfg).unwrap();
            assert_eq!(value(&newest, &[0]), None);
            assert_eq!(value(&newest, &[3]), Some(vec![12]));
            assert_eq!(value(&newest, &[4]), Some(vec![11]));
            assert_eq!(value(&newest, &[8]), Some(vec![8]));
            newest.close().unwrap();
        },
    );
}

#[test]
fn multiple_rotations_then_a_post_snapshot_wal_suffix_reopen() {
    let dir = Directory::new();
    let cfg = Config {
        snapshot_wal_bytes: 1024,
        flush_policy: FlushPolicy::BatchSize(128),
        ..config(1)
    };
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    for round in 0..4u8 {
        db.try_put(vec![1], vec![round; 1536]).unwrap();
        wait_for("threshold snapshot", || {
            db.stats(0).snapshots > u64::from(round)
        });
    }
    db.try_delete(vec![1]).unwrap();
    db.try_put(vec![2], vec![99]).unwrap();
    db.flush_shard(0).unwrap();
    assert_eq!(db.stats(0).snapshots, 4);
    db.close().unwrap();
    let shard = dir.0.join("shard_0");
    for prefix in ["snapshot.", "wal_"] {
        assert_eq!(
            fs::read_dir(&shard)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
                .count(),
            1
        );
    }
    let db = Engine::open(&dir.0, cfg).unwrap();
    assert_eq!(db.stats(0).sequence, 6);
    assert_eq!(value(&db, &[1]), None);
    assert_eq!(value(&db, &[2]), Some(vec![99]));
    db.close().unwrap();
}

#[test]
fn mismatched_modes_shard_count_and_foreign_directories_preserve_data() {
    let dir = Directory::new();
    let cfg = config(2);
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    db.try_put(vec![4], vec![8]).unwrap();
    assert!(Engine::open(&dir.0, cfg.clone()).is_err());
    db.close().unwrap();
    assert!(Engine::open(&dir.0, config(4)).is_err());
    assert!(
        Engine::open(
            &dir.0,
            Config {
                mode: Mode::SnapshotOnly,
                ..cfg.clone()
            }
        )
        .is_err()
    );
    let db = Engine::open(&dir.0, cfg).unwrap();
    assert_eq!(value(&db, &[4]), Some(vec![8]));
    db.close().unwrap();
    let foreign = Directory::new();
    fs::write(foreign.0.join("state.wal"), b"existing bytes").unwrap();
    assert!(Engine::open(&foreign.0, config(1)).is_err());
    assert_eq!(
        fs::read(foreign.0.join("state.wal")).unwrap(),
        b"existing bytes"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn one_blocked_snapshot_allows_other_shards_and_bounded_admission() {
    isolated(
        "one_blocked_snapshot_allows_other_shards_and_bounded_admission",
        |path| {
            let cfg = Config {
                queue_capacity: 2,
                queue_bytes: 2048,
                snapshot_wal_bytes: 128,
                flush_policy: FlushPolicy::BatchSize(128),
                ..config(2)
            };
            let db = Engine::open(path, cfg.clone()).unwrap();
            let blocked_key = on_shard(&db, 0, 1);
            let other_key = on_shard(&db, 1, 2);
            let fifo = path.join("shard_0/snapshot.next");
            // Only generation-1 setup is changed. Opening this FIFO for writing
            // blocks the real disk worker outside the shard lock until we attach
            // the reader below. The subsequent fsync on a FIFO must fail.
            assert!(
                Command::new("mkfifo")
                    .arg(&fifo)
                    .status()
                    .unwrap()
                    .success()
            );
            db.try_put(blocked_key.clone(), vec![1; 256]).unwrap();
            wait_for("shard zero snapshot start", || db.snapshot_tick(0) % 2 == 1);
            let mut admitted = 0;
            for serial in 3..7 {
                let key = on_shard(&db, 0, serial);
                let before = db.stats(0).sequence;
                match db.try_put(key.clone(), vec![45]) {
                    Ok(()) => admitted += 1,
                    Err(WriteError::Full) => {
                        assert_eq!(value(&db, &key), None);
                        assert_eq!(db.stats(0).sequence, before);
                        break;
                    }
                    result => panic!("unexpected admission: {result:?}"),
                }
            }
            assert_eq!(admitted, 2);
            assert_eq!(db.stats(0).full, 1);
            assert!(db.stats(0).peak_pending <= 2);
            assert!(db.stats(0).peak_pending_bytes <= 2048);
            db.try_put(other_key.clone(), vec![1]).unwrap();
            db.flush_shard(1).unwrap();
            assert_eq!(db.snapshot_tick(0) % 2, 1);
            // Match the worker's waiting open. Holding the reader lets it write
            // the small test image, then observe the genuine FIFO fsync error.
            let reader = std::thread::scope(|scope| {
                let (tx, rx) = std::sync::mpsc::channel();
                let db = &db;
                let key = blocked_key.clone();
                let seq = db.stats(0).sequence;
                scope.spawn(move || tx.send(db.put(key, vec![5])).unwrap());
                assert!(matches!(
                    rx.recv_timeout(std::time::Duration::from_millis(25)),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ));
                assert_eq!(db.stats(0).sequence, seq);
                let reader = fs::File::open(&fifo).unwrap();
                assert_eq!(
                    rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
                    Err(WriteError::Failed)
                );
                assert_eq!(db.stats(0).sequence, seq);
                reader
            });
            wait_for("shard zero FIFO sync failure", || {
                db.stats(0).error.is_some()
            });
            assert_eq!(
                db.try_put(blocked_key.clone(), vec![5]),
                Err(WriteError::Failed)
            );
            assert!(db.flush_shard(0).is_err());
            assert_eq!(value(&db, &blocked_key), Some(vec![1; 256]));
            db.try_put(other_key.clone(), vec![2]).unwrap();
            db.flush_shard(1).unwrap();
            assert!(db.close().is_err());
            drop(reader);
            fs::remove_file(&fifo).unwrap();
            let reopened = Engine::open(path, cfg).unwrap();
            assert_eq!(value(&reopened, &other_key), Some(vec![2]));
            reopened.close().unwrap();
        },
    );
}

#[test]
fn crc_damaged_last_write_is_removed_and_repaired_wal_accepts_new_writes() {
    let dir = Directory::new();
    let cfg = config(1);
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    db.try_put(vec![1], vec![]).unwrap();
    db.flush_shard(0).unwrap();
    let wal = dir.0.join("shard_0/wal_0.log");
    let first_len = fs::metadata(&wal).unwrap().len();
    db.try_put(vec![2], vec![50]).unwrap();
    db.close().unwrap();
    let mut bytes = fs::read(&wal).unwrap();
    *bytes.last_mut().unwrap() ^= 0x40;
    fs::write(&wal, bytes).unwrap();

    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    assert_eq!(fs::metadata(&wal).unwrap().len(), first_len);
    assert_eq!(db.stats(0).sequence, 1);
    assert_eq!(value(&db, &[1]), Some(vec![]));
    assert_eq!(value(&db, &[2]), None);
    db.try_put(vec![2], vec![51]).unwrap();
    db.close().unwrap();

    let db = Engine::open(&dir.0, cfg).unwrap();
    assert_eq!(db.stats(0).sequence, 2);
    assert_eq!(value(&db, &[2]), Some(vec![51]));
    db.close().unwrap();
}

#[test]
fn empty_interrupted_layout_can_resume_but_published_layout_detects_missing_shard() {
    let dir = Directory::new();
    let cfg = config(2);
    // Interrupted before the layout marker and before any shard data exist.
    fs::create_dir(dir.0.join("shard_0")).unwrap();
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    let key = on_shard(&db, 1, 0);
    db.try_put(key.clone(), vec![27]).unwrap();
    db.close().unwrap();
    assert!(dir.0.join("state.wal").is_dir());
    assert!(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.0.join("state.wal"))
            .is_err()
    );
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    assert_eq!(value(&db, &key), Some(vec![27]));
    db.close().unwrap();
    fs::remove_dir_all(dir.0.join("shard_1")).unwrap();
    assert!(Engine::open(&dir.0, cfg).is_err());
    assert!(!dir.0.join("shard_1").exists());
}

#[test]
fn wrong_mode_after_partial_shard_initialization_preserves_the_original_layout() {
    let dir = Directory::new();
    let wal = config(2);
    let db = Engine::open(&dir.0, wal.clone()).unwrap();
    let key = on_shard(&db, 0, 1);
    db.try_put(key.clone(), vec![42]).unwrap();
    db.close().unwrap();
    // Recreate the state after the first worker installed its manifest but
    // before the second worker started. All shard directories already exist.
    let uninitialized = dir.0.join("shard_1");
    fs::remove_dir_all(&uninitialized).unwrap();
    fs::create_dir(&uninitialized).unwrap();
    assert!(
        Engine::open(
            &dir.0,
            Config {
                mode: Mode::SnapshotOnly,
                ..wal.clone()
            }
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(&uninitialized).unwrap().count(), 0);
    let db = Engine::open(&dir.0, wal).unwrap();
    assert_eq!(value(&db, &key), Some(vec![42]));
    db.try_put(on_shard(&db, 1, 2), vec![43]).unwrap();
    db.close().unwrap();

    // Even when the global marker is removed independently, the remaining
    // shard data cannot acquire a fresh layout identity inferred from the caller.
    let marker = dir.0.join("state.wal");
    fs::remove_dir_all(&marker).unwrap();
    assert!(Engine::open(&dir.0, config(2)).is_err());
    assert!(!marker.exists());
}

#[test]
fn interrupted_identity_and_shard_creation_resume_only_with_a_matching_configuration() {
    let dir = Directory::new();
    let identity = "layout-v2-2-wal";
    let stage = dir.0.join(format!(".stage-{identity}"));
    fs::create_dir(&stage).unwrap(); // Interrupted before the identity child was created.
    Engine::open(&dir.0, config(2)).unwrap().close().unwrap();
    assert!(!stage.exists());
    assert!(dir.0.join("state.wal").join(identity).is_dir());

    let dir = Directory::new();
    fs::create_dir_all(dir.0.join("state.wal").join(identity)).unwrap();
    fs::create_dir(dir.0.join("shard_0")).unwrap(); // Interrupted before ready.
    assert!(Engine::open(&dir.0, config(4)).is_err());
    assert!(
        Engine::open(
            &dir.0,
            Config {
                mode: Mode::SnapshotOnly,
                ..config(2)
            }
        )
        .is_err()
    );
    assert!(!dir.0.join("shard_1").exists());
    assert!(!dir.0.join("state.wal/ready").exists());
    Engine::open(&dir.0, config(2)).unwrap().close().unwrap();
    assert!(dir.0.join("state.wal/ready").is_dir());
    assert!(dir.0.join("shard_1/snapshot.bin").is_file());
}

#[test]
fn concurrent_incompatible_first_openers_select_one_complete_layout() {
    for (left_n, right_n) in [(2, 2), (2, 4), (4, 2)] {
        let dir = Directory::new();
        let config = [
            config(left_n),
            Config {
                mode: Mode::SnapshotOnly,
                ..config(right_n)
            },
        ];
        let barrier = std::sync::Barrier::new(2);
        let success = thread::scope(|scope| {
            let open = |which: usize| {
                let config = config[which].clone();
                let barrier = &barrier;
                let path = &dir.0;
                scope.spawn(move || {
                    barrier.wait();
                    let Ok(db) = Engine::open(path, config) else {
                        return false;
                    };
                    db.try_put(vec![9], vec![which as u8]).unwrap();
                    db.close().unwrap();
                    true
                })
            };
            let left = open(0);
            let right = open(1);
            [left.join().unwrap(), right.join().unwrap()]
        });
        assert_ne!(success[0], success[1]);
        let winner = usize::from(success[1]);
        assert!(Engine::open(&dir.0, config[1 - winner].clone()).is_err());
        let db = Engine::open(&dir.0, config[winner].clone()).unwrap();
        assert_eq!(value(&db, &[9]), Some(vec![winner as u8]));
        db.close().unwrap();
        let found = fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("shard_"))
            .count();
        assert_eq!(found, config[winner].shards);
    }
}

#[test]
fn every_sec_syncs_idle_dirty_wal_while_os_managed_needs_an_explicit_sync() {
    let scheduled_dir = Directory::new();
    let os_dir = Directory::new();
    let scheduled = Engine::open(
        &scheduled_dir.0,
        Config {
            flush_policy: FlushPolicy::EverySec,
            snapshot_wal_bytes: 1 << 30,
            ..config(1)
        },
    )
    .unwrap();
    let os_managed = Engine::open(
        &os_dir.0,
        Config {
            flush_policy: FlushPolicy::OsManaged,
            snapshot_wal_bytes: 1 << 30,
            ..config(1)
        },
    )
    .unwrap();
    scheduled.try_put(vec![1], vec![3]).unwrap();
    os_managed.try_put(vec![1], vec![4]).unwrap();
    wait_for("both records reaching their OS files", || {
        scheduled.stats(0).wal_records == 1 && os_managed.stats(0).wal_records == 1
    });
    wait_for(
        "EverySec's dirty idle WAL sync with no subsequent mutation",
        || scheduled.stats(0).wal_syncs != 0,
    );
    assert_eq!(scheduled.stats(0).wal_syncs, 1);
    assert_eq!(os_managed.stats(0).wal_syncs, 0);
    assert_eq!(
        scheduled.stats(0).snapshots + os_managed.stats(0).snapshots,
        0
    );
    os_managed.flush_shard(0).unwrap();
    assert_eq!(os_managed.stats(0).wal_syncs, 1);
    scheduled.close().unwrap();
    os_managed.close().unwrap();
}

#[test]
fn os_drain_confirms_prefix_without_a_media_sync() {
    let dir = Directory::new();
    let cfg = Config {
        snapshot_wal_bytes: u64::MAX,
        ..config(1)
    };
    let db = Engine::open(&dir.0, cfg.clone()).unwrap();
    db.try_put(b"k".to_vec(), vec![1]).unwrap();
    db.drain_shard(0).unwrap();
    assert_eq!(db.stats(0).wal_records, 1);
    assert_eq!(db.stats(0).wal_syncs, 0);
    let replica = Directory::new();
    mirror_shard_files(&dir.0, &replica.0);
    let observed = Engine::open(&replica.0, cfg).unwrap();
    assert_eq!(value(&observed, b"k"), Some(vec![1]));
    thread::scope(|s| {
        let soft = s.spawn(|| db.drain_shard(0));
        let hard = s.spawn(|| db.flush_shard(0));
        soft.join().unwrap().unwrap();
        hard.join().unwrap().unwrap();
    });
    assert_eq!(db.stats(0).wal_syncs, 1);
    observed.close().unwrap();
    db.close().unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn checkpoint_restores_one_instant_of_a_cross_shard_write_history() {
    let dir = Directory::new();
    let cfg = Config {
        snapshot_wal_bytes: 4096,
        ..config(2)
    };
    let db = Engine::open(dir.0.join("live"), cfg.clone()).unwrap();
    let keys = [on_shard(&db, 0, 1), on_shard(&db, 1, 1)];
    let archive = dir.0.join("archive");
    let barrier = std::sync::Barrier::new(2);
    thread::scope(|scope| {
        let writer = scope.spawn(|| {
            barrier.wait();
            for i in 1..=4096u64 {
                for key in &keys {
                    loop {
                        match db.try_put(key.clone(), i.to_le_bytes().to_vec()) {
                            Ok(()) => break,
                            Err(WriteError::Full) => thread::yield_now(),
                            Err(error) => panic!("{error}"),
                        }
                    }
                }
            }
        });
        barrier.wait();
        for round in 0..6 {
            let cut = db.save_checkpoint(&archive).unwrap();
            assert!(cut[0] == cut[1] || cut[0] == cut[1] + 1);
            let restored = Engine::restore_checkpoint(
                &archive,
                dir.0.join(format!("restore-{round}")),
                cfg.clone(),
            )
            .unwrap();
            for (id, key) in keys.iter().enumerate() {
                let expected = (cut[id] > 0).then(|| cut[id].to_le_bytes().to_vec());
                assert_eq!(value(&restored, key), expected);
                assert_eq!(restored.stats(id).sequence, cut[id]);
            }
        }
        writer.join().unwrap();
    });
}

#[cfg(target_os = "linux")]
#[test]
fn damaged_source_wal_preserves_previous_checkpoint_and_existing_restore_target() {
    let dir = Directory::new();
    let cfg = config(1);
    let live = dir.0.join("live");
    let archive = dir.0.join("archive");
    let restored = dir.0.join("restored");
    let db = Engine::open(&live, cfg.clone()).unwrap();
    assert!(db.save_checkpoint(live.join("nested")).is_err());
    assert!(!live.join("nested").exists());
    db.try_put(b"k".to_vec(), vec![1]).unwrap();
    assert_eq!(db.save_checkpoint(&archive).unwrap(), vec![1]);
    db.try_put(b"k".to_vec(), vec![2]).unwrap();
    db.drain_shard(0).unwrap();
    let wal = live.join("shard_0/wal_0.log");
    let mut damaged = fs::read(&wal).unwrap();
    *damaged.last_mut().unwrap() ^= 0x40;
    fs::write(&wal, damaged).unwrap();
    assert!(db.save_checkpoint(&archive).is_err());
    let first = Engine::restore_checkpoint(&archive, &restored, cfg.clone()).unwrap();
    assert_eq!(value(&first, b"k"), Some(vec![1]));
    first.try_put(b"k".to_vec(), vec![3]).unwrap();
    assert!(
        matches!(Engine::restore_checkpoint(&archive, &restored, cfg), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists)
    );
    assert_eq!(value(&first, b"k"), Some(vec![3]));
}

#[cfg(target_os = "linux")]
#[test]
fn checkpoint_rejects_valid_same_sequence_same_size_wal_from_another_image() {
    let dir = Directory::new();
    let cfg = config(2);
    let archives = [dir.0.join("a"), dir.0.join("b")];
    for (index, archive) in archives.iter().enumerate() {
        let db = Engine::open(dir.0.join(format!("live-{index}")), cfg.clone()).unwrap();
        for id in 0..2 {
            for serial in 0..4 {
                db.try_put(on_shard(&db, id, serial), vec![index as u8; 8])
                    .unwrap();
            }
        }
        assert_eq!(db.save_checkpoint(archive).unwrap(), vec![4, 4]);
    }
    let shard_wal = "image.1/shard_0/wal_0.log";
    let original = fs::read(archives[0].join(shard_wal)).unwrap();
    let donor = fs::read(archives[1].join(shard_wal)).unwrap();
    assert_eq!(original.len(), donor.len());
    assert_ne!(original, donor);
    assert_ne!(
        fs::read(archives[0].join("epoch.root")).unwrap(),
        fs::read(archives[1].join("epoch.root")).unwrap()
    );
    fs::write(archives[0].join(shard_wal), donor).unwrap();
    let live = dir.0.join("restored");
    assert!(
        matches!(Engine::restore_checkpoint(&archives[0], &live, cfg), Err(e) if e.kind() == std::io::ErrorKind::InvalidData)
    );
    assert!(!live.exists());
}
