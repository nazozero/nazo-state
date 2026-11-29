//! Ownership and publication checks for reusing staged transaction values.
//! Timeouts bound positive progress witnesses; they do not measure performance.

use nazo_state::{Change, Store};
use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Barrier, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

struct Ledger {
    created: AtomicUsize,
    drops: Vec<AtomicUsize>,
}

impl Ledger {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            created: AtomicUsize::new(0),
            drops: (0..limit).map(|_| AtomicUsize::new(0)).collect(),
        })
    }

    fn create(&self) -> usize {
        let id = self.created.fetch_add(1, Relaxed);
        assert!(id < self.drops.len());
        id
    }

    fn dropped(&self, id: usize) {
        assert_eq!(self.drops[id].fetch_add(1, Relaxed), 0);
    }

    fn all_dropped_once(&self) {
        for count in &self.drops[..self.created.load(Relaxed)] {
            assert_eq!(count.load(Relaxed), 1);
        }
    }
}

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

// Neither keys nor values implement Clone. Inline bytes exercise real large
// native movement, while Vec and String retain independent allocation ownership.
struct Native<const N: usize> {
    number: u64,
    owner: usize,
    inline: [u8; N],
    bytes: Vec<u8>,
    label: String,
    ledger: Arc<Ledger>,
    block: Option<(mpsc::Sender<()>, Arc<Gate>)>,
}

impl<const N: usize> Native<N> {
    fn new(number: u64, ledger: &Arc<Ledger>) -> Self {
        Self {
            number,
            owner: ledger.create(),
            inline: [number as u8; N],
            bytes: vec![number as u8; 257],
            label: format!("native-{number}"),
            ledger: ledger.clone(),
            block: None,
        }
    }

    fn check(&self) {
        assert!(self.inline.iter().all(|&b| b == self.number as u8));
        assert!(self.bytes.iter().all(|&b| b == self.number as u8));
        assert_eq!(self.label, format!("native-{}", self.number));
    }
}

impl<const N: usize> Drop for Native<N> {
    fn drop(&mut self) {
        self.check();
        self.ledger.dropped(self.owner);
        if let Some((entered, gate)) = self.block.take() {
            let _ = entered.send(());
            gate.wait();
        }
    }
}

struct Key {
    number: u64,
    owner: usize,
    ledger: Arc<Ledger>,
}

impl Key {
    fn new(number: u64, ledger: &Arc<Ledger>) -> Self {
        Self {
            number,
            owner: ledger.create(),
            ledger: ledger.clone(),
        }
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}
impl Eq for Key {}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.number.hash(state);
    }
}
impl Borrow<u64> for Key {
    fn borrow(&self) -> &u64 {
        &self.number
    }
}
impl Drop for Key {
    fn drop(&mut self) {
        self.ledger.dropped(self.owner);
    }
}

#[derive(Default)]
struct CollisionHasher;
impl Hasher for CollisionHasher {
    fn write(&mut self, _: &[u8]) {}
    fn finish(&self) -> u64 {
        0
    }
}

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
        self.0 ^ (self.0 << 32)
    }
}

fn routed<V>() -> Store<u64, V, BuildHasherDefault<RouteHasher>> {
    Store::with_hasher_and_shards(0, 2, BuildHasherDefault::default())
}

#[test]
fn colliding_growth_delete_and_replacement_keep_every_native_owner() {
    let ledger = Ledger::new(1024);
    let state = Store::<Key, Native<4096>, _>::with_hasher_and_shards(
        0,
        1,
        BuildHasherDefault::<CollisionHasher>::default(),
    );
    let mut expected = HashMap::new();
    for key in 0..3 {
        state.insert(Key::new(key, &ledger), Native::new(key, &ledger));
        expected.insert(key, key);
    }
    // The first insertion grows a full minimum-capacity table. Repeated growth
    // and real deletion precede later accesses to old, colliding bucket indices.
    for round in 0..48u64 {
        let base = 4 + 4 * round;
        let deleted = if round == 0 { 1 } else { base - 4 };
        let numbers = [
            base,
            0,
            deleted,
            base + 1,
            2,
            base + 2,
            base + 3,
            10_000 + round,
        ];
        state
            .transaction(numbers.map(|key| Key::new(key, &ledger)), |entries| {
                for (i, entry) in entries.iter().enumerate() {
                    assert_eq!(
                        entry.map(|e| e.value.number),
                        expected.get(&numbers[i]).copied()
                    );
                    if let Some(entry) = entry {
                        entry.value.check();
                    }
                }
                let changes = std::array::from_fn(|i| match i {
                    2 | 7 => {
                        expected.remove(&numbers[i]);
                        Change::Delete
                    }
                    4 => Change::Keep,
                    _ => {
                        let number = 1000 + 8 * round + i as u64;
                        expected.insert(numbers[i], number);
                        Change::set(Native::new(number, &ledger))
                    }
                });
                (changes, ())
            })
            .unwrap();
        assert_eq!(state.resident_len(), expected.len());
        for key in 0..=base + 3 {
            state.read(&key, |entry| {
                assert_eq!(entry.map(|v| v.number), expected.get(&key).copied());
                if let Some(value) = entry {
                    value.check();
                }
            });
        }
    }
    drop(state);
    ledger.all_dropped_once();
}

#[test]
fn replaced_and_deleted_values_drop_after_all_shards_unlock_before_return() {
    for block_deleted in [false, true] {
        let ledger = Ledger::new(8);
        let state = routed::<Native<64>>();
        let gate = Arc::new(Gate::default());
        let (entered_tx, entered_rx) = mpsc::channel();
        let mut first = Native::new(0, &ledger);
        let mut second = Native::new(1, &ledger);
        let blocked = if block_deleted {
            &mut second
        } else {
            &mut first
        };
        blocked.block = Some((entered_tx, gate.clone()));
        state.insert(0, first);
        state.insert(1, second);
        let (returned_tx, returned_rx) = mpsc::channel();
        let (progress_tx, progress_rx) = mpsc::channel();
        std::thread::scope(|scope| {
            let _release_on_failure = ReleaseOnDrop(gate.clone());
            scope.spawn(|| {
                state
                    .transaction([0, 1], |_| {
                        ([Change::set(Native::new(2, &ledger)), Change::Delete], ())
                    })
                    .unwrap();
                returned_tx.send(()).unwrap();
            });
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            scope.spawn(|| {
                state
                    .transaction([0, 1], |entries| {
                        assert_eq!(entries[0].unwrap().value.number, 2);
                        assert!(entries[1].is_none());
                        ([Change::Keep, Change::set(Native::new(3, &ledger))], ())
                    })
                    .unwrap();
                progress_tx.send(()).unwrap();
            });
            let progressed = progress_rx.recv_timeout(Duration::from_secs(5)).is_ok();
            let still_in_drop = matches!(returned_rx.try_recv(), Err(mpsc::TryRecvError::Empty));
            gate.release();
            assert!(progressed, "native retirement retained a shard lock");
            assert!(
                still_in_drop,
                "transaction returned before synchronous Drop finished"
            );
            returned_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        drop(state);
        ledger.all_dropped_once();
    }
}

#[test]
fn opposite_order_native_transactions_never_publish_a_fractured_pair() {
    let ledger = Ledger::new(2050);
    let state = routed::<Native<64>>();
    state.insert(0, Native::new(1000, &ledger));
    state.insert(1, Native::new(1000, &ledger));
    let start = Barrier::new(3);
    std::thread::scope(|scope| {
        for keys in [[0, 1], [1, 0]] {
            let ledger = &ledger;
            let state = &state;
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for _ in 0..256 {
                    state
                        .transaction(keys, |entries| {
                            let a = entries[0].unwrap().value.number;
                            let b = entries[1].unwrap().value.number;
                            (
                                [
                                    Change::set(Native::new(a + 1, ledger)),
                                    Change::set(Native::new(b - 1, ledger)),
                                ],
                                (),
                            )
                        })
                        .unwrap();
                }
            });
        }
        scope.spawn(|| {
            start.wait();
            for _ in 0..512 {
                state
                    .transaction([0, 1], |entries| {
                        let a = entries[0].unwrap().value;
                        let b = entries[1].unwrap().value;
                        a.check();
                        b.check();
                        assert_eq!(a.number + b.number, 2000);
                        ([Change::Keep, Change::Keep], ())
                    })
                    .unwrap();
            }
        });
    });
    assert_eq!(state.read(&0, |entry| entry.unwrap().number), 1000);
    assert_eq!(state.read(&1, |entry| entry.unwrap().number), 1000);
    drop(state);
    ledger.all_dropped_once();
}

#[test]
fn keep_panic_duplicate_and_expired_paths_preserve_ownership() {
    let ledger = Ledger::new(16);
    let state = routed::<Native<64>>();
    state.insert(0, Native::new(0, &ledger));
    state.insert_until(
        1,
        Native::new(1, &ledger),
        Instant::now() - Duration::from_secs(1),
    );
    let returned = state
        .transaction([0, 1], |entries| {
            assert_eq!(entries[0].unwrap().value.number, 0);
            assert!(entries[1].is_none());
            ([Change::Keep, Change::Keep], Native::<64>::new(2, &ledger))
        })
        .unwrap();
    assert_eq!(ledger.drops[0].load(Relaxed), 0);
    assert_eq!(ledger.drops[1].load(Relaxed), 0);
    returned.check();
    drop(returned);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _ = state.transaction([0, 1], |_| -> ([Change<Native<64>>; 2], ()) {
                let _staged = Native::<64>::new(3, &ledger);
                panic!("callback abort before publication");
            });
        }))
        .is_err()
    );
    assert!(
        state
            .transaction([0, 0], |_| -> ([Change<Native<64>>; 2], ()) {
                panic!("duplicate keys must not invoke the callback");
            })
            .is_err()
    );
    state
        .transaction([0, 1], |entries| {
            assert_eq!(entries[0].unwrap().value.number, 0);
            assert!(entries[1].is_none());
            ([Change::Keep, Change::set(Native::new(4, &ledger))], ())
        })
        .unwrap();
    assert_eq!(ledger.drops[1].load(Relaxed), 1);
    assert_eq!(state.read(&1, |entry| entry.unwrap().number), 4);
    assert_eq!(state.transaction([], |_| ([], 9)), Ok(9));
    drop(state);
    ledger.all_dropped_once();
}
