#![cfg(all(unix, feature = "command-aof", feature = "worker-wal"))]

use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type Db<V> = DurableStore<String, V>;
const MODES: [&str; 3] = ["wal", "aof", "parallel_aof"];

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nazo-backends-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open<V: Serialize + serde::de::DeserializeOwned>(dir: &Path, mode: &str) -> io::Result<Db<V>> {
    match mode {
        "wal" => Db::open_with_shards(dir.join(mode), 32),
        "aof" => Db::open_aof_with_shards(dir.join(mode), 32),
        "parallel_aof" => Db::open_partitioned_aof_with_shards(dir.join(mode), 32),
        _ => unreachable!(),
    }
}

fn corrupt_value_bytes(path: &Path, fixture: &[u8]) {
    let mut bytes = fs::read(path).unwrap();
    let mut hits = Vec::new();
    for (i, current) in bytes.windows(fixture.len()).enumerate() {
        if current == fixture && hits.last().is_none_or(|prior| i >= prior + fixture.len()) {
            hits.push(i);
        }
    }
    assert!(!hits.is_empty(), "fixture absent in {path:?}");
    for i in hits {
        bytes[i + 40] ^= 1;
    }
    fs::write(path, &bytes).unwrap();
}

#[test]
fn dynamic_keys_transactions_and_ttl_have_the_same_recovered_result() {
    let mut all = Vec::new();
    for mode in MODES {
        let directory = Directory::new();
        let mut final_values = Vec::new();
        let db = open::<Vec<u8>>(&directory.0, mode).unwrap();
        let first_deadline = Instant::now() + Duration::from_secs(1);
        let later = first_deadline + Duration::from_secs(100);
        for key in ["x", "y", "cancel", "renew", "expire"] {
            db.insert_until(key.into(), key.as_bytes().to_vec(), first_deadline)
                .unwrap();
        }
        assert!(db.set_expiration("cancel", None).unwrap());
        assert!(db.set_expiration("renew", Some(later)).unwrap());
        assert!(!db.set_expiration("never inserted", None).unwrap());
        db.transaction(["x".into(), "y".into()], |entries| {
            assert_eq!(entries[0].as_ref().unwrap().value, b"x");
            ([Change::set(vec![1; 4096]), Change::Delete], ())
        })
        .unwrap();
        db.replace_many_owned(vec![
            ("fresh-1".into(), vec![3]),
            ("fresh-2".into(), vec![4]),
        ])
        .unwrap();
        assert_eq!(
            db.remove_many_owned(vec!["fresh-1".into(), "absent".into()])
                .unwrap(),
            1
        );
        drop(db);
        std::thread::sleep(
            first_deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(10),
        );
        let db = open::<Vec<u8>>(&directory.0, mode).unwrap();
        for key in ["x", "y", "cancel", "renew", "expire", "fresh-1", "fresh-2"] {
            final_values.push(db.read(key, |v| v.cloned()).unwrap());
        }
        assert_eq!(
            final_values,
            [
                Some(vec![1; 4096]),
                None,
                Some(b"cancel".to_vec()),
                Some(b"renew".to_vec()),
                None,
                None,
                Some(vec![4])
            ]
        );
        db.checkpoint().unwrap();
        drop(db);
        let db = open::<Vec<u8>>(&directory.0, mode).unwrap();
        assert_eq!(
            db.read("renew", |v| v.cloned()).unwrap(),
            Some(b"renew".to_vec())
        );
        assert_eq!(db.read("expire", |v| v.is_some()).unwrap(), false);
        all.push(final_values);
    }
    assert!(all.windows(2).all(|pair| pair[0] == pair[1]));
}

static SERIALIZATIONS: AtomicUsize = AtomicUsize::new(0);

#[derive(Deserialize)]
struct Counted(Vec<u8>);

impl Serialize for Counted {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        SERIALIZATIONS.fetch_add(1, Ordering::Relaxed);
        self.0.serialize(serializer)
    }
}

#[test]
fn ttl_edit_avoids_reserializing_a_non_clone_value() {
    for mode in MODES {
        let ttl_encodes = usize::from(mode == "wal");
        let dir = Directory::new();
        let db = open::<Counted>(&dir.0, mode).unwrap();
        db.insert("k".into(), Counted(vec![91; 4096])).unwrap();
        SERIALIZATIONS.store(0, Ordering::Relaxed);
        assert!(
            db.set_expiration("k", Some(Instant::now() + Duration::from_secs(30)))
                .unwrap()
        );
        assert_eq!(SERIALIZATIONS.load(Ordering::Relaxed), ttl_encodes);
        drop(db);
        let db = open::<Counted>(&dir.0, mode).unwrap();
        db.read("k", |value| assert_eq!(value.unwrap().0, vec![91; 4096]))
            .unwrap();
    }
}

#[test]
fn completed_value_corruption_and_wrong_log_format_are_rejected() {
    let fixture: Vec<_> = (0..512u16)
        .flat_map(|n| n.wrapping_mul(571).to_le_bytes())
        .collect();
    for mode in MODES {
        let dir = Directory::new();
        let db = open::<Vec<u8>>(&dir.0, mode).unwrap();
        db.insert("confirmed".into(), fixture.clone()).unwrap();
        drop(db);
        if mode == "aof" {
            assert_eq!(
                Db::<Vec<u8>>::open(dir.0.join(mode)).err().unwrap().kind(),
                io::ErrorKind::InvalidData,
            );
        }
        if mode == "parallel_aof" {
            assert_eq!(
                Db::<Vec<u8>>::open_partitioned_with_shards(dir.0.join(mode), 32)
                    .err()
                    .unwrap()
                    .kind(),
                io::ErrorKind::InvalidData
            );
        }
        let path = if mode == "parallel_aof" {
            (0..4)
                .map(|lane| dir.0.join(mode).join(format!("lane-{lane}/state.wal")))
                .find(|path| {
                    fs::read(path)
                        .unwrap()
                        .windows(fixture.len())
                        .any(|b| b == fixture)
                })
                .unwrap()
        } else {
            dir.0.join(mode).join("state.wal")
        };
        corrupt_value_bytes(&path, &fixture);
        let error = open::<Vec<u8>>(&dir.0, mode).err().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{mode}: {error}");
    }
}

#[test]
#[ignore = "subprocess witness"]
fn crash_writer() {
    let dir = PathBuf::from(std::env::var_os("NAZO_BACKENDS_WITNESS_DIR").unwrap());
    let mode = std::env::var("NAZO_BACKENDS_WITNESS_MODE").unwrap();
    let after = std::env::var_os("NAZO_BACKENDS_WITNESS_AFTER").is_some();
    let db = open::<Vec<u8>>(&dir, &mode).unwrap();
    fn signal_and_wait() -> ! {
        println!("NAZO_BACKENDS_READY");
        io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    }
    db.transaction(["a".into(), "b".into()], |_| {
        if !after {
            signal_and_wait();
        }
        (
            [Change::set(vec![12; 4096]), Change::set(vec![23; 4096])],
            (),
        )
    })
    .unwrap();
    signal_and_wait();
}

#[test]
fn killed_writer_recovers_both_keys_together() {
    use std::os::unix::process::ExitStatusExt;
    for mode in MODES {
        for after in [false, true] {
            let dir = Directory::new();
            let db = open::<Vec<u8>>(&dir.0, mode).unwrap();
            db.replace_many_owned(vec![
                ("a".into(), vec![1; 4096]),
                ("b".into(), vec![2; 4096]),
            ])
            .unwrap();
            drop(db);
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--ignored", "--exact", "crash_writer", "--nocapture"])
                .env("NAZO_BACKENDS_WITNESS_DIR", &dir.0)
                .env("NAZO_BACKENDS_WITNESS_MODE", mode)
                .env_remove("NAZO_BACKENDS_WITNESS_AFTER")
                .stdout(Stdio::piped());
            if after {
                cmd.env("NAZO_BACKENDS_WITNESS_AFTER", "1");
            }
            let mut child = cmd.spawn().unwrap();
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            let ready = loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break false;
                }
                if line.contains("NAZO_BACKENDS_READY") {
                    break true;
                }
            };
            if ready {
                child.kill().unwrap();
            }
            assert_eq!(child.wait().unwrap().signal(), Some(9), "{mode}");
            let db = open::<Vec<u8>>(&dir.0, mode).unwrap();
            for (key, byte) in ["a", "b"]
                .into_iter()
                .zip(if after { [12, 23] } else { [1, 2] })
            {
                assert!(
                    db.read(key, |v| v.unwrap() == &vec![byte; 4096]).unwrap(),
                    "{mode} {key}"
                );
            }
        }
    }
}

#[test]
#[ignore = "subprocess sync fault witness"]
fn fail_sync_writer() {
    let dir = PathBuf::from(std::env::var_os("NAZO_BACKENDS_WITNESS_DIR").unwrap());
    let mode = std::env::var("NAZO_BACKENDS_WITNESS_MODE").unwrap();
    let marker = PathBuf::from(std::env::var_os("NAZO_EIO_MARKER").unwrap());
    let db = open::<i64>(&dir, &mode).unwrap();
    let outcome = db.transaction(["a".into(), "b".into()], |_| {
        fs::write(&marker, b"armed").unwrap();
        ([Change::set(12), Change::set(23)], ())
    });
    fs::remove_file(marker).unwrap();
    assert!(
        outcome.is_err(),
        "{mode} committed successfully despite injected EIO"
    );
    assert!(
        db.read("a", |_| panic!("read was admitted after a failed sync"))
            .is_err()
    );
}

#[test]
#[ignore = "requires the fault_sync.so research fixture"]
fn failed_sync_preserves_atomicity_and_closes_admission() {
    let injector = std::env::var_os("NAZO_BACKENDS_EIO_LIBRARY").unwrap();
    for mode in MODES {
        for boundary in 1..=1 {
            let dir = Directory::new();
            let db = open::<i64>(&dir.0, mode).unwrap();
            db.replace_many_owned(vec![("a".into(), 1), ("b".into(), 2)])
                .unwrap();
            drop(db);
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "fail_sync_writer", "--nocapture"])
                .env("NAZO_BACKENDS_WITNESS_DIR", &dir.0)
                .env("NAZO_BACKENDS_WITNESS_MODE", mode)
                .env("NAZO_EIO_MARKER", dir.0.join("inject-eio"))
                .env("NAZO_EIO_BOUNDARY", boundary.to_string())
                .env("LD_PRELOAD", &injector)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{mode}, {boundary}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let db = open::<i64>(&dir.0, mode).unwrap();
            let pair = ["a", "b"].map(|key| db.read(key, |v| *v.unwrap()).unwrap());
            assert!(
                pair == [1, 2] || pair == [12, 23],
                "{mode}, {boundary}: {pair:?}"
            );
        }
    }
}
