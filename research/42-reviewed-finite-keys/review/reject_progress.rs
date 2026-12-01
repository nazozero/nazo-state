#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Serialize, Serializer};
use std::fs;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct Native {
    value: u64,
    #[serde(skip)]
    _gate: Option<DropGate>,
}

impl Serialize for Native {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.value == 99 {
            Err(serde::ser::Error::custom("pre-journal rejection"))
        } else {
            serializer.serialize_u64(self.value)
        }
    }
}

struct DropGate {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Drop for DropGate {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        let _ = self.release.get_mut().unwrap().recv();
    }
}

fn native(value: u64) -> Native {
    Native { value, _gate: None }
}

#[test]
fn overlapping_writer_and_checkpoint_while_rejected_drop_waits() {
    let fixed = std::env::var("EXPECT_EARLY_PROGRESS").expect("set 0 or 1") == "1";
    let root = std::env::var_os("NAZO_TEST_DIRECTORY")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    for result_blocks in [false, true] {
        let path = root.join(format!(
            "nazo-reject-progress-{}-{result_blocks}",
            std::process::id()
        ));
        // One shard guarantees both writers conflict regardless of the random hash seed.
        let store = Arc::new(DurableStore::<u64, Native>::open_with_shards(&path, 1).unwrap());
        let deadline = Instant::now() + Duration::from_secs(3600);
        store.insert_until(1, native(10), deadline).unwrap();
        store.insert(2, native(20)).unwrap();
        let wal = path.join("state.wal");
        let before = fs::read(&wal).unwrap();
        let (entered, gate_ready) = mpsc::channel();
        let (release, proceed) = mpsc::channel();
        let writer = Arc::clone(&store);
        let rejected = thread::spawn(move || {
            let mut gate = Some(DropGate {
                entered,
                release: Mutex::new(proceed),
            });
            let result = writer.transaction([1, 2], |_| {
                let bad = Native {
                    value: 99,
                    _gate: if result_blocks { None } else { gate.take() },
                };
                ([Change::Delete, Change::set(bad)], gate.take())
            });
            assert!(result.is_err());
        });
        gate_ready.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(fs::read(&wal).unwrap(), before);
        let (start, started) = mpsc::channel();
        let (done, committed) = mpsc::channel();
        let writer = Arc::clone(&store);
        let accepted = thread::spawn(move || {
            start.send(()).unwrap();
            writer
                .transaction([2, 1], |entries| {
                    let [b, a] = entries.map(Option::unwrap);
                    assert_eq!(
                        (a.value.value, a.expires_at, b.value.value),
                        (10, Some(deadline), 20)
                    );
                    ([Change::Delete, Change::set(native(31))], ())
                })
                .unwrap();
            writer.checkpoint().unwrap();
            done.send(()).unwrap();
        });
        started.recv_timeout(Duration::from_secs(10)).unwrap();
        let early = committed
            .recv_timeout(if fixed {
                Duration::from_secs(10)
            } else {
                Duration::from_millis(250)
            })
            .is_ok();
        release.send(()).unwrap();
        rejected.join().unwrap();
        accepted.join().unwrap();
        assert_eq!(
            early, fixed,
            "conflicting commit and checkpoint completed before Drop returned"
        );
        drop(store);
        let reopened = DurableStore::<u64, Native>::open_with_shards(&path, 1).unwrap();
        let pair = reopened
            .transaction([1, 2], |entries| {
                (
                    [Change::Keep, Change::Keep],
                    entries.map(|v| v.map(|e| (e.value.value, e.expires_at))),
                )
            })
            .unwrap();
        assert_eq!(pair, [Some((31, None)), None]);
        drop(reopened);
        fs::remove_dir_all(path).unwrap();
        eprintln!(
            "result_blocks={result_blocks} committed_and_checkpointed_before_release={early}"
        );
    }
}
