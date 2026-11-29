//! Independent integrated-contract checks, not performance measurements.
use integrated_state::{Change, Store};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
struct Collisions;
struct ZeroHasher;
impl Hasher for ZeroHasher {
    fn finish(&self) -> u64 {
        0
    }
    fn write(&mut self, _: &[u8]) {}
}
impl BuildHasher for Collisions {
    type Hasher = ZeroHasher;
    fn build_hasher(&self) -> ZeroHasher {
        ZeroHasher
    }
}

#[derive(Clone, Copy)]
struct Identity;
struct U64Hasher(u64);
impl Hasher for U64Hasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 = bytes
            .iter()
            .take(8)
            .enumerate()
            .fold(0, |v, (i, b)| v | (u64::from(*b) << (8 * i)));
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}
impl BuildHasher for Identity {
    type Hasher = U64Hasher;
    fn build_hasher(&self) -> U64Hasher {
        U64Hasher(0)
    }
}

fn exercise_paused_native_borrow<const ONE: bool, const PACK: bool>() {
    struct Native {
        bytes: Box<[u8]>,
        borrowing: Arc<AtomicBool>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            assert!(!self.borrowing.load(Ordering::SeqCst));
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    let borrowing = Arc::new(AtomicBool::new(false));
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::<u64, Native, _, true, false, ONE, PACK>::with_shards(0, 1);
    store.insert(
        7,
        Native {
            bytes: vec![3; 257].into_boxed_slice(),
            borrowing: Arc::clone(&borrowing),
            drops: Arc::clone(&drops),
        },
    );
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (attempt_tx, attempt_rx) = mpsc::channel();
    let (returned_tx, returned_rx) = mpsc::channel();
    thread::scope(|scope| {
        let reader_store = &store;
        let reader_borrowing = &borrowing;
        scope.spawn(move || {
            reader_store.read(&7, |value| {
                let value = value.unwrap();
                reader_borrowing.store(true, Ordering::SeqCst);
                let address = value.bytes.as_ptr() as usize;
                entered_tx.send(address).unwrap();
                release_rx.recv().unwrap();
                assert_eq!(value.bytes[256], 3);
                assert_eq!(value.bytes.as_ptr() as usize, address);
                reader_borrowing.store(false, Ordering::SeqCst);
            });
        });
        entered_rx.recv().unwrap();
        scope.spawn(|| {
            attempt_tx.send(()).unwrap();
            let owned = store.remove(&7).unwrap();
            assert_eq!(owned.bytes.len(), 257);
            drop(owned);
            returned_tx.send(()).unwrap();
        });
        attempt_rx.recv().unwrap();
        assert!(matches!(
            returned_rx.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        release_tx.send(()).unwrap();
        returned_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert!(store.read(&7, |value| value.is_none()));
}

#[test]
fn paused_non_clone_borrow_delays_owned_extraction_and_destruction() {
    exercise_paused_native_borrow::<false, false>();
    exercise_paused_native_borrow::<true, false>();
    exercise_paused_native_borrow::<false, true>();
}

fn exercise_callback_panic<const ONE: bool, const PACK: bool>() {
    let store = Store::<u64, u64, Collisions, true, false, ONE, PACK>::with_hasher_and_shards(
        0, 1, Collisions,
    );
    store.insert(1, 10);
    store.insert(2, 20);
    let calls = AtomicUsize::new(0);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), _> = store.transaction([1, 2, 3], |entries| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert_eq!(entries[0].map(|e| *e.value), Some(10));
                assert_eq!(entries[1].map(|e| *e.value), Some(20));
                assert!(entries[2].is_none());
                let _prepared = [Change::set(100), Change::Delete, Change::set(300)];
                panic!("intentional preparation failure")
            });
        }))
        .is_err()
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(store.read(&1, |v| v.copied()), Some(10));
    assert_eq!(store.read(&2, |v| v.copied()), Some(20));
    assert_eq!(store.read(&3, |v| v.copied()), None);
    assert!(
        store
            .transaction([1, 1], |_| {
                calls.fetch_add(1, Ordering::Relaxed);
                ([Change::Delete, Change::Delete], ())
            })
            .is_err()
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    store
        .transaction([1, 2, 3], |_| {
            calls.fetch_add(1, Ordering::Relaxed);
            ([Change::set(11), Change::Delete, Change::set(31)], ())
        })
        .unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(store.read(&1, |v| v.copied()), Some(11));
    assert_eq!(store.read(&2, |v| v.copied()), None);
    assert_eq!(store.read(&3, |v| v.copied()), Some(31));
}

#[test]
fn callback_panic_stages_nothing_and_duplicate_keys_never_invoke_callback() {
    exercise_callback_panic::<false, false>();
    exercise_callback_panic::<true, false>();
    exercise_callback_panic::<false, true>();
}

#[test]
fn collision_growth_and_stale_positive_hints_keep_exact_identity() {
    struct Native(u64);
    let store = Store::<u64, Native, Collisions>::with_hasher_and_shards(0, 1, Collisions);
    let key = 0;
    store.insert(key, Native(42));
    let prepared = store.prepare_read(&key);
    let address = prepared.read(|v| v.unwrap() as *const Native as usize);
    let missing_key = 4096;
    let negative = store.prepare_read(&missing_key);
    assert!(negative.read(|v| v.is_none()));
    let future = Instant::now() + Duration::from_secs(86_400);
    for other in 1..513 {
        store.insert_until(other, Native(other), future + Duration::from_secs(other));
        assert_eq!(prepared.read(|v| v.unwrap().0), 42);
        assert_eq!(
            prepared.read(|v| v.unwrap() as *const Native as usize),
            address
        );
    }
    assert!(store.renew(key, Some(future)));
    assert_eq!(prepared.read(|v| v.unwrap().0), 42);
    assert_eq!(store.remove(&key).unwrap().0, 42);
    // Every candidate has the same hash; the old coordinate can now hold a
    // different key, which must not satisfy the cached positive hint.
    for other in (1..513).step_by(3) {
        store.remove(&other);
    }
    assert!(prepared.read(|v| v.is_none()));
    store.insert(600, Native(600));
    assert!(prepared.read(|v| v.is_none()));
    store.insert(key, Native(43));
    assert_eq!(prepared.read(|v| v.unwrap().0), 43);
    store.insert(missing_key, Native(77));
    assert_eq!(negative.read(|v| v.unwrap().0), 77);
}

#[test]
fn expired_renewals_cannot_resurrect_or_reveal_previous_values() {
    let store = Store::<u64, u64, Collisions>::with_hasher_and_shards(0, 1, Collisions);
    let past = Instant::now() - Duration::from_secs(1);
    store.insert(7, 70);
    assert_eq!(store.insert_until(7, 71, past), Some(70));
    assert!(!store.renew(7, None));
    assert!(store.read(&7, |v| v.is_none()));
    let observed = store
        .transaction([7, 8], |entries| {
            assert!(entries[0].is_none());
            (
                [Change::Renew(None), Change::set(80)],
                entries.map(|entry| entry.is_some()),
            )
        })
        .unwrap();
    assert_eq!(observed, [false, false]);
    assert_eq!(store.read(&7, |v| v.copied()), None);
    assert_eq!(store.read(&8, |v| v.copied()), Some(80));
    let stats = store.sweep(1);
    assert_eq!(stats.removed, 1);
    assert_eq!(store.resident_len(), 1);
    assert!(store.insert_if_absent(7, 72, None));
    assert_eq!(store.read(&7, |v| v.copied()), Some(72));
}

#[test]
fn concurrent_transactions_across_regions_never_expose_a_partial_pair() {
    let store = Store::<u64, u64, Identity>::with_hasher_and_shards(0, 4, Identity);
    let keys = [0, 1_u64 << 32];
    for key in keys {
        store.insert(key, 0);
    }
    let start = Barrier::new(5);
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..500 {
                    store
                        .transaction(keys, |entries| {
                            let a = *entries[0].unwrap().value;
                            let b = *entries[1].unwrap().value;
                            assert_eq!(a, b);
                            ([Change::set(a + 1), Change::set(b + 1)], ())
                        })
                        .unwrap();
                }
            });
        }
        start.wait();
        for _ in 0..2_000 {
            store
                .transaction(keys, |entries| {
                    assert_eq!(entries[0].unwrap().value, entries[1].unwrap().value);
                    ([Change::Keep, Change::Keep], ())
                })
                .unwrap();
        }
    });
    assert_eq!(store.read(&keys[0], |v| v.copied()), Some(2_000));
    assert_eq!(store.read(&keys[1], |v| v.copied()), Some(2_000));
}

#[test]
fn paused_declared_footprint_does_not_block_an_unrelated_region() {
    let store = Store::<u64, u64, Identity>::with_hasher_and_shards(0, 4, Identity);
    let keys = [0, 1_u64 << 32];
    let unrelated = 2_u64 << 32;
    let (inside_tx, inside_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    thread::scope(|scope| {
        let worker_store = &store;
        scope.spawn(move || {
            worker_store
                .transaction(keys, |_| {
                    inside_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    ([Change::set(1), Change::set(1)], ())
                })
                .unwrap();
        });
        inside_rx.recv().unwrap();
        scope.spawn(|| {
            store.insert(unrelated, 9);
            assert_eq!(store.read(&unrelated, |v| v.copied()), Some(9));
            done_tx.send(()).unwrap();
        });
        let completed = done_rx.recv_timeout(Duration::from_secs(5));
        release_tx.send(()).unwrap();
        completed.unwrap();
    });
}

fn exercise_mixed<const F: bool, const C: bool, const ONE: bool, const PACK: bool>() {
    let store =
        Store::<u64, u64, Collisions, F, C, ONE, PACK>::with_hasher_and_shards(0, 1, Collisions);
    let now = Instant::now();
    let past = now - Duration::from_secs(1);
    let future = now + Duration::from_secs(86_400);
    let mut model: BTreeMap<u64, (u64, Option<Instant>)> = BTreeMap::new();
    let mut rng = 0x73ac_d9e1_59f0_021b_u64;
    let visible = |value: Option<&(u64, Option<Instant>)>| {
        value
            .filter(|(_, d)| d.is_none_or(|d| d > now))
            .map(|v| v.0)
    };
    for step in 0..10_000_u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let key = (rng >> 7) % 64;
        let deadline = match (rng >> 15) % 4 {
            0 => None,
            1 => Some(past),
            2 => Some(future + Duration::from_secs(key)),
            _ => Some(future - Duration::from_secs(key)),
        };
        match rng % 6 {
            0 => {
                let expected = visible(model.get(&key));
                let actual = match deadline {
                    Some(d) => store.insert_until(key, step, d),
                    None => store.insert(key, step),
                };
                assert_eq!(actual, expected);
                model.insert(key, (step, deadline));
            }
            1 => {
                assert_eq!(store.remove(&key), visible(model.get(&key)));
                model.remove(&key);
            }
            2 => {
                let exists = visible(model.get(&key)).is_some();
                assert_eq!(store.renew(key, deadline), exists);
                if exists {
                    model.get_mut(&key).unwrap().1 = deadline;
                }
            }
            3 => {
                let expected = model
                    .values()
                    .filter(|(_, d)| d.is_some_and(|d| d <= now))
                    .count();
                assert_eq!(store.sweep(1).removed, expected);
                model.retain(|_, (_, d)| d.is_none_or(|d| d > now));
            }
            4 => {
                let keys = [key, (key + 1) % 64, (key + 2) % 64];
                let expected = keys.map(|key| visible(model.get(&key)));
                let observed = store
                    .transaction(keys, |entries| {
                        (
                            [Change::set(step), Change::Delete, Change::Renew(deadline)],
                            entries.map(|entry| entry.map(|e| *e.value)),
                        )
                    })
                    .unwrap();
                assert_eq!(observed, expected);
                model.insert(keys[0], (step, None));
                model.remove(&keys[1]);
                if expected[2].is_some() {
                    model.get_mut(&keys[2]).unwrap().1 = deadline;
                }
            }
            _ => assert_eq!(store.read(&key, |v| v.copied()), visible(model.get(&key))),
        }
        assert_eq!(store.resident_len(), model.len());
        if step % 32 == 0 {
            for key in 0..64 {
                assert_eq!(store.read(&key, |v| v.copied()), visible(model.get(&key)));
            }
        }
    }
}

#[test]
fn changing_minima_overflow_and_transactions_match_independent_map() {
    exercise_mixed::<true, false, false, false>();
    exercise_mixed::<false, true, false, false>();
    exercise_mixed::<true, true, false, false>();
}

#[test]
fn single_minimum_and_packed_modes_match_independent_map() {
    exercise_mixed::<true, false, true, false>();
    exercise_mixed::<true, true, true, false>();
    exercise_mixed::<false, false, false, true>();
    exercise_mixed::<false, true, false, true>();
}

/// Every key has the same low 61 bits, but eight distinct full hashes. Keys
/// congruent modulo eight also collide in the full hash and need exact Eq.
#[derive(Clone, Copy)]
struct UpperBits;
struct UpperBitsHasher(U64Hasher);
impl Hasher for UpperBitsHasher {
    fn finish(&self) -> u64 {
        ((self.0.finish() & 7) << 61) | 0x55
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0.write(bytes);
    }
    fn write_u64(&mut self, value: u64) {
        self.0.write_u64(value);
    }
}
impl BuildHasher for UpperBits {
    type Hasher = UpperBitsHasher;
    fn build_hasher(&self) -> UpperBitsHasher {
        UpperBitsHasher(U64Hasher(0))
    }
}

fn exercise_native_relocation<const ONE: bool, const PACK: bool>() {
    struct Native {
        generation: u64,
        payload: Box<[u8]>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let native = |generation| Native {
        generation,
        payload: vec![generation as u8; 31].into_boxed_slice(),
        drops: Arc::clone(&drops),
    };
    let store = Store::<u64, Native, UpperBits, true, false, ONE, PACK>::with_hasher_and_shards(
        24, 1, UpperBits,
    );
    let keys: Vec<u64> = (0..64).collect();
    let prepared: Vec<_> = keys.iter().map(|key| store.prepare_read(key)).collect();
    let future = Instant::now() + Duration::from_secs(86_400);
    for key in 0..8 {
        store.insert_until(key, native(key), future + Duration::from_secs(key));
    }
    let addresses: Vec<_> = prepared[..8]
        .iter()
        .map(|read| {
            read.read(|value| {
                let value = value.unwrap();
                (
                    value as *const Native as usize,
                    value.payload.as_ptr() as usize,
                )
            })
        })
        .collect();
    assert!(prepared[63].read(|value| value.is_none()));
    let calls = AtomicUsize::new(0);
    // All four keys start in one cell. The first renewal may move a minimum
    // witness, deletion may move another owner, and later changes must resolve
    // their original coordinates against current exact identities.
    let seen = store
        .transaction([0, 1, 2, 3], |entries| {
            calls.fetch_add(1, Ordering::Relaxed);
            (
                [
                    Change::Renew(Some(future + Duration::from_secs(100))),
                    Change::Delete,
                    Change::Renew(Some(Instant::now() - Duration::from_secs(1))),
                    Change::set(native(103)),
                ],
                entries.map(|entry| entry.unwrap().value.generation),
            )
        })
        .unwrap();
    assert_eq!(seen, [0, 1, 2, 3]);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    assert!(prepared[1].read(|value| value.is_none()));
    assert!(prepared[2].read(|value| value.is_none()));
    assert_eq!(prepared[3].read(|value| value.unwrap().generation), 103);
    assert!(!store.renew(2, None));
    assert_eq!(store.sweep(1).removed, 1);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
    store.insert(1, native(101));
    assert_eq!(prepared[1].read(|value| value.unwrap().generation), 101);
    for key in 8..64 {
        store.insert_until(key, native(key), future - Duration::from_secs(key));
        assert!(store.renew(0, Some(future - Duration::from_secs(key + 100))));
        assert_eq!(
            prepared[0].read(|value| value.unwrap() as *const Native as usize),
            addresses[0].0
        );
    }
    for key in [0, 4, 5, 6, 7] {
        assert_eq!(
            prepared[key].read(|value| {
                let value = value.unwrap();
                (
                    value as *const Native as usize,
                    value.payload.as_ptr() as usize,
                )
            }),
            addresses[key]
        );
    }
    for key in 0..64 {
        let expected = match key {
            1 => Some(101),
            2 => None,
            3 => Some(103),
            _ => Some(key),
        };
        assert_eq!(
            prepared[key as usize].read(|value| value.map(|value| value.generation)),
            expected
        );
    }
    let owned = store.remove(&0).unwrap();
    assert_eq!(owned.generation, 0);
    assert_eq!(owned.payload.as_ptr() as usize, addresses[0].1);
    assert!(prepared[0].read(|value| value.is_none()));
    drop(owned);
    assert_eq!(drops.load(Ordering::SeqCst), 4);
    drop(prepared);
    drop(store);
    // Eight initial values, two replacements/reinsertions, 56 later inserts.
    assert_eq!(drops.load(Ordering::SeqCst), 66);
}

#[test]
fn single_and_packed_whole_store_relocation_preserves_native_ownership() {
    exercise_native_relocation::<true, false>();
    exercise_native_relocation::<false, true>();
}

fn exercise_unordered_keys<const ONE: bool, const PACK: bool>() {
    // Deliberately neither Ord nor Clone. All hashes collide, so a hidden
    // ordering requirement cannot be bypassed by distinct hash words.
    #[derive(Debug, Eq, PartialEq, Hash)]
    struct Key(u64);
    struct Native {
        value: u64,
        bytes: Box<[u8]>,
    }
    let native = |value| Native {
        value,
        bytes: vec![value as u8; 17].into_boxed_slice(),
    };
    let store = Store::<Key, Native, Collisions, true, false, ONE, PACK>::with_hasher_and_shards(
        0, 1, Collisions,
    );
    let future = Instant::now() + Duration::from_secs(86_400);
    let past = Instant::now() - Duration::from_secs(1);
    for key in 0..24 {
        store.insert_until(Key(key), native(key), future + Duration::from_secs(key));
    }
    let query = Key(20);
    let prepared = store.prepare_read(&query);
    let address = prepared.read(|v| v.unwrap() as *const Native as usize);
    let original_bytes = store.read(&Key(0), |v| v.unwrap().bytes.as_ptr() as usize);
    let snapshot = store
        .transaction([Key(0), Key(1), Key(2), Key(25)], |entries| {
            (
                [
                    Change::Renew(Some(future - Duration::from_secs(100))),
                    Change::Delete,
                    Change::until(native(202), past),
                    Change::set(native(25)),
                ],
                entries.map(|entry| entry.map(|e| e.value.value)),
            )
        })
        .unwrap();
    assert_eq!(snapshot, [Some(0), Some(1), Some(2), None]);
    assert!(!store.renew(Key(2), None));
    assert_eq!(store.sweep(1).removed, 1);
    assert!(store.insert_if_absent(Key(1), native(101), None));
    assert_eq!(store.read(&Key(1), |v| v.unwrap().value), 101);
    assert!(
        store
            .transaction::<2, ()>([Key(1), Key(1)], |_| {
                panic!("duplicate unordered keys must reject before callback")
            })
            .is_err()
    );
    for key in 24..100 {
        store.insert_until(Key(key), native(key), future - Duration::from_secs(key));
        assert_eq!(prepared.read(|v| v.unwrap().value), 20);
        assert_eq!(
            prepared.read(|v| v.unwrap() as *const Native as usize),
            address
        );
    }
    let owned = store.remove(&Key(0)).unwrap();
    assert_eq!(owned.value, 0);
    assert_eq!(owned.bytes.as_ptr() as usize, original_bytes);
    assert!(store.read(&Key(0), |v| v.is_none()));
    assert!(store.read(&Key(2), |v| v.is_none()));
    assert_eq!(store.read(&Key(25), |v| v.unwrap().value), 25);
}

#[test]
fn eq_hash_only_non_clone_keys_work_through_all_new_representations() {
    exercise_unordered_keys::<false, false>();
    exercise_unordered_keys::<true, false>();
    exercise_unordered_keys::<false, true>();
}
