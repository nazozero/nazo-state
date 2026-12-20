//! Compare routing health with the pre-optimization rule on normalized slot maps.
use super::{Node, State, owns};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

const SLOTS: usize = 16384;
const TIMEOUT: Duration = Duration::from_millis(10);

// Keep both liveness classes far from the timeout during slow debug test runs.
// A future Instant has zero elapsed duration; this test does not model clocks.
fn live_times() -> (Instant, Instant) {
    let now = Instant::now();
    (
        now + Duration::from_secs(3600),
        now - Duration::from_secs(1),
    )
}

fn topology(count: usize, primary_mask: u8, interleaved: bool, missing: bool) -> State {
    let (fresh, _) = live_times();
    let primary_indices = (0..count)
        .filter(|index| primary_mask & (1 << index) != 0)
        .collect::<Vec<_>>();
    let parent = primary_indices.first().map_or_else(
        || format!("{:040x}", 99),
        |index| format!("{:040x}", index + 1),
    );
    let mut nodes = (0..count)
        .map(|index| Node {
            id: format!("{:040x}", index + 1),
            shard_id: format!("{:040x}", index + 1),
            address: ([127, 0, 0, 1], 6379 + index as u16).into(),
            bus: 16379 + index as u16,
            epoch: 1,
            offset: 0,
            slots: vec![0; SLOTS / 8],
            last: fresh,
            master: (primary_mask & (1 << index) == 0).then(|| parent.clone()),
            failed: false,
        })
        .collect::<Vec<_>>();
    if !primary_indices.is_empty() {
        for slot in 0..SLOTS {
            if missing && slot == SLOTS / 2 {
                continue;
            }
            let partition = if interleaved {
                slot % primary_indices.len()
            } else {
                slot * primary_indices.len() / SLOTS
            };
            claim(&mut nodes[primary_indices[partition]], slot as u16);
        }
        let inherited = nodes[primary_indices[0]].slots.clone();
        for node in nodes.iter_mut().filter(|node| node.master.is_some()) {
            node.slots.clone_from(&inherited);
        }
    }
    let own = nodes.remove(0);
    let mut state = State {
        own,
        internal_secret: [0; 40],
        nodes: nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        seeds: BTreeSet::new(),
        released_task: None,
        forgotten: BTreeMap::new(),
        importing: BTreeMap::new(),
        migrating: BTreeMap::new(),
        owners: vec![None; SLOTS],
        unclaimed: BTreeSet::new(),
        epoch: 1,
        voted_epoch: 0,
        election: None,
        manual: None,
        paused_until: None,
        paused_offset: None,
        reports: BTreeMap::new(),
        sent: 0,
        received: 0,
        fenced: false,
    };
    state.refresh();
    state
}

// Frozen from 3207c15: deliberately retain the slot-by-slot owner lookup and
// separate quorum calculation so the oracle does not use the optimized rule.
fn reference_health(state: &State) -> bool {
    !state.fenced
        && state.covered() == SLOTS
        && state
            .nodes()
            .filter(|node| {
                node.master.is_none()
                    && node.slots.iter().any(|byte| *byte != 0)
                    && (node.id == state.own.id || (!node.failed && node.last.elapsed() < TIMEOUT))
            })
            .count()
            >= state.quorum()
        && state
            .owners
            .iter()
            .flatten()
            .all(|id| id == &state.own.id || state.nodes.get(id).is_some_and(|node| !node.failed))
}

fn assert_normalized(state: &State) {
    assert_eq!(state.owners.len(), SLOTS);
    for (slot, owner) in state.owners.iter().enumerate() {
        assert_eq!(
            state.owner(slot as u16).map(|node| node.id.as_str()),
            owner.as_deref(),
            "slot owner must name an existing node"
        );
        if let Some(node) = state.owner(slot as u16) {
            assert!(node.master.is_none(), "a replica cannot own a slot");
        }
    }
    for node in state.nodes().filter(|node| node.master.is_none()) {
        for (slot, owner) in state.owners.iter().enumerate() {
            assert_eq!(
                owns(node, slot as u16),
                owner.as_deref() == Some(node.id.as_str()),
                "primary bitmap and owner map differ for {} at {slot}",
                node.id
            );
        }
    }
}

fn status(state: &mut State, failed: u8, fresh: u8, times: (Instant, Instant)) {
    for (index, node) in std::iter::once(&mut state.own)
        .chain(state.nodes.values_mut())
        .enumerate()
    {
        node.failed = failed & (1 << index) != 0;
        node.last = if fresh & (1 << index) != 0 {
            times.0
        } else {
            times.1
        };
    }
}

fn claim(node: &mut Node, slot: u16) {
    node.slots[usize::from(slot) / 8] |= 1 << (slot % 8);
}

fn stage(state: &mut State, label: &str) {
    // Production slot/role changes normalize while holding cluster control,
    // including private transaction state before defer_save returns.
    state.refresh();
    assert_normalized(state);
    assert_eq!(state.healthy(TIMEOUT), reference_health(state), "{label}");
}

#[test]
fn health_matches_reference_across_roles_failures_and_liveness() {
    let times = live_times();
    for primary in 0..8 {
        for interleaved in [false, true] {
            for missing in [false, true] {
                let mut state = topology(3, primary, interleaved, missing);
                assert_normalized(&state);
                for failed in 0..8 {
                    for fresh in 0..8 {
                        status(&mut state, failed, fresh, times);
                        for fenced in [false, true] {
                            state.fenced = fenced;
                            assert_eq!(
                                state.healthy(TIMEOUT),
                                reference_health(&state),
                                "primary={primary:03b} failed={failed:03b} fresh={fresh:03b} interleaved={interleaved} missing={missing} fenced={fenced}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn health_matches_reference_with_five_primaries() {
    let times = live_times();
    for interleaved in [false, true] {
        let mut state = topology(5, 0b11111, interleaved, false);
        assert_normalized(&state);
        for failed in 0..32 {
            for fresh in 0..32 {
                status(&mut state, failed, fresh, times);
                assert_eq!(
                    state.healthy(TIMEOUT),
                    reference_health(&state),
                    "failed={failed:05b} fresh={fresh:05b} interleaved={interleaved}"
                );
            }
        }
    }
}

#[test]
fn health_ignores_replica_slot_copies_and_slotless_failed_primaries() {
    let mut state = topology(4, 0b0001, false, false);
    let (_, stale) = live_times();
    state.own.failed = true;
    state.own.last = stale;
    for node in state.nodes.values_mut() {
        node.failed = true;
        node.last = stale;
    }
    let empty = state.nodes.values_mut().next().unwrap();
    empty.master = None;
    empty.slots.fill(0);
    stage(&mut state, "slotless primary and replica copies");
    assert!(state.healthy(TIMEOUT));
}

#[test]
fn health_matches_reference_during_slot_and_role_transitions() {
    let mut state = topology(4, 0b0111, false, false);
    let peer = format!("{:040x}", 2);
    let other = format!("{:040x}", 3);
    let target = 100_u16;
    state.nodes.get_mut(&peer).unwrap().epoch = 8;
    state.nodes.get_mut(&other).unwrap().epoch = 2;
    state.epoch = 8;
    stage(&mut state, "initial");
    assert!(state.healthy(TIMEOUT));

    state.assign_slot(target, &peer);
    stage(&mut state, "explicit assignment");
    let mut withdrawal = state.nodes[&peer].clone();
    withdrawal.slots[usize::from(target) / 8] &= !(1 << (target % 8));
    state.observe(withdrawal);
    assert!(state.unclaimed.contains(&target));
    stage(&mut state, "withdrawal retains the old owner");
    assert_eq!(state.owner(target).unwrap().id, peer);
    assert!(state.healthy(TIMEOUT));

    let mut arrival = state.nodes[&other].clone();
    claim(&mut arrival, target);
    state.observe(arrival);
    stage(&mut state, "lower epoch takes an unclaimed slot");
    assert_eq!(state.owner(target).unwrap().id, other);
    assert!(!state.unclaimed.contains(&target));

    let mut withdrawal = state.nodes[&other].clone();
    withdrawal.slots[usize::from(target) / 8] &= !(1 << (target % 8));
    state.observe(withdrawal);
    stage(&mut state, "second withdrawal");
    state.observe(state.nodes[&other].clone());
    stage(&mut state, "owner reaffirms its claim");
    assert!(!state.unclaimed.contains(&target));

    state.importing.insert(target, other.clone());
    let mut arrival = state.nodes[&peer].clone();
    arrival.epoch = 9;
    claim(&mut arrival, target);
    state.observe(arrival.clone());
    stage(&mut state, "import shields the published owner");
    assert_eq!(state.owner(target).unwrap().id, other);
    state.importing.remove(&target);
    state.observe(arrival);
    stage(&mut state, "newer epoch replaces the owner");
    assert_eq!(state.owner(target).unwrap().id, peer);

    let mut arrival = state.nodes[&other].clone();
    arrival.epoch = 9;
    claim(&mut arrival, target);
    state.observe(arrival.clone());
    stage(&mut state, "equal epoch cannot steal a claimed slot");
    assert_eq!(state.owner(target).unwrap().id, peer);
    arrival.epoch = 10;
    state.observe(arrival);
    stage(&mut state, "later epoch takes the slot");
    assert_eq!(state.owner(target).unwrap().id, other);
    let mut stale = state.nodes[&peer].clone();
    stale.epoch = 8;
    claim(&mut stale, target);
    state.observe(stale);
    stage(&mut state, "stale peer epoch is ignored");
    assert_eq!(state.owner(target).unwrap().id, other);

    let primary_image = state.nodes[&other].clone();
    let mut replica = primary_image.clone();
    replica.master = Some(peer.clone());
    replica.slots = state.nodes[&peer].slots.clone();
    state.observe(replica);
    stage(&mut state, "former primary becomes a replica");
    assert!(!state.healthy(TIMEOUT));
    let mut promoted = primary_image;
    promoted.epoch = 11;
    state.observe(promoted);
    stage(&mut state, "replica resumes primary ownership");
    assert!(state.healthy(TIMEOUT));

    let (_, stale) = live_times();
    state.nodes.get_mut(&peer).unwrap().last = stale;
    stage(&mut state, "one stale primary retains the majority");
    assert!(state.healthy(TIMEOUT));
    state.nodes.get_mut(&other).unwrap().last = stale;
    stage(&mut state, "two stale primaries lose the majority");
    assert!(!state.healthy(TIMEOUT));
}
