//! Native SC histories checked against a representation-independent scalar model.
//! Instrumentation is itself SC and therefore cannot validate weaker orderings.
use nazo_concurrency_kernel::AtomicCells;
use std::collections::HashSet;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug)]
enum Op {
    Read(usize),
    Scan([usize; 2]),
    Put(usize, u32),
    Transfer([usize; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    thread: usize,
    step: usize,
    start: u64,
    end: u64,
    result: [u32; 2],
}

fn plan(round: usize, thread: usize, step: usize) -> Op {
    let n = round * 17 + thread * 5 + step * 3;
    let key = n % 3;
    match n % 4 {
        0 => Op::Read(key),
        1 => Op::Scan([key, (key + 1) % 3]),
        2 => Op::Put(key, (n % 7) as u32),
        _ => Op::Transfer([key, (key + 1) % 3]),
    }
}

fn execute(cells: &AtomicCells<true>, op: Op) -> [u32; 2] {
    match op {
        Op::Read(key) => [cells.read(key), 0],
        Op::Scan(keys) => cells.snapshot(keys),
        Op::Put(key, value) => cells
            .transaction([key], |[old]| ([value], [old, 0]))
            .unwrap(),
        Op::Transfer(keys) => cells
            .transaction(keys, |old| {
                std::thread::yield_now();
                let next = if old[0] == 0 {
                    old
                } else {
                    [old[0] - 1, old[1] + 1]
                };
                (next, old)
            })
            .unwrap(),
    }
}

fn sequential(state: &mut [u32; 3], op: Op) -> [u32; 2] {
    match op {
        Op::Read(key) => [state[key], 0],
        Op::Scan([a, b]) => [state[a], state[b]],
        Op::Put(key, value) => [std::mem::replace(&mut state[key], value), 0],
        Op::Transfer([a, b]) => {
            let old = [state[a], state[b]];
            if state[a] != 0 {
                state[a] -= 1;
                state[b] += 1;
            }
            old
        }
    }
}

fn serializable(round: usize, events: &[Event]) -> bool {
    let prerequisites: Vec<_> = events
        .iter()
        .map(|event| {
            events
                .iter()
                .enumerate()
                .fold(0u64, |mask, (index, earlier)| {
                    mask | if earlier.end < event.start {
                        1 << index
                    } else {
                        0
                    }
                })
        })
        .collect();
    fn search(
        round: usize,
        events: &[Event],
        prerequisites: &[u64],
        done: u64,
        state: [u32; 3],
        seen: &mut HashSet<(u64, [u32; 3])>,
    ) -> bool {
        if done == (1 << events.len()) - 1 {
            return true;
        }
        if !seen.insert((done, state)) {
            return false;
        }
        for (index, event) in events.iter().enumerate() {
            let bit = 1 << index;
            if done & bit == 0 && prerequisites[index] & !done == 0 {
                let mut next = state;
                if sequential(&mut next, plan(round, event.thread, event.step)) == event.result
                    && search(round, events, prerequisites, done | bit, next, seen)
                {
                    return true;
                }
            }
        }
        false
    }
    search(
        round,
        events,
        &prerequisites,
        0,
        [3; 3],
        &mut HashSet::new(),
    )
}

#[test]
fn mixed_overlapping_sc_histories_have_legal_real_time_order() {
    for round in 0..200 {
        let cells = AtomicCells::<true>::new([3; 3]);
        let clock = AtomicU64::new(0);
        let start = Barrier::new(3);
        let events = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..3)
                .map(|thread| {
                    let cells = &cells;
                    let clock = &clock;
                    let start = &start;
                    scope.spawn(move || {
                        start.wait();
                        (0..3)
                            .map(|step| {
                                let begin = clock.fetch_add(1, Ordering::SeqCst);
                                let result = execute(cells, plan(round, thread, step));
                                Event {
                                    thread,
                                    step,
                                    start: begin,
                                    end: clock.fetch_add(1, Ordering::SeqCst),
                                    result,
                                }
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|task| task.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert!(serializable(round, &events), "round {round}: {events:?}");
    }
}

#[test]
fn checker_rejects_a_stale_completed_write() {
    // round 2, thread 0, step 0 is Put(key 1, value 6).
    let events = [
        Event {
            thread: 0,
            step: 0,
            start: 0,
            end: 1,
            result: [3, 0],
        },
        // round 2, thread 1, step 3: Read(key 0), not the needed key.
        // Find a read of key 1 rather than binding this control to plan arithmetic.
    ];
    let (thread, step) = (0..20)
        .flat_map(|t| (0..20).map(move |s| (t, s)))
        .find(|&(t, s)| matches!(plan(2, t, s), Op::Read(1)))
        .unwrap();
    let mut broken = events.to_vec();
    broken.push(Event {
        thread,
        step,
        start: 2,
        end: 3,
        result: [3, 0],
    });
    assert!(!serializable(2, &broken));
}
