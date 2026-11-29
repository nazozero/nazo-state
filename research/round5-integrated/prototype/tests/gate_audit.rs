//! Independent complete-operation checks for matched eager/lazy expiry gates.
//! All four gate modes retain the same authoritative native state semantics.
use integrated_state::{Change, Store};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Eq, Hash, PartialEq)]
struct Key(u64); // Deliberately neither Ord nor Clone.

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
}
impl Drop for Native {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

fn logical_key(index: u64) -> u64 {
    index % 48 + ((index / 48) << 16)
}

fn exercise_reference<const H: u8>() {
    let births = AtomicUsize::new(0);
    let drops = Arc::new(AtomicUsize::new(0));
    let make = |generation| {
        births.fetch_add(1, Ordering::SeqCst);
        Native {
            generation,
            bytes: vec![generation as u8; 17].into_boxed_slice(),
            drops: Arc::clone(&drops),
        }
    };
    let store =
        Store::<Key, Native, Collapsed48, true, false, false, false, H>::with_hasher_and_shards(
            0,
            1,
            Collapsed48,
        );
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
                store.read(&Key(key), |value| value.map(|v| v.generation)),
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
fn all_gate_modes_match_an_independent_native_map_under_48_bit_collisions() {
    exercise_reference::<1>();
    exercise_reference::<2>();
    exercise_reference::<3>();
    exercise_reference::<4>();
}

fn exercise_native_survivors<const H: u8>() {
    let drops = Arc::new(AtomicUsize::new(0));
    let make = |generation| Native {
        generation,
        bytes: vec![generation as u8; 257].into_boxed_slice(),
        drops: Arc::clone(&drops),
    };
    let store =
        Store::<Key, Native, Collapsed48, true, false, false, false, H>::with_hasher_and_shards(
            0,
            1,
            Collapsed48,
        );
    let future = Instant::now() + Duration::from_secs(86_400);
    let past = Instant::now() - Duration::from_secs(1);
    for key in 0..8 {
        store.insert_until(Key(key), make(key), future + Duration::from_secs(key));
    }
    let query = Key(0);
    let prepared = store.prepare_read(&query);
    let addresses = prepared.read(|v| {
        let value = v.unwrap();
        (
            value as *const Native as usize,
            value.bytes.as_ptr() as usize,
        )
    });
    let calls = AtomicUsize::new(0);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _: Result<(), _> = store.transaction([Key(0), Key(1)], |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                panic!("intentional callback abort before publication")
            });
        }))
        .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    store
        .transaction([Key(0), Key(1), Key(2), Key(3)], |entries| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(entries.map(|e| e.unwrap().value.generation), [0, 1, 2, 3]);
            (
                [
                    Change::Renew(None),
                    Change::Delete,
                    Change::Renew(Some(past)),
                    Change::set(make(103)),
                ],
                (),
            )
        })
        .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    assert!(!store.renew(Key(2), None));
    assert_eq!(store.sweep(1).removed, 1);
    assert_eq!(drops.load(Ordering::SeqCst), 3);
    for key in 8..96 {
        store.insert_until(Key(key), make(key), future - Duration::from_secs(key));
        assert_eq!(
            prepared.read(|v| v.unwrap() as *const Native as usize),
            addresses.0
        );
    }
    // A complete full-hash collision still has a different exact key.
    store.insert(Key(1 << 16), make(1000));
    assert_eq!(prepared.read(|v| v.unwrap().generation), 0);
    assert_eq!(store.read(&Key(1 << 16), |v| v.unwrap().generation), 1000);
    let owned = store.remove(&Key(0)).unwrap();
    assert_eq!(owned.generation, 0);
    assert_eq!(owned.bytes.as_ptr() as usize, addresses.1);
    assert_eq!(owned.bytes[256], 0);
    assert!(prepared.read(|v| v.is_none()));
    drop(owned);
    drop(store);
    assert_eq!(drops.load(Ordering::SeqCst), 98);
}

#[test]
fn gate_modes_preserve_native_addresses_owned_return_and_callback_atomicity() {
    exercise_native_survivors::<1>();
    exercise_native_survivors::<2>();
    exercise_native_survivors::<3>();
    exercise_native_survivors::<4>();
}

#[derive(Clone, Copy)]
struct Distributed;
struct DistributedHasher(WordHasher);
impl Hasher for DistributedHasher {
    fn finish(&self) -> u64 {
        let key = self.0.0;
        ((key & 7) << 48) | (((key >> 16) & 3) << 32) | 0x55
    }
    fn write(&mut self, bytes: &[u8]) {
        self.0.write(bytes);
    }
    fn write_u64(&mut self, value: u64) {
        self.0.write_u64(value);
    }
}
impl BuildHasher for Distributed {
    type Hasher = DistributedHasher;
    fn build_hasher(&self) -> DistributedHasher {
        DistributedHasher(WordHasher(0))
    }
}

fn exercise_cross_region<const H: u8>() {
    let store =
        Store::<Key, u64, Distributed, true, false, false, false, H>::with_hasher_and_shards(
            0,
            4,
            Distributed,
        );
    let future = Instant::now() + Duration::from_secs(86_400);
    let past = Instant::now() - Duration::from_secs(1);
    for region in 0..4 {
        store.insert(Key(region << 16), 0);
    }
    store.insert_until(Key(2 << 16), 22, past);
    assert!(!store.renew(Key(2 << 16), None));
    thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..250 {
                    store
                        .transaction([Key(0), Key(1 << 16)], |entries| {
                            let [left, right] = entries.map(|e| *e.unwrap().value);
                            assert_eq!(left, right);
                            (
                                [
                                    Change::until(left + 1, future),
                                    Change::until(right + 1, future),
                                ],
                                (),
                            )
                        })
                        .unwrap();
                }
            });
        }
        for _ in 0..500 {
            store
                .transaction([Key(1 << 16), Key(0)], |entries| {
                    assert_eq!(entries[0].unwrap().value, entries[1].unwrap().value);
                    ([Change::Keep, Change::Keep], ())
                })
                .unwrap();
        }
    });
    assert_eq!(store.read(&Key(0), |v| v.copied()), Some(500));
    assert_eq!(store.read(&Key(1 << 16), |v| v.copied()), Some(500));
    assert_eq!(store.sweep(4).removed, 1);
    assert_eq!(store.read(&Key(3 << 16), |v| v.copied()), Some(0));
    store
        .transaction([Key(0), Key(1 << 16)], |_| {
            ([Change::Renew(Some(past)), Change::Renew(Some(past))], ())
        })
        .unwrap();
    assert_eq!(store.sweep(4).removed, 2);
    assert_eq!(store.resident_len(), 1);
}

#[test]
fn gate_modes_publish_cross_region_transactions_and_keep_independent_wake_hints() {
    exercise_cross_region::<1>();
    exercise_cross_region::<2>();
    exercise_cross_region::<3>();
    exercise_cross_region::<4>();
}
