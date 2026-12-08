#![cfg(feature = "persistence")]

//! Process-kill recovery checks. These exercise real files and fsync, not a mock
//! journal, but do not claim to simulate controller caches or hardware power loss.

use nazo_state::{Change, DurableStore};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TOKENS: usize = 128;
const BULK_BYTES: usize = 8 * 1024 * 1024;
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target/crash-tests"));
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        Self(parent.join(format!("nazo-crash-{}-{id}", std::process::id())))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Writer {
    child: Child,
    output: Receiver<String>,
    reader: Option<JoinHandle<()>>,
}

impl Writer {
    fn start(directory: &Path, mode: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "crash_writer", "--nocapture"])
            .env("NAZO_CRASH_DIRECTORY", directory)
            .env("NAZO_CRASH_MODE", mode)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut stdout = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match stdout.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        // A process can die partway through printing an ACK.
                        // Only a complete line is an acknowledgement.
                        if line.ends_with('\n') && sender.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Self {
            child,
            output,
            reader: Some(reader),
        }
    }

    fn line(&self) -> String {
        self.output
            .recv_timeout(Duration::from_secs(20))
            .expect("crash-test writer did not produce the expected output")
    }

    fn wait_for(&self, marker: &str) {
        loop {
            if self.line().contains(marker) {
                return;
            }
        }
    }

    fn kill(&mut self) -> Vec<String> {
        self.child.kill().unwrap();
        assert!(!self.child.wait().unwrap().success());
        self.reader.take().unwrap().join().unwrap();
        self.output.try_iter().collect()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Keep assertion failures from leaving a live child holding the store.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn announce(line: &str) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{line}").unwrap();
    stdout.flush().unwrap();
}

fn acknowledged_index(line: &str) -> Option<usize> {
    line.trim().strip_prefix("ACK ")?.parse().ok()
}

#[test]
#[ignore = "subprocess entrypoint for the process-kill integration tests"]
fn crash_writer() {
    let directory = PathBuf::from(std::env::var_os("NAZO_CRASH_DIRECTORY").unwrap());
    match std::env::var("NAZO_CRASH_MODE").unwrap().as_str() {
        "consume" => {
            let store = DurableStore::open(&directory).unwrap();
            announce("NAZO_READY");
            for i in 0..TOKENS {
                store
                    .transaction([format!("token:{i}"), format!("receipt:{i}")], |entries| {
                        assert_eq!(entries[0].unwrap().value, &(i as u64).to_le_bytes());
                        assert!(entries[1].is_none());
                        (
                            [
                                Change::Delete,
                                Change::set((i as u64).to_le_bytes().to_vec()),
                            ],
                            (),
                        )
                    })
                    .unwrap();
                announce(&format!("ACK {i}"));
            }
            loop {
                thread::park();
            }
        }
        "checkpoint" => {
            let store = DurableStore::open(&directory).unwrap();
            store
                .transaction(["token", "receipt"], |entries| {
                    assert_eq!(entries[0].unwrap().value, &[7]);
                    assert!(entries[1].is_none());
                    ([Change::Delete, Change::set(vec![7])], ())
                })
                .unwrap();
            announce("NAZO_COMMIT_ACKNOWLEDGED");
            let mut generation = false;
            loop {
                // A clean checkpoint can reuse the previous cut. Keep creating
                // real replacements until the parent observes one and kills us.
                store
                    .insert(
                        b"checkpoint-generation".to_vec(),
                        vec![u8::from(generation)],
                    )
                    .unwrap();
                generation = !generation;
                store.checkpoint().unwrap();
            }
        }
        mode => panic!("unknown crash-test mode: {mode}"),
    }
}

#[test]
fn acknowledged_consumption_and_receipts_survive_kill_atomically() {
    // Kill at different acknowledgement counts. The next write can be absent or
    // fully committed; it may never leave only one half of consume + receipt.
    for kill_after in [0, 1, 7, 31] {
        let directory = Directory::new();
        {
            let store = DurableStore::open(&directory.0).unwrap();
            store
                .transaction(
                    std::array::from_fn::<_, TOKENS, _>(|i| format!("token:{i}")),
                    |_| {
                        (
                            std::array::from_fn(|i| Change::set((i as u64).to_le_bytes().to_vec())),
                            (),
                        )
                    },
                )
                .unwrap();
        }

        let mut writer = Writer::start(&directory.0, "consume");
        writer.wait_for("NAZO_READY");
        let mut acknowledged = Vec::new();
        while acknowledged.len() < kill_after {
            if let Some(index) = acknowledged_index(&writer.line()) {
                acknowledged.push(index);
            }
        }
        for line in writer.kill() {
            if let Some(index) = acknowledged_index(&line) {
                acknowledged.push(index);
            }
        }
        for (expected, actual) in acknowledged.iter().copied().enumerate() {
            assert_eq!(
                actual, expected,
                "acknowledgements must be a contiguous prefix"
            );
        }

        let recovered = DurableStore::open(&directory.0).unwrap();
        let mut committed = 0;
        let mut encountered_uncommitted = false;
        for i in 0..TOKENS {
            let token = recovered
                .read(format!("token:{i}").as_bytes(), |v| {
                    v.map(|v| u64::from_le_bytes(v.try_into().unwrap()))
                })
                .unwrap();
            let receipt = recovered
                .read(format!("receipt:{i}").as_bytes(), |v| {
                    v.map(|v| u64::from_le_bytes(v.try_into().unwrap()))
                })
                .unwrap();
            match (token, receipt) {
                (None, Some(value)) => {
                    assert_eq!(value, i as u64);
                    assert!(
                        !encountered_uncommitted,
                        "recovery must preserve commit order"
                    );
                    committed += 1;
                }
                (Some(value), None) => {
                    assert_eq!(value, i as u64);
                    encountered_uncommitted = true;
                }
                state => panic!("partial transaction after kill: token {i}: {state:?}"),
            }
        }
        assert!(
            committed >= acknowledged.len(),
            "an acknowledged commit was lost"
        );
        // Recovery must also leave the store usable for the next durable write.
        recovered
            .insert(b"after-recovery".to_vec(), 1u64.to_le_bytes().to_vec())
            .unwrap();
        drop(recovered);
        let reopened = DurableStore::open(&directory.0).unwrap();
        assert_eq!(
            reopened
                .read(b"after-recovery", |v| v
                    .map(|v| u64::from_le_bytes(v.try_into().unwrap())))
                .unwrap(),
            Some(1)
        );
    }
}

#[test]
fn kill_after_checkpoint_file_appears_preserves_acknowledged_state() {
    let directory = Directory::new();
    {
        let store = DurableStore::open(&directory.0).unwrap();
        store
            .transaction(["bulk", "token"], |_| {
                (
                    [Change::set(vec![0xa5; BULK_BYTES]), Change::set(vec![7])],
                    (),
                )
            })
            .unwrap();
    }
    let mut writer = Writer::start(&directory.0, "checkpoint");
    writer.wait_for("NAZO_COMMIT_ACKNOWLEDGED");
    let until = Instant::now() + Duration::from_secs(20);
    let pending = if cfg!(target_os = "linux") {
        "prefix.tmp"
    } else {
        "checkpoint.tmp"
    };
    while !directory.0.join(pending).exists() {
        assert!(
            Instant::now() < until,
            "checkpoint replacement was never observed"
        );
        assert!(
            writer.child.try_wait().unwrap().is_none(),
            "writer exited unexpectedly"
        );
        thread::sleep(Duration::from_micros(100));
    }
    writer.kill();

    let recovered = DurableStore::open(&directory.0).unwrap();
    assert!(recovered.read(b"token", |v| v.is_none()).unwrap());
    assert_eq!(
        recovered
            .read(b"receipt", |v| v.map(<[u8]>::to_vec))
            .unwrap(),
        Some(vec![7])
    );
    assert!(
        recovered
            .read(b"bulk", |v| {
                v.is_some_and(|v| v.len() == BULK_BYTES && v.iter().all(|byte| *byte == 0xa5))
            })
            .unwrap()
    );
    recovered.checkpoint().unwrap();
}
