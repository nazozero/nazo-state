//! Public-contract tests for the explicitly read-only, multi-key operation.
//! These are not performance tests. Gates observe a callback holding its borrows;
//! timeouts bound failures rather than infer that a lock has already been acquired.
use nazo_state::{Change, Store};
use std::borrow::Borrow;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(5);

#[derive(Eq, PartialEq, Hash)]
struct OwnedKey(String);

impl Borrow<str> for OwnedKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

struct Native {
    id: usize,
    bytes: Box<[u8]>,
    drops: Arc<[AtomicUsize; 4]>,
}

impl Native {
    fn new(id: usize, drops: &Arc<[AtomicUsize; 4]>) -> Self {
        Self {
            id,
            bytes: vec![id as u8; 64].into_boxed_slice(),
            drops: Arc::clone(drops),
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, Ordering::SeqCst);
    }
}

fn counters() -> Arc<[AtomicUsize; 4]> {
    Arc::new(std::array::from_fn(|_| AtomicUsize::new(0)))
}

#[derive(Default)]
struct RouteHasher(u64);

impl Hasher for RouteHasher {
    fn finish(&self) -> u64 {
        (self.0 << 32) | (self.0 & 0xffff_ffff)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = self.0.wrapping_mul(257).wrapping_add(u64::from(*byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

type Routed<V> = Store<u64, V, BuildHasherDefault<RouteHasher>>;

fn routed<V>() -> Routed<V> {
    Store::with_hasher_and_shards(4, 4, BuildHasherDefault::default())
}

#[test]
fn borrowed_nonclone_owners_support_empty_repeated_and_absent_queries() {
    let drops = counters();
    let state = Store::with_shards(4, 1);
    state.insert(OwnedKey("alpha".into()), Native::new(0, &drops));
    state.insert(OwnedKey("beta".into()), Native::new(1, &drops));
    let calls = AtomicUsize::new(0);
    let captured = Box::new(7);
    let ids = state.read_many(["alpha", "missing", "alpha", "beta"], move |entries| {
        assert_eq!(*captured, 7);
        drop(captured); // Consuming a capture requires only FnOnce.
        let first = entries[0].unwrap();
        let repeated = entries[2].unwrap();
        assert!(std::ptr::eq(first.value, repeated.value));
        assert_eq!(first.expires_at, None);
        assert_eq!(first.value.bytes.as_ref(), &[0; 64]);
        entries.map(|entry| entry.map(|entry| entry.value.id))
    });
    assert_eq!(ids, [Some(0), None, Some(0), Some(1)]);
    let empty: [&str; 0] = [];
    assert_eq!(
        state.read_many(empty, |entries| {
            calls.fetch_add(1, Ordering::Relaxed);
            assert!(entries.is_empty());
            23
        }),
        23
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(drops[0].load(Ordering::Relaxed), 0);
    drop(state);
    assert_eq!(drops[0].load(Ordering::Relaxed), 1);
    assert_eq!(drops[1].load(Ordering::Relaxed), 1);
}

#[derive(Default)]
struct CollisionHasher;

impl Hasher for CollisionHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}

#[test]
fn collisions_and_same_shard_queries_preserve_full_identity_and_input_order() {
    let state =
        Store::with_hasher_and_shards(0, 1, BuildHasherDefault::<CollisionHasher>::default());
    for key in 0_u64..64 {
        state.insert(key, key * 3);
    }
    let observed = state.read_many([&63, &2, &65, &0, &2], |entries| {
        entries.map(|entry| entry.map(|entry| *entry.value))
    });
    assert_eq!(observed, [Some(189), Some(6), None, Some(0), Some(6)]);
    assert_eq!(state.remove(&2), Some(6));
    state.insert(65, 195);
    assert_eq!(
        state.read_many([&2, &65], |entries| entries
            .map(|entry| entry.map(|entry| *entry.value))),
        [None, Some(195)]
    );
}

#[test]
fn panicking_callback_releases_every_guard_and_applies_no_change() {
    let state = Arc::new(routed());
    state.insert(0, 10_u64);
    state.insert(1, 20);
    let calls = AtomicUsize::new(0);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        state.read_many([&1, &0, &1], |_| {
            calls.fetch_add(1, Ordering::Relaxed);
            panic!("intentional read-many callback panic");
        });
    }));
    assert!(panic.is_err());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    let writer_state = Arc::clone(&state);
    let (done_tx, done_rx) = mpsc::channel();
    let writer = std::thread::spawn(move || {
        writer_state
            .transaction([0, 1], |entries| {
                assert_eq!(entries.map(|entry| *entry.unwrap().value), [10, 20]);
                ([Change::set(11), Change::set(21)], ())
            })
            .unwrap();
        done_tx.send(()).unwrap();
    });
    done_rx
        .recv_timeout(WAIT)
        .expect("a read-many guard leaked after panic");
    writer.join().unwrap();
}

#[test]
fn concurrent_read_many_never_observes_a_fractured_transaction() {
    let state = routed();
    state.insert(0, 0_u64);
    state.insert(1, 0);
    let start = Barrier::new(4);
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let state = &state;
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for round in 0..2_000 {
                    if worker < 2 {
                        state
                            .transaction([0, 1], |entries| {
                                let old = entries.map(|entry| *entry.unwrap().value);
                                assert_eq!(old[0], old[1]);
                                if round % 16 == 0 {
                                    std::thread::yield_now();
                                }
                                ([Change::set(old[0] + 1), Change::set(old[1] + 1)], ())
                            })
                            .unwrap();
                    } else {
                        let order = if round % 2 == 0 { [&0, &1] } else { [&1, &0] };
                        state.read_many(order, |entries| {
                            let pair = entries.map(|entry| *entry.unwrap().value);
                            assert_eq!(pair[0], pair[1]);
                        });
                    }
                }
            });
        }
    });
    assert_eq!(
        state.read_many([&0, &1], |entries| entries
            .map(|entry| *entry.unwrap().value)),
        [4_000, 4_000]
    );
}

#[test]
fn held_read_many_admits_ordinary_reads_and_preserves_native_retirement() {
    let drops = counters();
    let state = routed();
    state.insert(0, Native::new(0, &drops));
    state.insert(1, Native::new(1, &drops));
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (read_tx, read_rx) = mpsc::channel();
    let (attempt_tx, attempt_rx) = mpsc::channel();
    let (write_tx, write_rx) = mpsc::channel();

    std::thread::scope(|scope| {
        let state = &state;
        let drops = &drops;
        let borrower = scope.spawn(move || {
            state.read_many([&1, &0], |entries| {
                assert_eq!(entries.map(|entry| entry.unwrap().value.id), [1, 0]);
                entered_tx.send(()).unwrap();
                release_rx.recv_timeout(WAIT).unwrap();
                assert_eq!(drops[0].load(Ordering::SeqCst), 0);
                assert_eq!(drops[1].load(Ordering::SeqCst), 0);
                assert_eq!(entries[0].unwrap().value.bytes.as_ref(), &[1; 64]);
                assert_eq!(entries[1].unwrap().value.bytes.as_ref(), &[0; 64]);
            });
        });
        entered_rx.recv_timeout(WAIT).unwrap();
        let reader = scope.spawn(move || {
            read_tx
                .send(state.read(&0, |value| value.unwrap().id))
                .unwrap();
        });
        // Probe shared-reader progress before queuing a writer. Writer preference
        // would otherwise legitimately keep a new ordinary reader out.
        let read_progress = read_rx.recv_timeout(Duration::from_secs(2));
        let writer = scope.spawn(move || {
            attempt_tx.send(()).unwrap();
            state
                .transaction([0, 1], |_| {
                    (
                        [
                            Change::set(Native::new(2, drops)),
                            Change::set(Native::new(3, drops)),
                        ],
                        (),
                    )
                })
                .unwrap();
            // Retirement is complete on this successful public return.
            assert_eq!(drops[0].load(Ordering::SeqCst), 1);
            assert_eq!(drops[1].load(Ordering::SeqCst), 1);
            write_tx.send(()).unwrap();
        });
        attempt_rx.recv_timeout(WAIT).unwrap();
        let premature_write = write_rx.recv_timeout(Duration::from_millis(30));
        // Release even if the progress assertion is going to fail, so an
        // exclusive-read negative control terminates instead of deadlocking.
        release_tx.send(()).unwrap();
        borrower.join().unwrap();
        reader.join().unwrap();
        writer.join().unwrap();
        assert_eq!(read_progress.unwrap(), 0);
        assert!(matches!(
            premature_write,
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        write_rx.recv_timeout(WAIT).unwrap();
    });

    let address = state.read_many([&0], |entries| {
        entries[0].unwrap().value.bytes.as_ptr().addr()
    });
    let owner = state.remove(&0).unwrap();
    assert_eq!((owner.id, owner.bytes.as_ptr().addr()), (2, address));
    assert_eq!(drops[2].load(Ordering::SeqCst), 0);
    assert!(state.read_many([&0], |entries| entries[0].is_none()));
    drop(owner);
    assert_eq!(drops[2].load(Ordering::SeqCst), 1);
    drop(state);
    assert!(drops.iter().all(|count| count.load(Ordering::SeqCst) == 1));
}

struct DeadlineGate {
    deadline: Instant,
    visited: AtomicUsize,
}

struct TimedKey {
    id: u64,
    gate: Option<Arc<DeadlineGate>>,
}

impl PartialEq for TimedKey {
    fn eq(&self, other: &Self) -> bool {
        if self.id != other.id {
            return false;
        }
        if let Some(gate) = self.gate.as_ref().or(other.gate.as_ref()) {
            gate.visited.fetch_add(1, Ordering::Relaxed);
            let now = Instant::now();
            assert!(
                now < gate.deadline,
                "test did not reach its gated comparison before the deadline"
            );
            // Waiting for a real deadline is the test's semantic boundary. This
            // sleep is not used to infer another thread's lock state.
            std::thread::sleep(gate.deadline.duration_since(now) + Duration::from_millis(1));
        }
        true
    }
}
impl Eq for TimedKey {}
impl Hash for TimedKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

#[test]
fn every_deadline_in_one_read_many_uses_one_protected_observation() {
    let state = Store::with_shards(2, 1);
    let deadline = Instant::now() + Duration::from_millis(250);
    for id in 0..2 {
        state.insert_until(TimedKey { id, gate: None }, id, deadline);
    }
    let gate = Arc::new(DeadlineGate {
        deadline,
        visited: AtomicUsize::new(0),
    });
    let first = TimedKey { id: 0, gate: None };
    let second = TimedKey {
        id: 1,
        gate: Some(Arc::clone(&gate)),
    };
    let live = state.read_many([&first, &second], |entries| {
        entries.map(|entry| entry.map(|entry| (*entry.value, entry.expires_at)))
    });
    assert_eq!(gate.visited.load(Ordering::Relaxed), 1);
    // A common observation can validly fall before or after lookup, but cannot
    // split identical deadlines across the artificial lookup-time crossing.
    assert_eq!(live[0].is_some(), live[1].is_some());
    if let [Some(first), Some(second)] = live {
        assert_eq!((first, second), ((0, Some(deadline)), (1, Some(deadline))));
    }
    assert!(state.read_many([&first], |entries| entries[0].is_none()));
}
