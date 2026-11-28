//! Representation-independent deadline semantics. No test reads index internals.
use deadline_lab::{Index, Kind, NEVER};

#[derive(Clone, Copy, Debug)]
enum Op {
    Set(usize, u64),
    Collect(u64),
}

fn check_trace(initial: &[u64], trace: &[Op]) {
    for (kind_number, kind) in Kind::ALL.into_iter().enumerate() {
        let mut index = Index::<true>::new(kind, initial);
        let mut reference = initial.to_vec();
        for (slot, &deadline) in reference.iter().enumerate() {
            assert_eq!(index.deadline(slot), deadline, "initial slot {slot}");
        }
        for (step, &op) in trace.iter().enumerate() {
            match op {
                Op::Set(slot, deadline) => {
                    reference[slot] = deadline;
                    index.set(slot, deadline);
                }
                Op::Collect(now) => {
                    assert!(now < NEVER);
                    let expected: Vec<_> = reference
                        .iter_mut()
                        .enumerate()
                        .filter_map(|(slot, deadline)| {
                            if *deadline != NEVER && *deadline <= now {
                                *deadline = NEVER;
                                Some(slot)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let mut actual = Vec::new();
                    index.collect(now, &mut actual);
                    actual.sort_unstable();
                    // Exact equality also rejects duplicate removals and invalid slot IDs.
                    assert_eq!(
                        actual, expected,
                        "kind {kind_number}, step {step}, operation {op:?}, trace {trace:?}"
                    );
                }
            }
            for (slot, &expected) in reference.iter().enumerate() {
                assert_eq!(
                    index.deadline(slot),
                    expected,
                    "kind {kind_number}, step {step}, operation {op:?}, slot {slot}"
                );
            }
        }
    }
}

#[test]
fn deadlines_are_exclusive_and_never_is_inactive() {
    check_trace(
        &[0, 1, 4, NEVER - 1, NEVER],
        &[
            Op::Collect(0),
            Op::Collect(0),
            Op::Collect(1),
            Op::Collect(3),
            Op::Collect(4),
            Op::Collect(NEVER - 2),
            Op::Collect(NEVER - 1),
            Op::Collect(NEVER - 1),
        ],
    );
}

#[test]
fn old_deadlines_never_remove_extensions_or_reused_slots() {
    check_trace(
        &[2, 3, 5, NEVER],
        &[
            Op::Set(0, 9),
            Op::Set(1, NEVER),
            Op::Set(2, 8),
            Op::Collect(2),
            Op::Collect(3),
            Op::Set(1, 4),
            Op::Collect(4),
            Op::Set(0, 10),
            Op::Collect(5),
            Op::Collect(8),
            Op::Set(0, 7),
            Op::Collect(8),
            Op::Set(0, 12),
            Op::Set(2, 11),
            Op::Collect(9),
            Op::Collect(10),
            Op::Collect(11),
            Op::Collect(12),
        ],
    );
}

#[test]
fn empty_and_non_power_of_two_capacities() {
    for size in [0, 1, 2, 3, 5, 7, 15, 16, 17, 31, 33, 65, 129] {
        let initial: Vec<_> = (0..size)
            .map(|slot| if slot % 3 == 0 { NEVER } else { slot as u64 })
            .collect();
        let mut trace = vec![Op::Collect(0)];
        for slot in 0..size {
            trace.push(Op::Set(slot, (size - slot) as u64));
        }
        for now in 0..=size as u64 {
            trace.push(Op::Collect(now));
        }
        trace.push(Op::Collect(NEVER - 1));
        check_trace(&initial, &trace);
    }
}

#[test]
fn repeated_extensions_coalesce_without_losing_expiry() {
    let size = 37;
    let initial: Vec<_> = (0..size).map(|slot| 1 + slot as u64).collect();
    let mut trace = Vec::new();
    for round in 0..128 {
        for slot in 0..size {
            trace.push(Op::Set(slot, 1000 + round * size as u64 + slot as u64));
        }
    }
    // All original certificates are due, but every current record remains live.
    trace.push(Op::Collect(size as u64));
    for slot in 0..size {
        trace.push(Op::Set(slot, NEVER));
        trace.push(Op::Set(slot, 100 + slot as u64));
    }
    for now in 99..=100 + size as u64 {
        trace.push(Op::Collect(now));
    }
    trace.push(Op::Collect(NEVER - 1));
    check_trace(&initial, &trace);
}

#[test]
fn coverage_requires_slot_identity_after_deletion() {
    let mut initial = vec![NEVER; 64];
    initial[0] = 5;
    initial[1] = 5;
    check_trace(
        &initial,
        &[
            Op::Set(0, 100),
            Op::Set(0, NEVER),
            // One assigned slot and one active slot are different identities.
            // Counting bits instead of checking set inclusion would miss slot 1.
            Op::Collect(5),
            Op::Set(0, 9),
            Op::Collect(8),
            Op::Collect(9),
        ],
    );
}

#[test]
fn duplicate_assignments_and_reinsertions_contribute_to_coverage() {
    let initial = vec![100; 64];
    let mut trace = Vec::new();
    for slot in 0..64 {
        trace.push(Op::Set(slot, 200));
    }
    trace.extend([
        Op::Set(0, 300),
        Op::Set(0, 1),
        Op::Set(1, 300),
        Op::Set(1, NEVER),
        Op::Set(1, 2),
    ]);
    for slot in 2..64 {
        trace.push(Op::Set(slot, 300));
    }
    // Every slot was assigned, but slots 0 and 1 were subsequently shortened.
    // Recording only each slot's first assignment would incorrectly hide both.
    trace.extend([
        Op::Collect(0),
        Op::Collect(1),
        Op::Collect(2),
        Op::Collect(299),
        Op::Collect(300),
    ]);
    check_trace(&initial, &trace);
}

#[test]
fn deleted_and_overwritten_epoch_minima_are_not_current_expirations() {
    let initial = vec![50; 64];
    let mut trace = vec![
        Op::Set(0, 1),
        Op::Set(0, NEVER),
        Op::Set(1, 2),
        Op::Set(1, 1000),
    ];
    for slot in 2..64 {
        trace.push(Op::Set(slot, 1000));
    }
    trace.extend([
        Op::Collect(1),
        Op::Collect(2),
        Op::Set(0, 7),
        Op::Collect(6),
        Op::Collect(7),
        Op::Collect(999),
        Op::Collect(1000),
    ]);
    check_trace(&initial, &trace);
}

#[test]
fn empty_group_reuse_and_partial_group_padding_preserve_deadlines() {
    for size in [63, 64, 65, 127, 128, 129] {
        let initial = vec![2; size];
        let mut trace = Vec::new();
        for slot in 0..size {
            trace.push(Op::Set(slot, 100 + slot as u64));
        }
        for slot in (0..size).rev() {
            trace.push(Op::Set(slot, NEVER));
        }
        trace.extend([
            Op::Set(size - 1, 0),
            Op::Collect(0),
            Op::Set(size - 1, NEVER),
            Op::Set(0, 2),
            Op::Set(size - 1, 2),
            Op::Collect(1),
            Op::Collect(2),
            Op::Collect(NEVER - 1),
        ]);
        check_trace(&initial, &trace);
    }
}

#[test]
fn cancellation_never_hides_remaining_due_slots() {
    let initial = [0, 10, 1, 20, 11, 4, 2, 21, 22, 12, 13, 5, 6, 7, 3];
    // This deadline arrangement exercises upward repair when a compact index
    // moves a final entry into a cancelled slot. Without correct repair, slot
    // 14 can become hidden behind a later deadline at Collect(3).
    check_trace(
        &initial,
        &[
            Op::Set(7, NEVER),
            Op::Collect(3),
            Op::Set(14, 50),
            Op::Set(7, 2),
            Op::Collect(3),
            Op::Set(1, 0),
            Op::Collect(3),
            Op::Collect(NEVER - 1),
        ],
    );
    // Cancelling a different slot instead requires downward repair. Reusing
    // both a cancelled identity and an identity moved by compaction also
    // detects stale inverse positions without inspecting representation.
    check_trace(
        &initial,
        &[
            Op::Set(2, NEVER),
            Op::Collect(2),
            Op::Set(14, NEVER),
            Op::Set(2, 3),
            Op::Collect(3),
            Op::Collect(NEVER - 1),
        ],
    );
}

#[test]
fn empty_to_full_activation_cancellation_and_drain_retain_metadata_capacity() {
    const SIZE: usize = 129;
    for kind in Kind::ALL {
        let mut index = Index::<true>::new(kind, &[NEVER; SIZE]);
        let initial_metadata = index.metadata_bytes();
        for slot in (0..SIZE).rev() {
            index.set(slot, (slot % 11) as u64);
        }
        let full_metadata = index.metadata_bytes();
        assert!(full_metadata >= initial_metadata, "kind {kind:?}");
        if kind == Kind::ActiveHeap {
            assert!(full_metadata > initial_metadata);
        }
        for slot in (1..SIZE).step_by(2) {
            index.set(slot, NEVER);
        }
        let mut output = Vec::new();
        index.collect(NEVER - 1, &mut output);
        output.sort_unstable();
        assert_eq!(output, (0..SIZE).step_by(2).collect::<Vec<_>>());
        assert_eq!(index.metadata_bytes(), full_metadata, "kind {kind:?}");
        for slot in 0..SIZE {
            assert_eq!(index.deadline(slot), NEVER, "kind {kind:?}, slot {slot}");
            index.set(slot, NEVER - 1);
        }
        output.clear();
        index.collect(NEVER - 2, &mut output);
        assert!(output.is_empty(), "kind {kind:?}");
        index.collect(NEVER - 1, &mut output);
        output.sort_unstable();
        assert_eq!(output, (0..SIZE).collect::<Vec<_>>());
        assert_eq!(index.metadata_bytes(), full_metadata, "kind {kind:?}");
        output.clear();
        index.collect(NEVER - 1, &mut output);
        assert!(output.is_empty(), "kind {kind:?}");
    }
}

fn enumerate_tiny(initial: &[u64], prefix: &mut Vec<Op>, remaining: usize, last_collection: u64) {
    if remaining == 0 {
        check_trace(initial, prefix);
        return;
    }
    for slot in 0..initial.len() {
        for deadline in [0, 1, 2, NEVER] {
            prefix.push(Op::Set(slot, deadline));
            enumerate_tiny(initial, prefix, remaining - 1, last_collection);
            prefix.pop();
        }
    }
    for now in last_collection..=2 {
        prefix.push(Op::Collect(now));
        enumerate_tiny(initial, prefix, remaining - 1, now);
        prefix.pop();
    }
}

#[test]
fn exhaustive_tiny_sequences_match_the_reference() {
    // All length-four traces over this finite operation alphabet, with
    // nondecreasing collection times. Prefix states are checked during replay.
    for initial in [vec![], vec![NEVER], vec![NEVER, NEVER], vec![0, 1]] {
        enumerate_tiny(&initial, &mut Vec::new(), 4, 0);
    }
    enumerate_tiny(&[2, NEVER, 0], &mut Vec::new(), 3, 0);
}

fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[test]
fn randomized_shortening_extension_deletion_and_reuse() {
    for size in [0, 1, 3, 7, 16, 31, 65, 257] {
        for seed in [1, 0x1234_5678_9abc_def0, 0xd00d_beef_1234_5678] {
            let mut rng = seed;
            let initial = vec![NEVER; size];
            let mut generated = initial.clone();
            let mut trace = Vec::new();
            let mut now = 0u64;
            for _ in 0..2048 {
                if size == 0 || random(&mut rng).is_multiple_of(4) {
                    now += random(&mut rng) % 5;
                    trace.push(Op::Collect(now));
                    for deadline in &mut generated {
                        if *deadline != NEVER && *deadline <= now {
                            *deadline = NEVER;
                        }
                    }
                } else {
                    let slot = (random(&mut rng) % size as u64) as usize;
                    let deadline = match random(&mut rng) % 8 {
                        0 => NEVER,
                        1 => 0,
                        2 => now.saturating_sub(random(&mut rng) % 8),
                        3 => now,
                        4 => now + 1,
                        5 => now + 2 + random(&mut rng) % 128,
                        6 => NEVER - 1,
                        _ => generated[slot],
                    };
                    generated[slot] = deadline;
                    trace.push(Op::Set(slot, deadline));
                }
            }
            trace.push(Op::Collect(NEVER - 1));
            trace.push(Op::Collect(NEVER - 1));
            check_trace(&initial, &trace);
        }
    }
}
