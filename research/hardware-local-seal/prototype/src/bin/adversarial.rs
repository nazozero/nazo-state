//! Bounded adversarial evidence, not a throughput ranking.
#![forbid(unsafe_code)]

use hardware_local_seal::{group, native};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::time::{Duration, Instant};

const WIDTH: usize = 7;
const UPDATES_PER_WRITER: usize = 8_000;

fn expected(version: u16) -> [u16; WIDTH] {
    std::array::from_fn(|i| version.wrapping_add(i as u16))
}

struct Admitted {
    writer: group::Writer<WIDTH, true>,
    commits: usize,
}

#[derive(Default)]
struct WriterReceipt {
    commits: usize,
    lock_wait_ns: u128,
    max_lock_wait_ns: u128,
}

fn conflicts(writers: usize) {
    assert!(matches!(writers, 2 | 4));
    let started = Instant::now();
    let deadline = started + Duration::from_secs(7);
    let (writer, reader) = group::new::<WIDTH, true>(expected(0));
    let admitted = Mutex::new(Admitted { writer, commits: 0 });
    let done = AtomicBool::new(false);
    let timed_out = AtomicBool::new(false);
    let barrier = Barrier::new(writers + 3 + 1);
    let (receipts, observations) = std::thread::scope(|scope| {
        let mut writing = Vec::new();
        for _ in 0..writers {
            writing.push(scope.spawn(|| {
                let mut receipt = WriterReceipt::default();
                barrier.wait();
                for step in 0..UPDATES_PER_WRITER {
                    if step % 256 == 0 && Instant::now() >= deadline {
                        timed_out.store(true, Ordering::Relaxed);
                        break;
                    }
                    let wait = Instant::now();
                    let mut permit = admitted.lock().expect("writer admission poisoned");
                    let waited = wait.elapsed().as_nanos();
                    receipt.lock_wait_ns += waited;
                    receipt.max_lock_wait_ns = receipt.max_lock_wait_ns.max(waited);
                    let next = permit.commits + 1;
                    permit.writer.replace_group(expected(next as u16)).unwrap();
                    permit.commits = next;
                    receipt.commits += 1;
                    drop(permit);
                    if step % 64 == 0 {
                        std::thread::yield_now();
                    }
                }
                receipt
            }));
        }
        let mut reading = Vec::new();
        for _ in 0..3 {
            reading.push(scope.spawn(|| {
                let mut reads = 0usize;
                let mut retries = 0usize;
                barrier.wait();
                while !done.load(Ordering::Acquire) {
                    let (values, attempts) = reader.read_all_with_retries();
                    assert_eq!(values, expected(values[0]), "torn nonuniform group");
                    reads += 1;
                    retries += attempts;
                }
                (reads, retries)
            }));
        }
        barrier.wait();
        // Signal the readers even if a writer failed; unwrap only after joins.
        let receipts: Vec<_> = writing.into_iter().map(|h| h.join()).collect();
        done.store(true, Ordering::Release);
        let observations: Vec<_> = reading.into_iter().map(|h| h.join()).collect();
        (
            receipts.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
            observations
                .into_iter()
                .map(Result::unwrap)
                .collect::<Vec<_>>(),
        )
    });
    assert!(
        !timed_out.load(Ordering::Relaxed),
        "seven-second work budget"
    );
    let commits: usize = receipts.iter().map(|r| r.commits).sum();
    assert_eq!(commits, writers * UPDATES_PER_WRITER);
    assert_eq!(admitted.lock().unwrap().commits, commits);
    let final_group = reader.read_all();
    assert_eq!(
        final_group,
        expected(commits as u16),
        "lost admitted update"
    );
    assert!(observations.iter().all(|&(reads, _)| reads > 0));
    let reads: usize = observations.iter().map(|r| r.0).sum();
    let retries: usize = observations.iter().map(|r| r.1).sum();
    let waits: u128 = receipts.iter().map(|r| r.lock_wait_ns).sum();
    let max_wait = receipts.iter().map(|r| r.max_lock_wait_ns).max().unwrap();
    println!(
        "{{\"case\":\"conflicts\",\"writers\":{writers},\"readers\":3,\"width\":{WIDTH},\"commits\":{commits},\"validated_reads\":{reads},\"retries\":{retries},\"writer_lock_acquisitions\":{commits},\"lock_wait_ns_sum\":{waits},\"lock_wait_ns_max\":{max_wait},\"elapsed_ns\":{},\"scope\":\"serialized_admission_not_lock_free_multiwriter\"}}",
        started.elapsed().as_nanos()
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

fn paused_installation() {
    let started = Instant::now();
    let old = [0; WIDTH];
    let next = std::array::from_fn(|i| 100 + i as u16);
    let (mut writer, reader) = group::new::<WIDTH, true>(old);
    let (installed_tx, installed_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let mut repair = writer.begin_group(next).unwrap();
        assert!(matches!(repair.step(), Some(group::Step::Install { .. })));
        installed_tx.send(()).unwrap();
        resume_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        while repair.step().is_some() {}
        repair.cost().stores
    });
    installed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut retries = 0usize;
    for _ in 0..10_000 {
        let (snapshot, attempts) = reader.read_all_with_retries();
        assert_eq!(snapshot, old, "unsealed repair must preserve old group");
        retries += attempts;
    }
    // The writer has remained parked for every accepted old snapshot.
    assert_eq!(retries, 0);
    resume_tx.send(()).unwrap();
    let stores = handle.join().unwrap();
    assert_eq!(reader.read_all(), next);
    println!(
        "{{\"case\":\"paused_installation\",\"old_snapshots_while_writer_parked\":10000,\"retries\":{retries},\"total_stores\":{stores},\"elapsed_ns\":{},\"scope\":\"finite_stalled_writer_read_progress\"}}",
        started.elapsed().as_nanos()
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

const NATIVE_WIDTH: usize = 4;
const PAYLOAD_BYTES: usize = 64 * 1024;
const PRESSURE_BYTES: usize = 64 * 1024 * 1024;
const RETAINED_VERSIONS: usize = 32;

#[derive(Default)]
struct Counts {
    created: AtomicUsize,
    dropped: AtomicUsize,
}

struct Payload {
    version: usize,
    slot: usize,
    bytes: Box<[u8]>,
    counts: Arc<Counts>,
}

impl Drop for Payload {
    fn drop(&mut self) {
        self.counts.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

fn payload_tag(version: usize, slot: usize) -> u8 {
    ((version + slot) as u8) ^ 0x5a
}

fn payloads(version: usize, counts: &Arc<Counts>) -> [Payload; NATIVE_WIDTH] {
    std::array::from_fn(|slot| {
        let bytes = vec![payload_tag(version, slot); PAYLOAD_BYTES].into_boxed_slice();
        counts.created.fetch_add(1, Ordering::SeqCst);
        Payload {
            version,
            slot,
            bytes,
            counts: Arc::clone(counts),
        }
    })
}

fn check_owned(values: &[Arc<Payload>; NATIVE_WIDTH], version: usize) {
    for (slot, value) in values.iter().enumerate() {
        assert_eq!((value.version, value.slot), (version, slot));
        let tag = payload_tag(version, slot);
        assert!(value.bytes.iter().step_by(4096).all(|&v| v == tag));
        assert_eq!(value.bytes[PAYLOAD_BYTES - 1], tag);
    }
}

fn memory_receipt(phase: &str, counts: &Counts, held_arrays: usize, pressure_bytes: usize) {
    let created = counts.created.load(Ordering::SeqCst);
    let dropped = counts.dropped.load(Ordering::SeqCst);
    let live = created - dropped;
    let smaps = std::fs::read_to_string("/proc/self/smaps_rollup").ok();
    print!(
        "{{\"case\":\"native_pressure\",\"phase\":\"{phase}\",\"created_objects\":{created},\"dropped_objects\":{dropped},\"live_objects\":{live},\"live_payload_bytes\":{},\"held_snapshot_arrays\":{held_arrays},\"held_arc_handles\":{},\"pressure_bytes\":{pressure_bytes},\"smaps_available\":{}",
        live * PAYLOAD_BYTES,
        held_arrays * NATIVE_WIDTH,
        smaps.is_some()
    );
    for field in [
        "Rss",
        "Pss",
        "Private_Clean",
        "Private_Dirty",
        "Anonymous",
        "Swap",
    ] {
        let value = smaps.as_ref().and_then(|text| {
            text.lines().find_map(|line| {
                let (name, rest) = line.split_once(':')?;
                (name == field)
                    .then(|| rest.split_whitespace().next()?.parse::<u64>().ok())
                    .flatten()
            })
        });
        if let Some(value) = value {
            print!(",\"{field}_KiB\":{value}");
        } else {
            print!(",\"{field}_KiB\":null");
        }
    }
    println!("}}");
}

fn native_pressure() {
    let started = Instant::now();
    let counts = Arc::new(Counts::default());
    memory_receipt("before", &counts, 0, 0);
    let (mut writer, reader) = native::new(payloads(0, &counts));
    memory_receipt("active_only", &counts, 0, 0);
    let paused_reader = reader.clone();
    let (acquired_tx, acquired_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let held = paused_reader.read_all();
        let addresses: [usize; NATIVE_WIDTH] =
            std::array::from_fn(|i| Arc::as_ptr(&held[i]) as usize);
        acquired_tx.send(()).unwrap();
        resume_rx.recv_timeout(Duration::from_secs(7)).unwrap();
        check_owned(&held, 0);
        for i in 0..NATIVE_WIDTH {
            assert_eq!(Arc::as_ptr(&held[i]) as usize, addresses[i]);
        }
    });
    acquired_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut retained = Vec::with_capacity(RETAINED_VERSIONS);
    for version in 1..=RETAINED_VERSIONS {
        retained.push(reader.read_all());
        writer.replace(payloads(version, &counts)).unwrap();
    }
    assert_eq!(counts.created.load(Ordering::SeqCst), 33 * NATIVE_WIDTH);
    assert_eq!(counts.dropped.load(Ordering::SeqCst), 0);
    memory_receipt("retained_versions", &counts, retained.len() + 1, 0);
    let mut pressure = vec![0u8; PRESSURE_BYTES];
    for (i, byte) in pressure.iter_mut().enumerate().step_by(4096) {
        *byte = ((i / 4096) as u8) ^ 0xa5;
    }
    black_box(pressure.as_slice());
    for (version, held) in retained.iter().enumerate() {
        check_owned(held, version);
    }
    check_owned(&reader.read_all(), RETAINED_VERSIONS);
    memory_receipt("pressure_live", &counts, retained.len() + 1, PRESSURE_BYTES);
    drop(retained);
    // The paused thread still owns version zero; the registry owns version 32.
    assert_eq!(counts.dropped.load(Ordering::SeqCst), 31 * NATIVE_WIDTH);
    memory_receipt("main_guards_released", &counts, 1, PRESSURE_BYTES);
    resume_tx.send(()).unwrap();
    handle.join().unwrap();
    assert_eq!(counts.dropped.load(Ordering::SeqCst), 32 * NATIVE_WIDTH);
    memory_receipt("paused_guard_released", &counts, 0, PRESSURE_BYTES);
    black_box(
        pressure
            .iter()
            .step_by(4096)
            .map(|&b| u64::from(b))
            .sum::<u64>(),
    );
    drop(pressure);
    memory_receipt("pressure_released", &counts, 0, 0);
    drop(writer);
    drop(reader);
    assert_eq!(
        counts.created.load(Ordering::SeqCst),
        counts.dropped.load(Ordering::SeqCst)
    );
    memory_receipt("all_roots_released", &counts, 0, 0);
    println!(
        "{{\"case\":\"native_pressure_complete\",\"paused_guard_stable\":true,\"elapsed_ns\":{},\"scope\":\"bounded_allocation_pressure_not_reclamation_performance\"}}",
        started.elapsed().as_nanos()
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

fn main() {
    match std::env::args().nth(1).as_deref().unwrap_or("all") {
        "conflicts2" => conflicts(2),
        "conflicts4" => conflicts(4),
        "paused" => paused_installation(),
        "memory" => native_pressure(),
        "all" => {
            conflicts(2);
            conflicts(4);
            paused_installation();
            native_pressure();
        }
        _ => panic!("expected conflicts2, conflicts4, paused, memory or all"),
    }
}
