//! Public-path correctness checks for contention-only transaction admission.
//!
//! The ordinary test checks overlapping native transactions, synchronous owner
//! retirement and complete-state atomicity. The ignored Linux diagnostic requires
//! a kernel wait witness before probing unrelated read progress; a thread-started
//! notification alone is not evidence that a transaction reached its second lock.

use nazo_state_reverse::{Change, Store};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

// Production routes on hash bits starting at bit 32. These four keys therefore
// occupy all four distinct physical shards, independently of RandomState seeds.
const KEYS: [u64; 4] = [0, 1 << 32, 2 << 32, 3 << 32];

// Deliberately not Clone or serializable. Every transaction owns real heap data.
struct Native {
    id: usize,
    amount: u64,
    payload: Box<[u8; 64]>,
    drops: Arc<Vec<AtomicUsize>>,
}

impl Native {
    fn new(id: usize, amount: u64, drops: &Arc<Vec<AtomicUsize>>) -> Self {
        Self {
            id,
            amount,
            payload: Box::new([id as u8; 64]),
            drops: drops.clone(),
        }
    }

    fn check(&self) {
        assert!(self.payload.iter().all(|byte| *byte == self.id as u8));
        assert_eq!(self.drops[self.id].load(Ordering::Acquire), 0);
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        // Count completion. Checking this after transaction() returns excludes
        // an asynchronous retirement queue from satisfying the test contract.
        self.drops[self.id].fetch_add(1, Ordering::Release);
    }
}

#[test]
fn partially_overlapping_transactions_preserve_native_owners_and_atomic_state() {
    const WRITERS: usize = 4;
    const ROUNDS: usize = 512;
    const INITIAL: u64 = 10_000;
    const OWNERS: usize = 4 + WRITERS * ROUNDS * 2;
    let drops: Arc<Vec<AtomicUsize>> = Arc::new((0..OWNERS).map(|_| AtomicUsize::new(0)).collect());
    let state = Store::<u64, Native, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
        4,
        4,
        BuildHasherDefault::default(),
    );
    for (id, key) in KEYS.into_iter().enumerate() {
        state.insert(key, Native::new(id, INITIAL, &drops));
    }
    let next_id = AtomicUsize::new(4);
    let callbacks = AtomicUsize::new(0);
    let start = Barrier::new(WRITERS + 1);
    std::thread::scope(|scope| {
        for worker in 0..WRITERS {
            let state = &state;
            let drops = &drops;
            let next_id = &next_id;
            let callbacks = &callbacks;
            let start = &start;
            scope.spawn(move || {
                // A cycle of partially overlapping pairs exercises conflicts in
                // different physical positions, including descending caller order.
                let pair = [KEYS[worker], KEYS[(worker + 1) % WRITERS]];
                start.wait();
                for round in 0..ROUNDS {
                    let retired = state
                        .transaction(pair, |entries| {
                            callbacks.fetch_add(1, Ordering::Relaxed);
                            let [left, right] = entries.map(|entry| entry.unwrap().value);
                            left.check();
                            right.check();
                            let ids = next_id.fetch_add(2, Ordering::Relaxed);
                            let left_next = left.amount.checked_sub(1).unwrap();
                            let right_next = right.amount.checked_add(1).unwrap();
                            if (round + worker) % 32 == 0 {
                                std::thread::yield_now();
                            }
                            (
                                [
                                    Change::set(Native::new(ids, left_next, drops)),
                                    Change::set(Native::new(ids + 1, right_next, drops)),
                                ],
                                [left.id, right.id],
                            )
                        })
                        .unwrap();
                    for id in retired {
                        assert_eq!(drops[id].load(Ordering::Acquire), 1);
                    }
                }
            });
        }
        scope.spawn(|| {
            start.wait();
            for _ in 0..ROUNDS * 2 {
                state
                    .transaction([KEYS[3], KEYS[1], KEYS[0], KEYS[2]], |entries| {
                        let values = entries.map(|entry| entry.unwrap().value);
                        for value in values {
                            value.check();
                        }
                        assert_eq!(
                            values.iter().map(|value| value.amount).sum::<u64>(),
                            INITIAL * 4
                        );
                        ([Change::Keep, Change::Keep, Change::Keep, Change::Keep], ())
                    })
                    .unwrap();
            }
        });
    });
    assert_eq!(callbacks.load(Ordering::Relaxed), WRITERS * ROUNDS);
    assert_eq!(next_id.load(Ordering::Relaxed), OWNERS);
    for key in KEYS {
        let address = state.read(&key, |value| value.unwrap().payload.as_ptr().addr());
        let owned = state.remove(&key).unwrap();
        owned.check();
        assert_eq!(owned.amount, INITIAL);
        assert_eq!(owned.payload.as_ptr().addr(), address);
        drop(owned);
    }
    drop(state);
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.load(Ordering::Acquire), 1, "native identity {id}");
    }
}

#[cfg(target_os = "linux")]
mod linux_wait_witness {
    use super::*;
    use std::sync::atomic::AtomicU8;
    use std::sync::{Condvar, Mutex, mpsc};
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct Gate {
        released: Mutex<bool>,
        changed: Condvar,
    }

    impl Gate {
        fn wait(&self) {
            let mut released = self.released.lock().unwrap();
            while !*released {
                released = self.changed.wait(released).unwrap();
            }
        }

        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.changed.notify_all();
        }
    }

    struct ReleaseOnDrop(Arc<Gate>);

    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            self.0.release();
        }
    }

    fn current_tid() -> Result<u32, String> {
        let status = std::fs::read_to_string("/proc/thread-self/status")
            .map_err(|error| format!("cannot read /proc/thread-self/status: {error}"))?;
        status
            .lines()
            .find_map(|line| line.strip_prefix("Pid:"))
            .ok_or_else(|| "thread status has no Pid field".to_string())?
            .trim()
            .parse()
            .map_err(|error| format!("invalid Pid field: {error}"))
    }

    fn wait_for_admission_park(tid: u32, phase: &AtomicU8) -> Result<(String, String), String> {
        let path = format!("/proc/self/task/{tid}");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut last_status = String::new();
        let mut last_wchan = String::new();
        while Instant::now() < deadline {
            last_status = std::fs::read_to_string(format!("{path}/status"))
                .map_err(|error| format!("cannot read transaction task status: {error}"))?;
            last_wchan = std::fs::read_to_string(format!("{path}/wchan"))
                .map_err(|error| format!("cannot read transaction task wait channel: {error}"))?;
            let sleeping = last_status.lines().any(|line| {
                line.strip_prefix("State:")
                    .is_some_and(|state| state.trim_start().starts_with('S'))
            });
            if phase.load(Ordering::Acquire) == 1 && sleeping && last_wchan.contains("futex") {
                return Ok((last_status, last_wchan));
            }
            std::thread::yield_now();
        }
        Err(format!(
            "no supported kernel futex wait witness; phase={}, last_wchan={last_wchan:?}, last_status={last_status:?}",
            phase.load(Ordering::Acquire)
        ))
    }

    #[test]
    #[ignore = "Linux controlled diagnostic: requires /proc task wchan; F8 is the expected negative control"]
    fn parked_transaction_does_not_hold_an_unrelated_earlier_shard() {
        let state = Store::<u64, u64, BuildHasherDefault<RouteHasher>>::with_hasher_and_shards(
            2,
            4,
            BuildHasherDefault::default(),
        );
        state.insert(KEYS[0], 10);
        state.insert(KEYS[3], 20);
        let release = Arc::new(Gate::default());
        let phase = AtomicU8::new(0);
        let callbacks = AtomicUsize::new(0);
        let (held_tx, held_rx) = mpsc::channel();
        let (tid_tx, tid_rx) = mpsc::channel();
        let (read_tx, read_rx) = mpsc::channel();
        let (finished_tx, finished_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            // Declared within scope: unwind releases the blocker before scope
            // joins its workers. Expected negative controls therefore terminate.
            let _release_on_failure = ReleaseOnDrop(release.clone());
            scope.spawn(|| {
                state.read(&KEYS[3], |value| {
                    assert_eq!(value.copied(), Some(20));
                    held_tx.send(()).unwrap();
                    release.wait();
                    assert_eq!(value.copied(), Some(20));
                });
            });
            held_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            scope.spawn(|| {
                // Unbounded send completes before phase=1. Between that store
                // and callback entry, this thread calls only transaction().
                tid_tx.send(current_tid()).unwrap();
                phase.store(1, Ordering::Release);
                state
                    .transaction([KEYS[0], KEYS[3]], |entries| {
                        phase.store(2, Ordering::Release);
                        callbacks.fetch_add(1, Ordering::Relaxed);
                        assert_eq!(entries.map(|entry| *entry.unwrap().value), [10, 20]);
                        ([Change::set(11), Change::set(21)], ())
                    })
                    .unwrap();
                phase.store(3, Ordering::Release);
                finished_tx.send(()).unwrap();
            });
            let tid_result = tid_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let witnessed = tid_result.and_then(|tid| wait_for_admission_park(tid, &phase));
            match &witnessed {
                Ok((status, wchan)) => {
                    eprintln!("P9_ADMISSION_WITNESS_WCHAN={wchan:?}");
                    eprintln!(
                        "P9_ADMISSION_WITNESS_STATUS_BEGIN\n{status}P9_ADMISSION_WITNESS_STATUS_END"
                    );
                }
                Err(error) => {
                    eprintln!("P9_DIAGNOSTIC_UNAVAILABLE={error}");
                }
            }
            let progressed = if witnessed.is_ok() {
                scope.spawn(|| {
                    let observed = state.read(&KEYS[0], |value| value.copied());
                    read_tx.send(observed).unwrap();
                });
                read_rx.recv_timeout(Duration::from_secs(5))
            } else {
                Err(mpsc::RecvTimeoutError::Timeout)
            };
            // Both success and negative-control failure release the paused
            // borrower before assertions and verify complete transaction return.
            release.release();
            finished_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(callbacks.load(Ordering::Relaxed), 1);
            assert!(witnessed.is_ok(), "kernel wait diagnostic was unavailable");
            assert_eq!(
                progressed.unwrap(),
                Some(10),
                "earlier shard read could not progress while transaction was parked"
            );
        });
        assert_eq!(state.read(&KEYS[0], |value| value.copied()), Some(11));
        assert_eq!(state.read(&KEYS[3], |value| value.copied()), Some(21));
    }
}
