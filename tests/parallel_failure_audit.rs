#![cfg(all(target_os = "linux", feature = "worker-wal", feature = "command-aof"))]

use nazo_state::{Change, DurableStore};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Db = DurableStore<u64, u64>;

fn open(parent: &Path, mode: &str) -> io::Result<Db> {
    let path = parent.join("db");
    match mode {
        "wal" => Db::open_with_shards(path, 16384),
        "aof" => Db::open_aof_with_shards(path, 16384),
        "parallel_wal" => Db::open_partitioned_with_shards(path, 16384),
        "parallel_aof" => Db::open_partitioned_aof_with_shards(path, 16384),
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "fault child"]
fn first_failed_write_child() {
    let root = PathBuf::from(std::env::var_os("NAZO_FAILURE_ROOT").unwrap());
    let mode = std::env::var("NAZO_FAILURE_MODE").unwrap();
    let db = open(&root, &mode).unwrap();
    fs::File::create(root.join("armed")).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(db.insert(17, 11).is_err());
            fs::File::create(root.join("a-error-returned")).unwrap();
        });
        let wait = Instant::now();
        while !root.join("a-started").exists() {
            assert!(wait.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        scope.spawn(|| {
            let result = db.update(81, |_| {
                fs::File::create(root.join("b-admitted")).unwrap();
                (Change::set(22), ())
            });
            assert!(result.is_err());
        });
    });
    assert!(
        db.update::<()>(91, |_| panic!("new work admitted after first error"))
            .is_err()
    );
    println!("NAZO_SYSCALL_OUTCOME");
    io::stdout().flush().unwrap();
    loop {
        std::thread::park();
    }
}

#[test]
#[ignore = "requires the first_failure.so Linux fixture"]
fn first_error_distinguishes_serial_queue_from_an_inflight_lane() {
    let injector = std::env::var_os("NAZO_FIRST_FAILURE_LIBRARY").unwrap();
    for mode in ["wal", "aof", "parallel_wal", "parallel_aof"] {
        let root =
            std::env::temp_dir().join(format!("nazo-first-error-{}-{mode}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "first_failed_write_child",
                "--nocapture",
            ])
            .env("NAZO_FAILURE_ROOT", &root)
            .env("NAZO_FAILURE_MODE", mode)
            .env("LD_PRELOAD", &injector)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = lines.any(|line| line.unwrap().contains("NAZO_SYSCALL_OUTCOME"));
        assert!(ready, "{mode}: fault child did not report");
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(9));
        let parallel = mode.starts_with("parallel");
        assert!(root.join("a-error-returned").exists());
        assert_eq!(root.join("b-synced").exists(), parallel);
        let db = open(&root, mode).unwrap();
        let result = [17, 81, 91].map(|k| db.read(&k, |v| v.copied()).unwrap());
        assert_eq!(result, [None, parallel.then_some(22), None]);
        println!(
            "{mode} ack=0 a=absent b={:?} c=absent b_synced_after_error={parallel}",
            result[1]
        );
        drop(db);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
#[ignore = "checkpoint crash child"]
fn checkpoint_child() {
    let root = PathBuf::from(std::env::var_os("NAZO_FAILURE_ROOT").unwrap());
    let mode = std::env::var("NAZO_FAILURE_MODE").unwrap();
    let db = open(&root, &mode).unwrap();
    db.insert(17, 12).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            db.transaction([17, 81], |values| {
                let current = *values[0].as_ref().unwrap().value;
                ([Change::set(current + 1), Change::set(current + 2)], ())
            })
            .unwrap();
        })
        .join()
        .unwrap();
    });
    fs::File::create(root.join("checkpoint-armed")).unwrap();
    db.checkpoint().unwrap();
    panic!("checkpoint completed without hitting the selected rename");
}

#[test]
#[ignore = "requires the first_failure.so Linux fixture"]
fn checkpoint_crashes_preserve_confirmed_state_and_allow_another_checkpoint() {
    let injector = std::env::var_os("NAZO_FIRST_FAILURE_LIBRARY").unwrap();
    for mode in ["parallel_wal", "parallel_aof"] {
        for cut in [0, 1, 2, 3, 4] {
            let root = std::env::temp_dir().join(format!(
                "nazo-checkpoint-audit-{}-{mode}-{cut}",
                std::process::id()
            ));
            fs::create_dir(&root).unwrap();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "checkpoint_child", "--nocapture"])
                .env("NAZO_FAILURE_ROOT", &root)
                .env("NAZO_FAILURE_MODE", mode)
                .env("NAZO_AUDIT_CHECKPOINT_CUT", cut.to_string())
                .env("LD_PRELOAD", &injector)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            assert!(
                lines.any(|line| line.unwrap().contains("NAZO_CHECKPOINT_CUT")),
                "{mode}, {cut}"
            );
            child.kill().unwrap();
            assert_eq!(child.wait().unwrap().signal(), Some(9));
            let db = open(&root, mode).unwrap();
            let values = [17, 81].map(|k| db.read(&k, |v| v.copied()).unwrap());
            assert_eq!(values, [Some(13), Some(14)], "{mode}, {cut}");
            db.insert(17, 99).unwrap();
            db.checkpoint().unwrap();
            drop(db);
            let db = open(&root, mode).unwrap();
            let values = [17, 81].map(|k| db.read(&k, |v| v.copied()).unwrap());
            assert_eq!(values, [Some(99), Some(14)], "{mode}, {cut}");
            println!(
                "{mode} checkpoint_rename_cut={cut} confirmed=2 second_checkpoint_verified=true"
            );
            drop(db);
            fs::remove_dir_all(root).unwrap();
        }
    }
}
