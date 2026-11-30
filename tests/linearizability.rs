//! Check recorded invocation/response histories against a sequential specification.
//! The model deliberately knows nothing about hashes, buckets, locks, or storage layout.
use nazo_state::{Change, Store};
use std::collections::HashSet;
use std::sync::{
    Barrier,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug)]
enum Operation {
    Read(usize),
    Put(usize, u64),
    Claim(usize, u64),
    Take(usize),
    Compare(usize, Option<u64>, u64),
    Swap,
    ReadPair,
    ReadMany,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Value(Option<u64>),
    Claimed(bool),
    Pair([Option<u64>; 2]),
}

#[derive(Clone, Copy, Debug)]
struct Event {
    operation: Operation,
    result: Outcome,
    invocation: u64,
    response: u64,
}

fn model(operation: Operation, state: &mut [Option<u64>; 2]) -> Outcome {
    match operation {
        Operation::Read(key) => Outcome::Value(state[key]),
        Operation::Put(key, value) => Outcome::Value(state[key].replace(value)),
        Operation::Claim(key, value) => {
            let claimed = state[key].is_none();
            if claimed {
                state[key] = Some(value);
            }
            Outcome::Claimed(claimed)
        }
        Operation::Take(key) => Outcome::Value(state[key].take()),
        Operation::Compare(key, expected, value) => {
            let changed = state[key] == expected;
            if changed {
                state[key] = Some(value);
            }
            Outcome::Claimed(changed)
        }
        Operation::Swap => {
            let old = *state;
            state.swap(0, 1);
            Outcome::Pair(old)
        }
        Operation::ReadPair | Operation::ReadMany => Outcome::Pair(*state),
    }
}

fn execute(store: &Store<usize, u64>, operation: Operation, pause: bool) -> Outcome {
    match operation {
        Operation::Read(key) => Outcome::Value(store.read(&key, |v| v.copied())),
        Operation::Put(key, value) => Outcome::Value(store.insert(key, value)),
        Operation::Claim(key, value) => Outcome::Claimed(store.insert_if_absent(key, value, None)),
        Operation::Take(key) => Outcome::Value(store.remove(&key)),
        Operation::Compare(key, expected, value) => Outcome::Claimed(store.update(key, |entry| {
            let changed = entry.map(|e| *e.value) == expected;
            if pause {
                std::thread::yield_now();
            }
            (
                if changed {
                    Change::set(value)
                } else {
                    Change::Keep
                },
                changed,
            )
        })),
        Operation::Swap | Operation::ReadPair => Outcome::Pair(
            store
                .transaction([0, 1], |entries| {
                    let old = entries.map(|e| e.map(|e| *e.value));
                    if pause {
                        std::thread::yield_now();
                    }
                    let changes = if matches!(operation, Operation::Swap) {
                        [old[1], old[0]].map(|v| v.map_or(Change::Delete, Change::set))
                    } else {
                        [Change::Keep, Change::Keep]
                    };
                    (changes, old)
                })
                .unwrap(),
        ),
        Operation::ReadMany => Outcome::Pair(store.read_many([&0, &1], |entries| {
            if pause {
                std::thread::yield_now();
            }
            entries.map(|entry| entry.map(|entry| *entry.value))
        })),
    }
}

/// A completed call must precede every call invoked after its response. For overlapping
/// calls, search every order consistent with that relation and the observed results.
fn is_linearizable(events: &[Event], initial: [Option<u64>; 2]) -> bool {
    assert!(events.len() < 64);
    let prerequisites: Vec<u64> = events
        .iter()
        .map(|event| {
            events.iter().enumerate().fold(0, |mask, (i, earlier)| {
                mask | if earlier.response < event.invocation {
                    1 << i
                } else {
                    0
                }
            })
        })
        .collect();
    let mut rejected = HashSet::new();
    fn search(
        events: &[Event],
        prerequisites: &[u64],
        done: u64,
        state: [Option<u64>; 2],
        rejected: &mut HashSet<(u64, [Option<u64>; 2])>,
    ) -> bool {
        if done == (1 << events.len()) - 1 {
            return true;
        }
        if rejected.contains(&(done, state)) {
            return false;
        }
        for (i, event) in events.iter().enumerate() {
            let bit = 1 << i;
            if done & bit != 0 || prerequisites[i] & !done != 0 {
                continue;
            }
            let mut next = state;
            if model(event.operation, &mut next) == event.result
                && search(events, prerequisites, done | bit, next, rejected)
            {
                return true;
            }
        }
        rejected.insert((done, state));
        false
    }
    search(events, &prerequisites, 0, initial, &mut rejected)
}

fn plan(seed: u64, thread: usize, step: usize) -> Operation {
    let n = seed
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add((thread * 17 + step * 23) as u64);
    let key = ((n >> 3) & 1) as usize;
    let value = 3 + seed * 16 + (thread * 4 + step) as u64;
    match n % 8 {
        0 => Operation::Read(key),
        1 => Operation::Put(key, value),
        2 => Operation::Claim(key, value),
        3 => Operation::Take(key),
        4 => Operation::Compare(key, Some(1 + key as u64), value),
        5 => Operation::Compare(key, None, value),
        6 => Operation::Swap,
        _ => Operation::ReadPair,
    }
}

#[test]
fn concurrent_histories_have_a_legal_serialization() {
    concurrent_histories(false);
}

#[test]
fn shared_observations_have_a_legal_serialization_with_native_mutations() {
    concurrent_histories(true);
}

fn concurrent_histories(shared: bool) {
    for shards in [1, 4, 256] {
        for seed in 0..64 {
            let store = Store::with_shards(0, shards);
            let initial = [Some(1), Some(2)];
            store.insert(0, 1);
            store.insert(1, 2);
            let order = AtomicU64::new(0);
            let start = Barrier::new(3);
            let mut events = std::thread::scope(|scope| {
                let handles: Vec<_> = (0..3)
                    .map(|thread| {
                        let store = &store;
                        let order = &order;
                        let start = &start;
                        scope.spawn(move || {
                            let mut recorded = Vec::with_capacity(4);
                            start.wait();
                            for step in 0..4 {
                                if (seed + thread as u64 + step as u64).is_multiple_of(2) {
                                    std::thread::yield_now();
                                }
                                let operation = match plan(seed, thread, step) {
                                    Operation::ReadPair if shared => Operation::ReadMany,
                                    operation => operation,
                                };
                                let invocation = order.fetch_add(1, Ordering::SeqCst);
                                let result = execute(store, operation, seed.is_multiple_of(3));
                                let response = order.fetch_add(1, Ordering::SeqCst);
                                recorded.push(Event {
                                    operation,
                                    result,
                                    invocation,
                                    response,
                                });
                            }
                            recorded
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap())
                    .collect::<Vec<_>>()
            });
            let invocation = order.fetch_add(1, Ordering::SeqCst);
            let operation = if shared {
                Operation::ReadMany
            } else {
                Operation::ReadPair
            };
            let result = execute(&store, operation, false);
            let response = order.fetch_add(1, Ordering::SeqCst);
            events.push(Event {
                operation,
                result,
                invocation,
                response,
            });
            assert!(
                is_linearizable(&events, initial),
                "no legal serialization: shards={shards}, seed={seed}, history={events:#?}"
            );
        }
    }
}

#[test]
fn checker_rejects_stale_reads_and_fractured_transactions() {
    let stale = [
        Event {
            operation: Operation::Put(0, 7),
            result: Outcome::Value(Some(1)),
            invocation: 0,
            response: 1,
        },
        Event {
            operation: Operation::Read(0),
            result: Outcome::Value(Some(1)),
            invocation: 2,
            response: 3,
        },
    ];
    assert!(!is_linearizable(&stale, [Some(1), Some(2)]));
    let fractured = [
        Event {
            operation: Operation::Swap,
            result: Outcome::Pair([Some(1), Some(2)]),
            invocation: 0,
            response: 3,
        },
        Event {
            operation: Operation::ReadPair,
            result: Outcome::Pair([Some(2), Some(2)]),
            invocation: 1,
            response: 2,
        },
    ];
    assert!(!is_linearizable(&fractured, [Some(1), Some(2)]));
    let mut fractured_shared = fractured;
    fractured_shared[1].operation = Operation::ReadMany;
    assert!(!is_linearizable(&fractured_shared, [Some(1), Some(2)]));
    let legal_overlap = [
        Event {
            operation: Operation::Put(0, 7),
            result: Outcome::Value(Some(1)),
            invocation: 0,
            response: 3,
        },
        Event {
            operation: Operation::Read(0),
            result: Outcome::Value(Some(7)),
            invocation: 1,
            response: 2,
        },
    ];
    assert!(is_linearizable(&legal_overlap, [Some(1), Some(2)]));
}
