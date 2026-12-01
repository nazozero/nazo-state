#![cfg(feature = "persistence")]

//! Real-file tests for independent transaction logs. Process kills exercise the
//! recovery/ACK contract, not device-cache loss or hardware power failure.

use nazo_state::{Change, DurableStore};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CALLERS: usize = 4;
const PER_CALLER: usize = 32;
const VALUE_BYTES: usize = 4096;
static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let id = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        Self(root.join(format!("nazo-parallel-{}-{id}", std::process::id())))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(path: &Path) -> DurableStore<String, Vec<u8>> {
    DurableStore::open_parallel_with_shards(path, 256).unwrap()
}

fn value(owner: usize, sequence: usize) -> Vec<u8> {
    let mut bytes = vec![0; VALUE_BYTES];
    bytes[..8].copy_from_slice(&(owner as u64).to_le_bytes());
    bytes[8..16].copy_from_slice(&(sequence as u64).to_le_bytes());
    for (i, byte) in bytes.iter_mut().enumerate().skip(16) {
        *byte =
            ((i.wrapping_mul(31) ^ owner.wrapping_mul(67) ^ sequence.wrapping_mul(17)) & 255) as u8;
    }
    bytes
}

fn version(bytes: &[u8]) -> usize {
    assert_eq!(bytes.len(), VALUE_BYTES);
    u64::from_le_bytes(bytes[8..16].try_into().unwrap()) as usize
}

fn read(store: &DurableStore<String, Vec<u8>>, key: &str) -> Option<Vec<u8>> {
    store.read(key, |v| v.cloned()).unwrap()
}

#[test]
fn four_callers_preserve_dependency_order_through_checkpoint_and_reopen() {
    let directory = Directory::new();
    const ROUNDS: usize = 16;
    {
        let store = Arc::new(open(&directory.0));
        let barrier = Arc::new(Barrier::new(CALLERS));
        thread::scope(|scope| {
            for owner in 0..CALLERS {
                let store = Arc::clone(&store);
                let barrier = Arc::clone(&barrier);
                scope.spawn(move || {
                    barrier.wait();
                    for sequence in 1..=ROUNDS {
                        let next = value(owner, sequence);
                        store
                            .transaction(
                                [format!("left:{owner}"), format!("right:{owner}")],
                                |entries| {
                                    assert_eq!(
                                        entries[0].map(|e| e.value),
                                        entries[1].map(|e| e.value)
                                    );
                                    assert_eq!(
                                        entries[0].map_or(0, |e| version(e.value)),
                                        sequence - 1
                                    );
                                    ([Change::set(next.clone()), Change::set(next)], ())
                                },
                            )
                            .unwrap();
                        // These transactions form real dependencies while the
                        // per-caller pairs above remain independently eligible.
                        store
                            .transaction(["shared:left".into(), "shared:right".into()], |entries| {
                                assert_eq!(
                                    entries[0].map(|e| e.value),
                                    entries[1].map(|e| e.value)
                                );
                                let next =
                                    value(CALLERS, entries[0].map_or(0, |e| version(e.value)) + 1);
                                ([Change::set(next.clone()), Change::set(next)], ())
                            })
                            .unwrap();
                    }
                });
            }
        });
        store
            .insert("removed-before-checkpoint".into(), value(7, 7))
            .unwrap();
        store.remove("removed-before-checkpoint".into()).unwrap();
        store.checkpoint().unwrap();
        store
            .insert("after-checkpoint".into(), value(8, 8))
            .unwrap();
    }
    for reopen in 0..3 {
        let store = open(&directory.0);
        for owner in 0..CALLERS {
            for side in ["left", "right"] {
                assert_eq!(
                    read(&store, &format!("{side}:{owner}")),
                    Some(value(owner, ROUNDS))
                );
            }
        }
        for key in ["shared:left", "shared:right"] {
            assert_eq!(read(&store, key), Some(value(CALLERS, CALLERS * ROUNDS)));
        }
        assert_eq!(read(&store, "removed-before-checkpoint"), None);
        assert_eq!(read(&store, "after-checkpoint"), Some(value(8, 8)));
        if reopen > 0 {
            assert_eq!(read(&store, "restart-write"), Some(value(9, reopen - 1)));
        }
        store
            .insert("restart-write".into(), value(9, reopen))
            .unwrap();
        if reopen == 1 {
            store.checkpoint().unwrap();
        }
    }
}

#[test]
fn opening_the_other_log_format_never_silently_creates_an_empty_store() {
    let parallel = Directory::new();
    {
        let store = open(&parallel.0);
        store.insert("kept".into(), value(1, 1)).unwrap();
    }
    assert!(DurableStore::<String, Vec<u8>>::open(&parallel.0).is_err());
    assert_eq!(read(&open(&parallel.0), "kept"), Some(value(1, 1)));

    let serial = Directory::new();
    {
        let store = DurableStore::<String, Vec<u8>>::open(&serial.0).unwrap();
        store.insert("kept".into(), value(2, 2)).unwrap();
    }
    assert!(DurableStore::<String, Vec<u8>>::open_parallel_with_shards(&serial.0, 256).is_err());
    let store = DurableStore::<String, Vec<u8>>::open(&serial.0).unwrap();
    assert_eq!(read(&store, "kept"), Some(value(2, 2)));
}

fn announce(line: &str) {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{line}").unwrap();
    stdout.flush().unwrap();
}

#[test]
#[ignore = "subprocess entrypoint for the parallel process-kill test"]
fn parallel_crash_writer() {
    let directory = PathBuf::from(std::env::var_os("NAZO_PARALLEL_CRASH_DIR").unwrap());
    let store = Arc::new(open(&directory));
    let barrier = Arc::new(Barrier::new(CALLERS + 1));
    let handles: Vec<_> = (0..CALLERS)
        .map(|owner| {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                for sequence in 0..PER_CALLER {
                    store
                        .transaction(
                            [
                                format!("token:{owner}:{sequence}"),
                                format!("receipt:{owner}:{sequence}"),
                                format!("last:{owner}"),
                            ],
                            |entries| {
                                let expected = value(owner, sequence);
                                assert_eq!(entries[0].unwrap().value, &expected);
                                assert!(entries[1].is_none());
                                match entries[2] {
                                    None => assert_eq!(sequence, 0),
                                    Some(prior) => {
                                        assert_eq!(prior.value, &value(owner, sequence - 1))
                                    }
                                }
                                (
                                    [
                                        Change::Delete,
                                        Change::set(expected.clone()),
                                        Change::set(expected),
                                    ],
                                    (),
                                )
                            },
                        )
                        .unwrap();
                    announce(&format!("ACK {owner} {sequence}"));
                }
            })
        })
        .collect();
    announce("NAZO_PARALLEL_READY");
    barrier.wait();
    for handle in handles {
        handle.join().unwrap();
    }
    loop {
        thread::park();
    }
}

struct Writer {
    child: Child,
    output: mpsc::Receiver<String>,
    reader: Option<JoinHandle<()>>,
}

impl Writer {
    fn start(directory: &Path) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "parallel_crash_writer",
                "--nocapture",
            ])
            .env("NAZO_PARALLEL_CRASH_DIR", directory)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match input.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        // A partially emitted line is not an observed ACK.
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
            .expect("parallel writer stalled")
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
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn acknowledgement(line: &str) -> Option<(usize, usize)> {
    let mut words = line.trim().strip_prefix("ACK ")?.split_ascii_whitespace();
    let owner = words.next()?.parse().ok()?;
    let sequence = words.next()?.parse().ok()?;
    assert!(words.next().is_none());
    Some((owner, sequence))
}

#[test]
fn process_kill_preserves_every_ack_and_each_full_transaction_value() {
    for kill_after in [0, 1, 9, 33] {
        let directory = Directory::new();
        {
            let store = open(&directory.0);
            store
                .transaction(
                    std::array::from_fn::<_, { CALLERS * PER_CALLER }, _>(|i| {
                        format!("token:{}:{}", i / PER_CALLER, i % PER_CALLER)
                    }),
                    |_| {
                        (
                            std::array::from_fn(|i| {
                                Change::set(value(i / PER_CALLER, i % PER_CALLER))
                            }),
                            (),
                        )
                    },
                )
                .unwrap();
        }
        let mut writer = Writer::start(&directory.0);
        while !writer.line().contains("NAZO_PARALLEL_READY") {}
        let mut acknowledged = HashSet::new();
        while acknowledged.len() < kill_after {
            if let Some(ack) = acknowledgement(&writer.line()) {
                assert!(
                    acknowledged.insert(ack),
                    "duplicate observed acknowledgement"
                );
            }
        }
        for line in writer.kill() {
            if let Some(ack) = acknowledgement(&line) {
                assert!(
                    acknowledged.insert(ack),
                    "duplicate observed acknowledgement"
                );
            }
        }
        assert!(
            acknowledged
                .iter()
                .all(|&(owner, sequence)| owner < CALLERS && sequence < PER_CALLER)
        );
        let store = open(&directory.0);
        for owner in 0..CALLERS {
            let mut committed = 0usize;
            let mut saw_uncommitted = false;
            for sequence in 0..PER_CALLER {
                let token = read(&store, &format!("token:{owner}:{sequence}"));
                let receipt = read(&store, &format!("receipt:{owner}:{sequence}"));
                let expected = value(owner, sequence);
                match (token, receipt) {
                    (None, Some(receipt)) => {
                        assert_eq!(receipt, expected, "recovered only part of a 4 KiB value");
                        assert!(
                            !saw_uncommitted,
                            "a dependent transaction outlived its predecessor"
                        );
                        committed += 1;
                    }
                    (Some(token), None) => {
                        assert_eq!(token, expected);
                        assert!(
                            !acknowledged.contains(&(owner, sequence)),
                            "lost a successful ACK"
                        );
                        saw_uncommitted = true;
                    }
                    state => {
                        panic!("partial consume/receipt transaction {owner}:{sequence}: {state:?}")
                    }
                }
            }
            let last = read(&store, &format!("last:{owner}"));
            assert_eq!(
                last,
                committed
                    .checked_sub(1)
                    .map(|sequence| value(owner, sequence))
            );
        }
        // New writes after repair and a subsequent checkpoint must remain usable.
        store
            .insert("after-recovery".into(), value(10, kill_after))
            .unwrap();
        store.checkpoint().unwrap();
        drop(store);
        let reopened = open(&directory.0);
        assert_eq!(
            read(&reopened, "after-recovery"),
            Some(value(10, kill_after))
        );
    }
}

type FaultStore = DurableStore<u64, Vec<u8>>;

fn independent_key<const N: usize>(store: &Arc<FaultStore>, held_keys: [u64; N]) -> u64 {
    for candidate in 2..258 {
        if held_keys.contains(&candidate) {
            continue;
        }
        let independent = thread::scope(|scope| {
            let (entered_tx, entered_rx) = mpsc::sync_channel(1);
            let (release_tx, release_rx) = mpsc::sync_channel(1);
            let (probe_tx, probe_rx) = mpsc::sync_channel(1);
            let held_store = Arc::clone(store);
            let holder = scope.spawn(move || {
                held_store
                    .transaction(held_keys, |_| {
                        entered_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                        (std::array::from_fn(|_| Change::Keep), ())
                    })
                    .unwrap();
            });
            entered_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let probe_store = Arc::clone(store);
            let probe = scope.spawn(move || {
                probe_store.read(&candidate, |_| ()).unwrap();
                probe_tx.send(()).unwrap();
            });
            // Completion before releasing the write guard proves that this
            // key is in another shard. A scheduling delay only causes retry.
            let independent = probe_rx.recv_timeout(Duration::from_millis(100)).is_ok();
            release_tx.send(()).unwrap();
            holder.join().unwrap();
            probe.join().unwrap();
            independent
        });
        if independent {
            return candidate;
        }
    }
    panic!("could not establish an independent key");
}

fn assert_fail_closed(store: &FaultStore, key: u64) {
    assert!(store.read(&key, |_| ()).is_err());
    assert!(store.prepare_read(&key).read(|_| ()).is_err());
    assert!(store.insert(9000, value(99, 1)).is_err());
    assert!(store.update(key, |_| (Change::Keep, ())).is_err());
    assert!(store.transaction([key], |_| ([Change::Keep], ())).is_err());
    assert!(store.sweep(1).is_err());
    assert!(store.resident_len().is_err());
    assert!(store.checkpoint().is_err());
    announce("FAIL_CLOSED");
}

fn wait_for_file(path: &Path) {
    let until = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(
            Instant::now() < until,
            "fault controller did not create {}",
            path.display()
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn linux_thread_id() -> String {
    fs::read_link("/proc/thread-self")
        .expect("admission fault tests require Linux procfs")
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}

/// B has already entered its callback under a verified independent shard lock.
/// A is in the interposer's held sync, and C does not yet exist. There is no
/// competing store/state-lock owner or blocking user callback for B here.
/// Observe its actual kernel wait instead of treating a fixed sleep as proof
/// that the singleton has reached the coordinator. Unavailable procfs/wchan is
/// an explicit failed qualification, never silently replaced by a time delay.
fn wait_for_singleton_futex(root: &Path, tid: &str, result: &mpsc::Receiver<io::Result<()>>) {
    let until = Instant::now() + Duration::from_secs(10);
    let path = format!("/proc/self/task/{tid}/wchan");
    loop {
        assert!(
            matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "singleton B completed while unrelated A was still held"
        );
        let wchan = fs::read_to_string(&path)
            .expect("cannot qualify B's kernel wait; no timing-only fallback");
        if wchan.contains("futex") {
            fs::write(
                root.join("b-pending-futex.txt"),
                format!("tid={tid}\nwchan={wchan}"),
            )
            .unwrap();
            assert!(!root.join("release-first").exists());
            assert!(!root.join("second-sync-complete").exists());
            announce("S4_SINGLETON_PENDING_FUTEX");
            return;
        }
        assert!(
            Instant::now() < until,
            "B never reached a verifiable futex wait"
        );
        thread::yield_now();
    }
}

fn s4_admission_actor(
    root: &Path,
    directory: &Path,
    mode: &str,
    store: Arc<FaultStore>,
    keys: (u64, u64, Option<u64>),
) {
    let (key_a, key_b, key_c) = keys;
    let batch = mode == "s4-batch-reverse" || mode == "s4-batch-error";
    let delayed_error = mode == "s4-singleton-error" || mode == "s4-batch-error";
    assert!(matches!(
        mode,
        "s4-singleton-release" | "s4-singleton-error" | "s4-batch-reverse" | "s4-batch-error"
    ));
    let a_store = Arc::clone(&store);
    let (a_tx, a_rx) = mpsc::channel();
    let a = thread::spawn(move || {
        announce("START A");
        a_tx.send(a_store.insert(key_a, value(10, 1))).unwrap();
    });
    wait_for_file(&root.join("first-sync-held"));

    let b_store = Arc::clone(&store);
    let (b_callback_tx, b_callback_rx) = mpsc::sync_channel(1);
    let (b_tx, b_rx) = mpsc::channel();
    let b = thread::spawn(move || {
        announce("START B");
        let next = value(11, 1);
        let tid = linux_thread_id();
        let result = b_store.update(key_b, |_| {
            // A bounded channel with one initially empty slot cannot park this
            // sole send. After it, B returns immediately into persistence.
            b_callback_tx.send(tid).unwrap();
            (Change::set(next), ())
        });
        b_tx.send(result).unwrap();
    });
    let tid = b_callback_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("B did not enter its independent shard callback");
    wait_for_singleton_futex(root, &tid, &b_rx);

    let mut c = None;
    if batch {
        let key_c = key_c.expect("batch mode requires three verified independent shards");
        let c_store = Arc::clone(&store);
        let (c_tx, c_rx) = mpsc::channel();
        c = Some(thread::spawn(move || {
            announce("START C");
            c_tx.send(c_store.insert(key_c, value(12, 1))).unwrap();
        }));
        b_rx.recv_timeout(Duration::from_secs(10))
            .expect("B/C batch waited for unrelated held A")
            .unwrap();
        c_rx.recv_timeout(Duration::from_secs(10))
            .expect("C did not complete with B")
            .unwrap();
        assert!(matches!(a_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(!root.join("release-first").exists());
        assert!(root.join("second-sync-before-release").exists());
        assert!(!root.join("extra-sync-complete").exists());
        announce("ACK B");
        announce("ACK C");
        // The controller releases A only after both successful results, and
        // after observing exactly one other completed sync for this pair.
        announce("S4_BATCH_ACK_WHILE_A_HELD");
    } else {
        assert!(matches!(b_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        // This event deliberately acknowledges lost independent admission for
        // two callers. It asks the controller to finish/error A without adding C.
        announce("S4_SINGLETON_PENDING_WHILE_A_HELD");
    }

    let a_result = a_rx
        .recv_timeout(Duration::from_secs(20))
        .expect("controller did not release lane A");
    if delayed_error {
        assert_eq!(a_result.unwrap_err().raw_os_error(), Some(5));
        announce("RESULT A ERR");
    } else {
        a_result.unwrap();
        announce("RESULT A OK");
        announce("ACK A");
    }
    if !batch {
        let b_result = b_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("singleton remained stranded after the last active lane returned");
        if delayed_error {
            assert!(b_result.is_err());
            assert!(!root.join("second-sync-complete").exists());
            announce("RESULT B ERR WITHOUT_ADMISSION");
        } else {
            b_result.unwrap();
            assert!(root.join("second-sync-after-release").exists());
            assert!(!root.join("second-sync-before-release").exists());
            announce("ACK B AFTER_A_RELEASE");
        }
    }
    if delayed_error {
        assert_fail_closed(&store, key_b);
    }
    a.join().unwrap();
    b.join().unwrap();
    if let Some(c) = c {
        c.join().unwrap();
    }
    fs::remove_file(root.join("armed")).unwrap();
    drop(store);
    let reopened = FaultStore::open_parallel_with_shards(directory, 256).unwrap();
    // A's real sync succeeded before the synthetic delayed return/error. B is
    // absent only in the explicit singleton-error schedule, where it never had
    // permission to write. Already ACKed B/C remain durable if A later errors.
    assert_eq!(
        reopened.read(&key_a, |v| v.cloned()).unwrap(),
        Some(value(10, 1))
    );
    let b_version = usize::from(batch || !delayed_error);
    assert_eq!(
        reopened.read(&key_b, |v| v.cloned()).unwrap(),
        Some(value(11, b_version))
    );
    if let Some(key_c) = key_c {
        assert_eq!(
            reopened.read(&key_c, |v| v.cloned()).unwrap(),
            Some(value(12, 1))
        );
    }
    announce(if batch {
        "RECOVERED A=NEW B=NEW C=NEW"
    } else if delayed_error {
        "RECOVERED A=NEW B=OLD"
    } else {
        "RECOVERED A=NEW B=NEW"
    });
}

/// The research/parallel-faults runner starts this test under LD_PRELOAD.
/// The hook delays a real successful fsync return; it does not fake durability.
#[test]
#[ignore = "entrypoint for research/parallel-faults/run.py"]
fn parallel_fault_actor() {
    let root = PathBuf::from(std::env::var_os("NAZO_PARALLEL_FAULT_ROOT").unwrap());
    let mode = std::env::var("NAZO_PARALLEL_FAULT_MODE").unwrap();
    fs::create_dir_all(&root).unwrap();
    assert!(!root.join("armed").exists(), "stale armed marker");
    assert!(!root.join("first-sync-held").exists(), "stale sync marker");
    assert!(!root.join("release-first").exists(), "stale release marker");
    let directory = root.join("store");
    let store = Arc::new(FaultStore::open_parallel_with_shards(&directory, 256).unwrap());
    let key_a = 1;
    let key_b = independent_key(&store, [key_a]);
    let key_c = (mode == "s4-batch-reverse" || mode == "s4-batch-error")
        .then(|| independent_key(&store, [key_a, key_b]));
    store.insert(key_a, value(10, 0)).unwrap();
    store.insert(key_b, value(11, 0)).unwrap();
    if let Some(key_c) = key_c {
        store.insert(key_c, value(12, 0)).unwrap();
    }
    announce(&format!("READY A={key_a} B={key_b} C={key_c:?}"));
    fs::write(root.join("armed"), b"armed").unwrap();

    if mode.starts_with("s4-") {
        s4_admission_actor(&root, &directory, &mode, store, (key_a, key_b, key_c));
        return;
    }

    if mode == "reverse" || mode == "error-race" {
        let a_store = Arc::clone(&store);
        let (a_tx, a_rx) = mpsc::channel();
        let a = thread::spawn(move || {
            announce("START A");
            a_tx.send(a_store.insert(key_a, value(10, 1))).unwrap();
        });
        wait_for_file(&root.join("first-sync-held"));
        let b_store = Arc::clone(&store);
        let (b_tx, b_rx) = mpsc::channel();
        let b = thread::spawn(move || {
            announce("START B");
            b_tx.send(b_store.insert(key_b, value(11, 1))).unwrap();
        });
        b_rx.recv_timeout(Duration::from_secs(10))
            .expect("independent lane B waited for the held lane A")
            .unwrap();
        assert!(matches!(a_rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert!(
            !root.join("release-first").exists(),
            "A was released before B's ACK"
        );
        announce("ACK B");
        announce("B_ACK_WHILE_A_HELD");
        let result = a_rx
            .recv_timeout(Duration::from_secs(20))
            .expect("controller did not release lane A");
        if mode == "reverse" {
            result.unwrap();
            announce("RESULT A OK");
            announce("ACK A");
        } else {
            let error = result.unwrap_err();
            assert_eq!(error.raw_os_error(), Some(5), "expected synthetic EIO");
            announce("RESULT A ERR");
            assert_fail_closed(&store, key_b);
        }
        a.join().unwrap();
        b.join().unwrap();
        fs::remove_file(root.join("armed")).unwrap();
        drop(store);
        let reopened = FaultStore::open_parallel_with_shards(&directory, 256).unwrap();
        assert_eq!(
            reopened.read(&key_a, |v| v.cloned()).unwrap(),
            Some(value(10, 1))
        );
        assert_eq!(
            reopened.read(&key_b, |v| v.cloned()).unwrap(),
            Some(value(11, 1))
        );
        announce("RECOVERED A=NEW B=NEW");
        return;
    }

    assert!(matches!(
        mode.as_str(),
        "write-short" | "write-eintr" | "write-zero" | "write-eio" | "sync-eio"
    ));
    announce("START SINGLE");
    let result = store.transaction([key_a, key_b], |_| {
        ([Change::set(value(10, 1)), Change::set(value(11, 1))], ())
    });
    if mode == "write-short" || mode == "write-eintr" {
        result.unwrap();
        announce("RESULT SINGLE OK");
        announce("ACK SINGLE");
    } else {
        assert!(result.is_err(), "injected I/O failure was acknowledged");
        announce("RESULT SINGLE ERR");
        assert_fail_closed(&store, key_a);
    }
    fs::remove_file(root.join("armed")).unwrap();
    drop(store);
    let reopened = FaultStore::open_parallel_with_shards(&directory, 256).unwrap();
    let expected = usize::from(mode != "write-zero" && mode != "write-eio");
    assert_eq!(
        reopened.read(&key_a, |v| v.cloned()).unwrap(),
        Some(value(10, expected))
    );
    assert_eq!(
        reopened.read(&key_b, |v| v.cloned()).unwrap(),
        Some(value(11, expected))
    );
    announce(if expected == 1 {
        "RECOVERED BOTH=NEW"
    } else {
        "RECOVERED BOTH=OLD"
    });
}
