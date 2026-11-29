//! Adapted from C5 via the direct-native semantic audit; grouped-Swiss author validation.
//! No cross-operation outer-value address stability is assumed.
use integrated_grouped_swiss::{Change, Store};
use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::marker::PhantomPinned;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Eq, Hash, PartialEq)]
struct Key(u64); // Deliberately neither Ord nor Clone.
impl Borrow<u64> for Key {
    fn borrow(&self) -> &u64 {
        &self.0
    }
}

#[derive(Clone, Copy)]
struct Collapsed48;
struct WordHasher(u64);
impl Hasher for WordHasher {
    fn finish(&self) -> u64 {
        // All keys share low 48 bits. Keys separated by 2^16 also repeat
        // the full hash and therefore need a complete exact-key comparison.
        ((self.0 & 0xffff) << 48) | 0x55
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 = bytes
            .iter()
            .take(8)
            .enumerate()
            .fold(0, |v, (i, byte)| v | (u64::from(*byte) << (8 * i)));
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}
impl BuildHasher for Collapsed48 {
    type Hasher = WordHasher;
    fn build_hasher(&self) -> WordHasher {
        WordHasher(0)
    }
}

struct Native {
    generation: u64,
    bytes: Box<[u8]>,
    drops: Arc<AtomicUsize>,
    _pin: PhantomPinned,
}
impl Drop for Native {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

fn logical_key(index: u64) -> u64 {
    index % 48 + ((index / 48) << 16)
}

fn exercise_reference<const H: usize>() {
    let births = AtomicUsize::new(0);
    let drops = Arc::new(AtomicUsize::new(0));
    let make = |generation| {
        births.fetch_add(1, Ordering::SeqCst);
        Native {
            generation,
            bytes: vec![generation as u8; 17].into_boxed_slice(),
            drops: Arc::clone(&drops),
            _pin: PhantomPinned,
        }
    };
    let store = Store::<Key, Native, Collapsed48, H>::with_hasher_and_shards(0, 1, Collapsed48);
    let now = Instant::now();
    let past = now - Duration::from_secs(1);
    let future = now + Duration::from_secs(86_400);
    let mut model = BTreeMap::<u64, (u64, Option<Instant>)>::new();
    let visible = |value: Option<&(u64, Option<Instant>)>| {
        value
            .filter(|(_, d)| d.is_none_or(|d| now < d))
            .map(|v| v.0)
    };
    let query = Key(0);
    let prepared = store.prepare_read(&query);
    assert!(prepared.read(|value| value.is_none()));
    let mut rng = 0x32ec_c414_85a0_d1ef_u64;
    let calls = AtomicUsize::new(0);
    let mut expected_calls = 0;
    for step in 0..10_000_u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let index = (rng >> 9) % 96;
        let key = logical_key(index);
        let deadline = match (rng >> 17) % 4 {
            0 => None,
            1 => Some(past),
            2 => Some(future + Duration::from_secs(index)),
            _ => Some(future - Duration::from_secs(index)),
        };
        match rng % 7 {
            0 => {
                let previous = match deadline {
                    Some(d) => store.insert_until(Key(key), make(step), d),
                    None => store.insert(Key(key), make(step)),
                };
                assert_eq!(
                    previous.as_ref().map(|v| v.generation),
                    visible(model.get(&key))
                );
                model.insert(key, (step, deadline));
            }
            1 => {
                let previous = store.remove(&Key(key));
                assert_eq!(
                    previous.as_ref().map(|v| v.generation),
                    visible(model.get(&key))
                );
                model.remove(&key);
            }
            2 => {
                let live = visible(model.get(&key)).is_some();
                assert_eq!(store.renew(Key(key), deadline), live);
                if live {
                    model.get_mut(&key).unwrap().1 = deadline;
                }
            }
            3 => {
                let expected = model
                    .values()
                    .filter(|(_, d)| d.is_some_and(|d| d <= now))
                    .count();
                assert_eq!(store.sweep(1).removed, expected);
                model.retain(|_, (_, d)| d.is_none_or(|d| now < d));
            }
            4 => {
                let keys = [
                    key,
                    logical_key((index + 1) % 96),
                    logical_key((index + 2) % 96),
                ];
                let expected = keys.map(|key| visible(model.get(&key)));
                let actual = store
                    .transaction(keys.map(Key), |entries| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        (
                            [
                                Change::Put {
                                    value: make(step),
                                    expires_at: deadline,
                                },
                                Change::Delete,
                                Change::Renew(deadline),
                            ],
                            entries.map(|e| e.map(|e| e.value.generation)),
                        )
                    })
                    .unwrap();
                expected_calls += 1;
                assert_eq!(actual, expected);
                model.insert(keys[0], (step, deadline));
                model.remove(&keys[1]);
                if expected[2].is_some() {
                    model.get_mut(&keys[2]).unwrap().1 = deadline;
                }
            }
            5 => {
                let absent = visible(model.get(&key)).is_none();
                assert_eq!(
                    store.insert_if_absent(Key(key), make(step), deadline),
                    absent
                );
                if absent {
                    model.insert(key, (step, deadline));
                }
            }
            _ => assert_eq!(
                store.read(&Key(key), |value| value.map(|v| {
                    assert_eq!(v.bytes[16], v.generation as u8);
                    v.generation
                })),
                visible(model.get(&key)),
            ),
        }
        assert_eq!(store.resident_len(), model.len());
        assert_eq!(
            prepared.read(|v| v.map(|v| v.generation)),
            visible(model.get(&0))
        );
        if step % 64 == 0 {
            for index in 0..96 {
                let key = logical_key(index);
                assert_eq!(
                    store.read(&Key(key), |value| value.map(|v| v.generation)),
                    visible(model.get(&key)),
                );
            }
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), expected_calls);
    drop(store);
    assert_eq!(drops.load(Ordering::SeqCst), births.load(Ordering::SeqCst));
}

#[test]
fn direct_gate_modes_match_the_independent_native_reference_under_48_bit_collisions() {
    exercise_reference::<16>();
    exercise_reference::<64>();
    exercise_reference::<256>();
    exercise_reference::<1024>();
}

struct Births {
    created: AtomicUsize,
    drops: Box<[AtomicUsize]>,
}
impl Births {
    fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            created: AtomicUsize::new(0),
            drops: (0..capacity).map(|_| AtomicUsize::new(0)).collect(),
        })
    }
    fn make(self: &Arc<Self>, generation: u64) -> Tracked {
        let id = self.created.fetch_add(1, Ordering::SeqCst);
        assert!(id < self.drops.len());
        Tracked {
            generation,
            bytes: vec![generation as u8; 257].into_boxed_slice(),
            id,
            births: Arc::clone(self),
            _pin: PhantomPinned,
        }
    }
    fn assert_finished(&self) {
        let created = self.created.load(Ordering::SeqCst);
        for (id, drops) in self.drops.iter().take(created).enumerate() {
            assert_eq!(drops.load(Ordering::SeqCst), 1, "native birth {id}");
        }
    }
}

// Non-Clone and !Unpin, but not pinned: normal owned moves remain legal.
struct Tracked {
    generation: u64,
    bytes: Box<[u8]>,
    id: usize,
    births: Arc<Births>,
    _pin: PhantomPinned,
}
impl Drop for Tracked {
    fn drop(&mut self) {
        self.births.drops[self.id].fetch_add(1, Ordering::SeqCst);
    }
}

fn full_collision_key(index: u64) -> u64 {
    index << 16
}

fn exercise_reuse<const H: usize>() {
    let births = Births::new(512);
    let store = Store::<Key, Tracked, Collapsed48, H>::with_hasher_and_shards(0, 1, Collapsed48);
    for index in 0..8 {
        store.insert(Key(full_collision_key(index)), births.make(index));
    }
    let zero = full_collision_key(0);
    let one = full_collision_key(1);
    let late = full_collision_key(259);
    let prepared = store.prepare_read(&zero);
    let survivor = store.prepare_read(&one);
    let negative = store.prepare_read(&late);
    let first_payload = prepared.read(|v| v.unwrap().bytes.as_ptr() as usize);
    let survivor_payload = survivor.read(|v| v.unwrap().bytes.as_ptr() as usize);
    assert!(negative.read(|v| v.is_none()));

    let first = store.remove(&zero).unwrap();
    assert_eq!(first.generation, 0);
    assert_eq!(first.bytes.as_ptr() as usize, first_payload);
    drop(first);
    store.insert(Key(full_collision_key(8)), births.make(8));
    // The old slot can now contain a different exact key with the same full hash.
    assert!(prepared.read(|v| v.is_none()));
    store.remove(&full_collision_key(8));
    store.insert(Key(zero), births.make(1000));
    assert_eq!(prepared.read(|v| v.unwrap().generation), 1000);
    store.remove(&zero);
    store.insert(Key(zero), births.make(2000));
    // No intervening hinted read: a reused same-key slot denotes its new value.
    assert_eq!(prepared.read(|v| v.unwrap().generation), 2000);

    for index in 9..258 {
        store.insert(Key(full_collision_key(index)), births.make(index));
        assert_eq!(survivor.read(|v| v.unwrap().generation), 1);
        assert_eq!(
            survivor.read(|v| v.unwrap().bytes.as_ptr() as usize),
            survivor_payload
        );
    }
    store
        .transaction(
            [1, 2, 258, 259].map(|index| Key(full_collision_key(index))),
            |entries| {
                assert_eq!(entries[0].unwrap().value.generation, 1);
                assert_eq!(entries[1].unwrap().value.generation, 2);
                assert!(entries[2].is_none() && entries[3].is_none());
                (
                    [
                        Change::Renew(None),
                        Change::Delete,
                        Change::set(births.make(258)),
                        Change::set(births.make(259)),
                    ],
                    (),
                )
            },
        )
        .unwrap();
    assert_eq!(negative.read(|v| v.unwrap().generation), 259);
    let owned_survivor = store.remove(&one).unwrap();
    assert_eq!(owned_survivor.bytes.as_ptr() as usize, survivor_payload);
    drop(owned_survivor);
    for index in 0..260 {
        store.remove(&full_collision_key(index));
    }
    assert_eq!(store.resident_len(), 0);
    assert!(prepared.read(|v| v.is_none()));
    assert!(survivor.read(|v| v.is_none()));
    assert!(negative.read(|v| v.is_none()));
    store.insert(Key(one), births.make(9001));
    store.insert(Key(late), births.make(9259));
    assert_eq!(survivor.read(|v| v.unwrap().generation), 9001);
    assert_eq!(negative.read(|v| v.unwrap().generation), 9259);
    assert!(prepared.read(|v| v.is_none()));
    drop(store);
    births.assert_finished();
}

#[test]
fn current_key_hints_survive_colliding_slot_reuse_growth_and_empty_refill() {
    exercise_reuse::<16>();
    exercise_reuse::<64>();
    exercise_reuse::<256>();
    exercise_reuse::<1024>();
}

fn exercise_transaction_growth<const H: usize>() {
    let births = Births::new(128);
    let store = Store::<Key, Tracked, Collapsed48, H>::with_hasher_and_shards(0, 1, Collapsed48);
    for index in 0..4 {
        store.insert(Key(full_collision_key(index)), births.make(index));
    }
    let query = full_collision_key(1);
    let prepared = store.prepare_read(&query);
    let nested = prepared.read(|v| v.unwrap().bytes.as_ptr() as usize);
    let calls = AtomicUsize::new(0);
    store
        .transaction(
            std::array::from_fn::<_, 40, _>(|i| Key(full_collision_key(i as u64))),
            |entries| {
                calls.fetch_add(1, Ordering::SeqCst);
                for (i, entry) in entries.iter().enumerate() {
                    assert_eq!(
                        entry.map(|e| e.value.generation),
                        (i < 4).then_some(i as u64)
                    );
                }
                (
                    std::array::from_fn(|i| match i {
                        0 => Change::Delete,
                        1 => Change::Renew(None),
                        2 => Change::Keep,
                        _ => Change::set(births.make(100 + i as u64)),
                    }),
                    (),
                )
            },
        )
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(store.resident_len(), 39);
    assert_eq!(
        prepared.read(|v| v.unwrap().bytes.as_ptr() as usize),
        nested
    );
    for index in 0..40 {
        let expected = match index {
            0 => None,
            1 | 2 => Some(index),
            _ => Some(100 + index),
        };
        assert_eq!(
            store.read(&full_collision_key(index), |v| v.map(|v| v.generation)),
            expected
        );
    }

    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), _> =
                store.transaction([1, 4, 41].map(|i| Key(full_collision_key(i))), |entries| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(entries[0].unwrap().value.generation, 1);
                    let _staged = [
                        Change::Delete,
                        Change::set(births.make(904)),
                        Change::set(births.make(941)),
                    ];
                    panic!("intentional arena transaction preparation failure")
                });
        }))
        .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(prepared.read(|v| v.unwrap().generation), 1);
    assert_eq!(
        store.read(&full_collision_key(4), |v| v.unwrap().generation),
        104
    );
    assert!(store.read(&full_collision_key(41), |v| v.is_none()));

    let never_published = births.make(999);
    let calls_ref = &calls;
    assert!(
        store
            .transaction([Key(query), Key(query)], move |_| {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                ([Change::set(never_published), Change::Delete], ())
            })
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let past = Instant::now() - Duration::from_secs(1);
    store
        .transaction([0, 1, 4].map(|i| Key(full_collision_key(i))), |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            (
                [
                    Change::set(births.make(1000)),
                    Change::Renew(Some(past)),
                    Change::Delete,
                ],
                (),
            )
        })
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(!store.renew(Key(query), None));
    assert!(prepared.read(|v| v.is_none()));
    assert_eq!(store.sweep(1).removed, 1);
    store
        .transaction::<0, _>([], |entries| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert!(entries.is_empty());
            ([], ())
        })
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    drop(store);
    births.assert_finished();
}

#[test]
fn growth_is_after_one_callback_and_panics_or_duplicates_publish_no_changes() {
    exercise_transaction_growth::<16>();
    exercise_transaction_growth::<64>();
    exercise_transaction_growth::<256>();
    exercise_transaction_growth::<1024>();
}

fn exercise_borrow<const H: usize>() {
    let births = Births::new(4);
    let store = Store::<u64, Tracked, _, H>::with_shards(0, 1);
    store.insert(7, births.make(7));
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (attempt_tx, attempt_rx) = mpsc::channel();
    let (owned_tx, owned_rx) = mpsc::channel();
    let owned = thread::scope(|scope| {
        let reader_store = &store;
        scope.spawn(move || {
            reader_store.read(&7, |entry| {
                let value = entry.unwrap();
                let during_borrow = value as *const Tracked as usize;
                let nested = value.bytes.as_ptr() as usize;
                entered_tx.send(nested).unwrap();
                release_rx.recv().unwrap();
                // Addresses are checked only within this continuously held borrow.
                assert_eq!(value as *const Tracked as usize, during_borrow);
                assert_eq!(value.bytes.as_ptr() as usize, nested);
                assert_eq!(value.bytes[256], 7);
            });
        });
        let nested = entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let writer_store = &store;
        scope.spawn(move || {
            attempt_tx.send(()).unwrap();
            owned_tx
                .send(writer_store.remove(&7).unwrap())
                .unwrap_or_else(|_| panic!("owned-value receiver disappeared"));
        });
        attempt_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(
            owned_rx.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        assert_eq!(births.drops[0].load(Ordering::SeqCst), 0);
        release_tx.send(()).unwrap();
        let owned = owned_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(owned.bytes.as_ptr() as usize, nested);
        assert_eq!(owned.generation, 7);
        owned
    });
    assert!(store.read(&7, |v| v.is_none()));
    assert_eq!(births.drops[0].load(Ordering::SeqCst), 0);
    drop(owned);
    drop(store);
    births.assert_finished();
}

#[test]
fn paused_native_borrow_blocks_owned_return_in_every_gate_mode() {
    exercise_borrow::<16>();
    exercise_borrow::<64>();
    exercise_borrow::<256>();
    exercise_borrow::<1024>();
}

#[derive(Clone, Copy)]
struct Identity;
struct IdentityHasher(u64);
impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0 = bytes
            .iter()
            .take(8)
            .enumerate()
            .fold(0, |v, (i, byte)| v | (u64::from(*byte) << (8 * i)));
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}
impl BuildHasher for Identity {
    type Hasher = IdentityHasher;
    fn build_hasher(&self) -> IdentityHasher {
        IdentityHasher(0)
    }
}

fn exercise_concurrent_pair<const H: usize>() {
    let store = Store::<u64, u64, Identity, H>::with_hasher_and_shards(0, 4, Identity);
    let left = 0;
    let right = 1 << 32;
    store.insert(left, 0);
    store.insert(right, 0);
    let calls = AtomicUsize::new(0);
    let start = Barrier::new(4);
    thread::scope(|scope| {
        for writer in 0..2 {
            let store = &store;
            let calls = &calls;
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for step in 0..250 {
                    let scratch = ((writer + 2) << 32) + step;
                    store
                        .transaction([left, right, scratch], |entries| {
                            calls.fetch_add(1, Ordering::SeqCst);
                            let a = *entries[0].unwrap().value;
                            let b = *entries[1].unwrap().value;
                            assert_eq!(a, b);
                            (
                                [Change::set(a + 1), Change::set(b + 1), Change::set(step)],
                                (),
                            )
                        })
                        .unwrap();
                }
            });
        }
        let reader_store = &store;
        let reader_start = &start;
        scope.spawn(move || {
            reader_start.wait();
            for _ in 0..500 {
                reader_store
                    .transaction([left, right], |entries| {
                        assert_eq!(*entries[0].unwrap().value, *entries[1].unwrap().value);
                        ([Change::Keep, Change::Keep], ())
                    })
                    .unwrap();
            }
        });
        start.wait();
    });
    assert_eq!(calls.load(Ordering::SeqCst), 500);
    assert_eq!(store.read(&left, |v| v.copied()), Some(500));
    assert_eq!(store.read(&right, |v| v.copied()), Some(500));
    assert_eq!(store.resident_len(), 502);
}

#[test]
fn growing_direct_tables_keep_complete_cross_region_transaction_visibility() {
    exercise_concurrent_pair::<16>();
    exercise_concurrent_pair::<64>();
    exercise_concurrent_pair::<256>();
    exercise_concurrent_pair::<1024>();
}
