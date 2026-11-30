#![cfg(all(feature = "persistence", unix))]

//! Public-API, multi-caller recovery oracle. Child processes use real syncs.
//! SIGKILL preserves kernel caches and is not a physical power-loss test.

use nazo_state::{Change, DurableStore};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const WORKERS: usize = 4;
const PER_WORKER: usize = 128;
const DATA_KEYS: u64 = (WORKERS * 2) as u64;
const WITNESS_BASE: u64 = 1_000_000;
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let parent = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("target/crash-tests"));
        Self(parent.join(format!(
            "nazo-concurrent-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn emit(event: &str) {
    let mut out = io::stdout().lock();
    writeln!(out, "NS_EVENT {event}").unwrap();
    out.flush().unwrap();
}

fn payload(id: u64, key: u64, size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size.max(24)];
    bytes[..8].copy_from_slice(&id.to_le_bytes());
    bytes[8..16].copy_from_slice(&key.to_le_bytes());
    for (i, byte) in bytes.iter_mut().enumerate().skip(16) {
        *byte = (id.wrapping_mul(37) ^ key.wrapping_mul(19) ^ i as u64) as u8;
    }
    bytes
}

fn version(value: Option<&Vec<u8>>) -> u64 {
    value.map_or(0, |bytes| {
        u64::from_le_bytes(bytes[..8].try_into().unwrap())
    })
}

#[derive(Clone, Debug)]
struct Witness {
    id: u64,
    keys: [u64; 2],
    previous: [u64; 2],
}
impl Witness {
    fn encode(&self, size: usize) -> Vec<u8> {
        let mut bytes = payload(self.id, WITNESS_BASE, size.max(64));
        for (i, n) in [
            self.id,
            self.keys[0],
            self.keys[1],
            self.previous[0],
            self.previous[1],
        ]
        .into_iter()
        .enumerate()
        {
            bytes[i * 8..i * 8 + 8].copy_from_slice(&n.to_le_bytes());
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Self {
        assert!(bytes.len() >= 64, "short transaction witness");
        let fields: [u64; 5] = std::array::from_fn(|i| {
            u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap())
        });
        Self {
            id: fields[0],
            keys: [fields[1], fields[2]],
            previous: [fields[3], fields[4]],
        }
    }
}

fn companion(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().rev().map(|byte| byte ^ 0xa7).collect()
}

#[test]
#[ignore = "subprocess entrypoint for concurrent crash recovery"]
fn concurrent_writer() {
    let directory = PathBuf::from(std::env::var_os("NAZO_CONCURRENT_DIRECTORY").unwrap());
    let size: usize = std::env::var("NAZO_CONCURRENT_SIZE")
        .unwrap()
        .parse()
        .unwrap();
    let with_checkpoint = std::env::var("NAZO_CONCURRENT_CHECKPOINT").unwrap() == "1";
    let store = Arc::new(DurableStore::<u64, Vec<u8>>::open_with_shards(directory, 256).unwrap());
    let start = Arc::new(Barrier::new(WORKERS));
    let done = Arc::new(AtomicBool::new(false));
    let checkpoint = with_checkpoint.then(|| {
        let store = Arc::clone(&store);
        let done = Arc::clone(&done);
        thread::spawn(move || {
            loop {
                store.checkpoint().unwrap();
                emit("CHECKPOINT");
                if done.load(Ordering::Acquire) {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
        })
    });
    let writers: Vec<_> = (0..WORKERS)
        .map(|worker| {
            let store = Arc::clone(&store);
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                for index in 0..PER_WORKER {
                    let id = (worker * PER_WORKER + index + 1) as u64;
                    let first = (worker * 2) as u64;
                    let second = if index % 3 == 0 {
                        (((worker + 1) % WORKERS) * 2 + 1) as u64
                    } else {
                        first + 1
                    };
                    emit(&format!("START {id}"));
                    store
                        .transaction(
                            [
                                first,
                                second,
                                WITNESS_BASE + id * 2,
                                WITNESS_BASE + id * 2 + 1,
                            ],
                            |entries| {
                                assert!(entries[2].is_none() && entries[3].is_none());
                                let witness = Witness {
                                    id,
                                    keys: [first, second],
                                    previous: [
                                        version(entries[0].map(|entry| entry.value)),
                                        version(entries[1].map(|entry| entry.value)),
                                    ],
                                }
                                .encode(size);
                                let other = companion(&witness);
                                (
                                    [
                                        Change::set(payload(id, first, size)),
                                        Change::set(payload(id, second, size)),
                                        Change::set(witness),
                                        Change::set(other),
                                    ],
                                    (),
                                )
                            },
                        )
                        .unwrap();
                    emit(&format!("ACK {id}"));
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    done.store(true, Ordering::Release);
    if let Some(checkpoint) = checkpoint {
        checkpoint.join().unwrap();
    }
    loop {
        thread::park();
    }
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn record_event(
    line: &str,
    started: &mut BTreeSet<u64>,
    acknowledged: &mut BTreeSet<u64>,
    checkpoints: &mut usize,
) {
    let Some(event) = line.split_once("NS_EVENT ").map(|(_, event)| event.trim()) else {
        return;
    };
    if let Some(id) = event.strip_prefix("START ") {
        assert!(started.insert(id.parse().unwrap()), "duplicate START");
    } else if let Some(id) = event.strip_prefix("ACK ") {
        let id = id.parse().unwrap();
        assert!(started.contains(&id), "ACK has no preceding START");
        assert!(acknowledged.insert(id), "duplicate ACK");
    } else if event == "CHECKPOINT" {
        *checkpoints += 1;
    }
}

fn verify_recovered(
    directory: &Path,
    started: &BTreeSet<u64>,
    acknowledged: &BTreeSet<u64>,
    size: usize,
    evidence: Option<&Path>,
) -> usize {
    let store = DurableStore::<u64, Vec<u8>>::open_with_shards(directory, 256).unwrap();
    if let Some(evidence) = evidence {
        let keys = (0..DATA_KEYS).chain(
            (1..=(WORKERS * PER_WORKER) as u64)
                .flat_map(|id| [WITNESS_BASE + id * 2, WITNESS_BASE + id * 2 + 1]),
        );
        let records: Vec<_> = keys
            .filter_map(|key| {
                store
                    .read(&key, |value| value.cloned())
                    .unwrap()
                    .map(|value| (key, value))
            })
            .collect();
        let mut snapshot = fs::File::create(evidence.join("recovered-state.bin")).unwrap();
        snapshot.write_all(b"NSSTATE1").unwrap();
        snapshot
            .write_all(&(records.len() as u64).to_le_bytes())
            .unwrap();
        for (key, value) in &records {
            snapshot.write_all(&key.to_le_bytes()).unwrap();
            snapshot
                .write_all(&(value.len() as u64).to_le_bytes())
                .unwrap();
            snapshot.write_all(value).unwrap();
        }
        // Include the actual resident count independently of the enumerated
        // snapshot, so an extra unexpected entry cannot be hidden by the export.
        fs::write(
            evidence.join("resident-count.txt"),
            store.resident_len().unwrap().to_string(),
        )
        .unwrap();
    }
    let mut recovered = BTreeMap::new();
    for id in 1..=(WORKERS * PER_WORKER) as u64 {
        let left = store
            .read(&(WITNESS_BASE + id * 2), |value| value.cloned())
            .unwrap();
        let right = store
            .read(&(WITNESS_BASE + id * 2 + 1), |value| value.cloned())
            .unwrap();
        match (left, right) {
            (None, None) => assert!(!acknowledged.contains(&id), "ACKed transaction {id} lost"),
            (Some(left), Some(right)) => {
                assert!(
                    started.contains(&id),
                    "recovered a transaction never invoked"
                );
                let witness = Witness::decode(&left);
                assert_eq!(witness.id, id);
                assert!(witness.keys.iter().all(|key| *key < DATA_KEYS));
                assert_ne!(witness.keys[0], witness.keys[1]);
                assert_eq!(left, witness.encode(size), "incomplete witness payload");
                assert_eq!(right, companion(&left), "incomplete companion payload");
                recovered.insert(id, witness);
            }
            _ => panic!("transaction {id} recovered only one unique witness"),
        }
    }
    assert!(acknowledged.iter().all(|id| recovered.contains_key(id)));
    let mut successors = BTreeMap::new();
    for witness in recovered.values() {
        for (key, previous) in witness.keys.into_iter().zip(witness.previous) {
            if previous != 0 {
                let predecessor = recovered
                    .get(&previous)
                    .expect("recovered dependency is missing");
                assert!(
                    predecessor.keys.contains(&key),
                    "predecessor did not touch this key"
                );
            }
            assert!(
                successors.insert((key, previous), witness.id).is_none(),
                "forked per-key history"
            );
        }
    }
    // Numeric IDs precede lock acquisition; only the recorded dependency graph
    // defines a valid replay order. Independent transactions may reorder.
    let mut applied = BTreeSet::from([0]);
    while applied.len() != recovered.len() + 1 {
        let before = applied.len();
        for witness in recovered.values() {
            if witness.previous.iter().all(|id| applied.contains(id)) {
                applied.insert(witness.id);
            }
        }
        assert!(
            applied.len() > before,
            "cyclic or incomplete recovered transaction order"
        );
    }
    for key in 0..DATA_KEYS {
        let mut last = 0;
        let mut seen = 0;
        while let Some(next) = successors.get(&(key, last)) {
            last = *next;
            seen += 1;
            assert!(seen <= recovered.len(), "cyclic per-key history");
        }
        assert_eq!(
            seen,
            recovered
                .values()
                .filter(|witness| witness.keys.contains(&key))
                .count()
        );
        let actual = store.read(&key, |value| value.cloned()).unwrap();
        assert_eq!(
            actual,
            (last != 0).then(|| payload(last, key, size)),
            "wrong final payload for key {key}"
        );
    }
    assert_eq!(
        store.resident_len().unwrap(),
        recovered.len() * 2
            + (0..DATA_KEYS)
                .filter(|key| successors.contains_key(&(*key, 0)))
                .count()
    );
    // A successful checkpoint and a second independent open must not change the
    // recovered witness set or dependency-closed state.
    store.checkpoint().unwrap();
    drop(store);
    let store = DurableStore::<u64, Vec<u8>>::open(directory).unwrap();
    for (id, witness) in &recovered {
        assert_eq!(
            store
                .read(&(WITNESS_BASE + id * 2), |value| value.cloned())
                .unwrap(),
            Some(witness.encode(size))
        );
        assert_eq!(
            store
                .read(&(WITNESS_BASE + id * 2 + 1), |value| value.cloned())
                .unwrap(),
            Some(companion(&witness.encode(size)))
        );
    }
    store.insert(WITNESS_BASE - 1, vec![0x91, 0x82]).unwrap();
    drop(store);
    let store = DurableStore::<u64, Vec<u8>>::open(directory).unwrap();
    assert_eq!(
        store
            .read(&(WITNESS_BASE - 1), |value| value.cloned())
            .unwrap(),
        Some(vec![0x91, 0x82])
    );
    recovered.len()
}

#[test]
fn concurrent_acknowledgements_preserve_atomic_witnesses_and_dependencies() {
    for (size, with_checkpoint, kill_after) in [
        (64, false, 3),
        (64, false, 17),
        (4096, false, 257),
        (64, true, 17),
        (4096, true, 257),
    ] {
        let directory = Directory::new();
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "concurrent_writer",
                    "--nocapture",
                    "--format=terse",
                ])
                .env("NAZO_CONCURRENT_DIRECTORY", &directory.0)
                .env("NAZO_CONCURRENT_SIZE", size.to_string())
                .env(
                    "NAZO_CONCURRENT_CHECKPOINT",
                    if with_checkpoint { "1" } else { "0" },
                )
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                if line.ends_with('\n') && sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut started = BTreeSet::new();
        let mut acknowledged = BTreeSet::new();
        let mut checkpoints = 0;
        let mut raw_ledger = String::new();
        while acknowledged.len() < kill_after || (with_checkpoint && checkpoints == 0) {
            let line = receiver
                .recv_timeout(Duration::from_secs(30))
                .expect("writer stopped before crash trigger");
            record_event(&line, &mut started, &mut acknowledged, &mut checkpoints);
            raw_ledger.push_str(&line);
        }
        child.0.kill().unwrap();
        assert_eq!(
            child.0.wait().unwrap().signal(),
            Some(9),
            "must actually terminate with SIGKILL"
        );
        reader.join().unwrap();
        for line in receiver.try_iter() {
            record_event(&line, &mut started, &mut acknowledged, &mut checkpoints);
            raw_ledger.push_str(&line);
        }
        // Each caller has at most one invoked-but-unacknowledged transaction.
        for worker in 0..WORKERS {
            let lo = (worker * PER_WORKER + 1) as u64;
            let hi = ((worker + 1) * PER_WORKER) as u64;
            assert!(started.range(lo..=hi).count() <= acknowledged.range(lo..=hi).count() + 1);
        }
        let evidence = std::env::var_os("NAZO_CONCURRENT_EVIDENCE").map(|root| {
            let path = PathBuf::from(root).join(format!("value{size}-checkpoint{}-ack{kill_after}", u8::from(with_checkpoint)));
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("writer.stdout"), raw_ledger).unwrap();
            fs::write(path.join("input.json"), format!(
                "{{\"value_bytes\":{size},\"checkpoint\":{with_checkpoint},\"kill_after\":{kill_after},\"signal\":9,\"workers\":{WORKERS},\"per_worker\":{PER_WORKER},\"started\":{},\"acknowledged\":{},\"checkpoints\":{checkpoints}}}\n",
                started.len(), acknowledged.len()
            )).unwrap();
            path
        });
        let recovered = verify_recovered(
            &directory.0,
            &started,
            &acknowledged,
            size,
            evidence.as_deref(),
        );
        if let Some(evidence) = evidence {
            fs::write(
                evidence.join("rust-oracle.json"),
                format!("{{\"passed\":true,\"recovered_transactions\":{recovered}}}\n"),
            )
            .unwrap();
        }
    }
}

fn wait_file(path: &Path) {
    let until = Instant::now() + Duration::from_secs(25);
    while !path.exists() {
        assert!(
            Instant::now() < until,
            "fault controller did not create {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(1));
    }
}

// Observe two distinct protected shards using only the public API. No random
// assumption about u64 key placement is used by the concurrent fault schedules.
fn independent_key(store: &Arc<DurableStore<u64, Vec<u8>>>) -> u64 {
    let (held_sender, held) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let first_store = Arc::clone(store);
    let first = thread::spawn(move || {
        first_store
            .update(0, |_| {
                held_sender.send(()).unwrap();
                released.recv().unwrap();
                (Change::Keep, ())
            })
            .unwrap();
    });
    held.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut readers = Vec::new();
    let mut selected = None;
    for key in 1..=64u64 {
        let (ready_sender, ready) = mpsc::channel();
        let next = Arc::clone(store);
        readers.push(thread::spawn(move || {
            next.read(&key, |_| ()).unwrap();
            let _ = ready_sender.send(());
        }));
        if ready.recv_timeout(Duration::from_millis(50)).is_ok() {
            selected = Some(key);
            break;
        }
    }
    release.send(()).unwrap();
    first.join().unwrap();
    for reader in readers {
        reader.join().unwrap();
    }
    selected.expect("could not observe an independent shard within the correctness-test deadline")
}

fn assert_failed(store: &DurableStore<u64, Vec<u8>>) {
    assert!(store.read(&0, |value| value.cloned()).is_err());
    assert!(store.prepare_read(&0).read(|value| value.cloned()).is_err());
    assert!(store.insert(91, vec![1]).is_err());
    assert!(store.insert_if_absent(92, vec![1], None).is_err());
    assert!(store.update(0, |_| (Change::Keep, ())).is_err());
    assert!(store.remove(0).is_err());
    assert!(
        store
            .transaction([11, 12], |_| ([Change::Keep, Change::Keep], ()))
            .is_err()
    );
    assert!(store.set_expiration(&0, None).is_err());
    assert!(store.checkpoint().is_err());
    assert!(store.sweep(1).is_err());
    assert!(store.shrink_to_fit().is_err());
    assert!(store.resident_len().is_err());
}

#[test]
#[ignore = "subprocess entrypoint controlled by the Linux syscall fault runner"]
fn fault_actor() {
    let root = PathBuf::from(std::env::var_os("NAZO_FAULT_ROOT").unwrap());
    let mode = std::env::var("NAZO_FAULT_MODE").unwrap();
    let directory = root.join("store");
    let store = Arc::new(DurableStore::<u64, Vec<u8>>::open_with_shards(&directory, 256).unwrap());
    store.insert(0, payload(0, 0, 64)).unwrap();
    if mode == "open-dup" {
        drop(store);
        fs::write(root.join("armed"), []).unwrap();
        assert!(DurableStore::<u64, Vec<u8>>::open(&directory).is_err());
        fs::remove_file(root.join("armed")).unwrap();
        let recovered = DurableStore::<u64, Vec<u8>>::open(&directory).unwrap();
        assert_eq!(
            recovered.read(&0, |value| value.cloned()).unwrap(),
            Some(payload(0, 0, 64))
        );
        recovered.insert(90, vec![3, 4, 5]).unwrap();
        drop(recovered);
        let recovered = DurableStore::<u64, Vec<u8>>::open(&directory).unwrap();
        assert_eq!(
            recovered.read(&90, |value| value.cloned()).unwrap(),
            Some(vec![3, 4, 5])
        );
        emit("OPEN_DUP_PASS");
        emit("FAULT_PASS");
        return;
    }
    if mode == "error-race" || mode == "reverse" {
        let other = independent_key(&store);
        store.insert(other, payload(0, other, 64)).unwrap();
        fs::write(root.join("armed"), []).unwrap();
        let first = Arc::clone(&store);
        let a = thread::spawn(move || {
            let result = first.insert(0, payload(1, 0, 64));
            emit(&format!(
                "RESULT A {}",
                if result.is_ok() { "OK" } else { "ERR" }
            ));
            result.is_ok()
        });
        wait_file(&root.join("first-sync-held"));
        let second = Arc::clone(&store);
        let b = thread::spawn(move || {
            let result = second.insert(other, payload(2, other, 64));
            emit(&format!(
                "RESULT B {}",
                if result.is_ok() { "OK" } else { "ERR" }
            ));
            result.is_ok()
        });
        let result_a = a.join().unwrap();
        let result_b = b.join().unwrap();
        if mode == "error-race" {
            assert!(
                !result_a && !result_b,
                "an epoch acknowledged before all sync results were classified"
            );
            assert_failed(&store);
            emit("FAILSTOP_PASS");
        } else {
            assert!(result_a && result_b);
            assert_eq!(
                store.read(&0, |value| value.cloned()).unwrap(),
                Some(payload(1, 0, 64))
            );
            assert_eq!(
                store.read(&other, |value| value.cloned()).unwrap(),
                Some(payload(2, other, 64))
            );
            emit("REVERSE_PASS");
        }
        drop(store);
        let recovered = DurableStore::<u64, Vec<u8>>::open(directory).unwrap();
        // The interposer deliberately completed both real syncs before the
        // synthetic error; recovery is therefore allowed to retain both Errs.
        assert_eq!(
            recovered.read(&0, |value| value.cloned()).unwrap(),
            Some(payload(1, 0, 64))
        );
        assert_eq!(
            recovered.read(&other, |value| value.cloned()).unwrap(),
            Some(payload(2, other, 64))
        );
    } else {
        fs::write(root.join("armed"), []).unwrap();
        let checkpoint = mode.starts_with("cp-");
        let result = if checkpoint {
            store.checkpoint()
        } else {
            store.insert(0, payload(7, 0, 4096)).map(|_| ())
        };
        let expected_success = mode == "write-short" || mode == "write-eintr";
        assert_eq!(
            result.is_ok(),
            expected_success,
            "unexpected operation result in {mode}: {result:?}"
        );
        emit(&format!(
            "RESULT SINGLE {}",
            if result.is_ok() { "OK" } else { "ERR" }
        ));
        if !expected_success {
            assert_failed(&store);
            emit("FAILSTOP_PASS");
        }
        drop(store);
        // Disarm fault injection before reopening; this is one failure episode.
        fs::remove_file(root.join("armed")).unwrap();
        let recovered = DurableStore::<u64, Vec<u8>>::open(directory).unwrap();
        let value = recovered.read(&0, |value| value.cloned()).unwrap().unwrap();
        if expected_success || mode == "sync-eio" {
            assert_eq!(value, payload(7, 0, 4096));
        } else {
            assert_eq!(value, payload(0, 0, 64));
        }
        recovered.insert(90, vec![3, 4, 5]).unwrap();
    }
    emit("FAULT_PASS");
}
