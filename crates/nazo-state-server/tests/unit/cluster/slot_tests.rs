use super::{Node, State, owns};
use crate::cluster::support::{self, claim, id, node_with_bus};

fn state() -> State {
    let peer = Node {
        epoch: 8,
        ..node_with_bus(2, [])
    };
    let other = Node {
        epoch: 2,
        ..node_with_bus(3, [])
    };
    support::state(node_with_bus(1, []), [peer, other], 8)
}

#[test]
fn closing_import_bumps_only_the_local_epoch_when_needed() {
    let mut state = state();
    let own = state.own.id.clone();
    let peer = id(2);
    state.assign_slot(100, peer.as_str().into());
    state.assign_slot(101, own.as_str().into());
    assert_eq!(
        (state.epoch, state.own.epoch, state.nodes[&peer].epoch),
        (8, 1, 8)
    );

    // Assigning a foreign owner must preserve the local import marker and
    // must not create an epoch on behalf of the remote primary.
    state.importing.insert(100, peer.clone());
    state.assign_slot(100, peer.as_str().into());
    assert_eq!(state.importing.get(&100), Some(&peer));
    assert_eq!(state.nodes[&peer].epoch, 8);
    state.assign_slot(100, own.as_str().into());
    assert_eq!((state.epoch, state.own.epoch), (9, 9));
    assert!(!state.importing.contains_key(&100));

    state.importing.insert(102, peer.clone());
    state.assign_slot(102, own.as_str().into());
    assert_eq!((state.epoch, state.own.epoch), (9, 9));
    state.epoch = 12; // A later election can exceed all node config epochs.
    state.importing.insert(103, peer);
    state.assign_slot(103, own.as_str().into());
    assert_eq!((state.epoch, state.own.epoch), (13, 13));
}

#[test]
fn withdrawing_owner_remains_routable_until_another_claims_the_slot() {
    let mut state = state();
    let peer = id(2);
    let other = id(3);
    state.assign_slot(100, peer.as_str().into());
    state.assign_slot(101, peer.as_str().into());
    let mut withdrawal = state.nodes[&peer].clone();
    withdrawal.slots[100 / 8] &= !(1 << (100 % 8));
    assert!(!state.observe(withdrawal));
    state.refresh();
    assert_eq!(state.covered(), 2);
    assert_eq!(state.owner(100).unwrap().id, peer);
    assert!(state.unclaimed.contains(&100));

    // The old owner stopped claiming this slot, so a lower-epoch destination
    // can finish the transfer without leaving a hole in the slot map.
    let mut arrival = state.nodes[&other].clone();
    claim(&mut arrival.slots, 100);
    assert!(state.observe(arrival));
    state.refresh();
    assert_eq!(state.covered(), 2);
    assert_eq!(state.owner(100).unwrap().id, other);
    assert_eq!(state.owner(101).unwrap().id, peer);
    assert!(!owns(&state.nodes[&peer], 100));
    assert!(!state.unclaimed.contains(&100));
}

#[test]
fn repeated_owner_claim_clears_uncertainty_and_stale_epoch_is_ignored() {
    let mut state = state();
    let peer = id(2);
    state.assign_slot(100, peer.as_str().into());
    let mut withdrawal = state.nodes[&peer].clone();
    withdrawal.slots.fill(0);
    withdrawal.epoch = 7;
    assert!(!state.observe(withdrawal.clone()));
    assert!(!state.unclaimed.contains(&100));
    withdrawal.epoch = 8;
    assert!(!state.observe(withdrawal));
    assert!(state.unclaimed.contains(&100));
    let reaffirm = state.nodes[&peer].clone();
    assert!(!state.observe(reaffirm));
    assert!(!state.unclaimed.contains(&100));
    assert_eq!(state.owner(100).unwrap().id, peer);
}

#[test]
fn claims_require_newer_epochs_and_do_not_close_a_local_import() {
    let mut state = state();
    let peer = id(2);
    let other = id(3);
    state.assign_slot(100, peer.as_str().into());
    let mut arrival = state.nodes[&other].clone();
    arrival.epoch = 8;
    claim(&mut arrival.slots, 100);
    assert!(state.observe(arrival.clone()));
    state.refresh();
    assert_eq!(state.owner(100).unwrap().id, peer);
    assert!(!owns(&state.nodes[&other], 100));

    state.importing.insert(100, peer.clone());
    arrival.epoch = 9;
    assert!(state.observe(arrival.clone()));
    state.refresh();
    assert_eq!(state.owner(100).unwrap().id, peer);
    assert_eq!(state.importing.get(&100), Some(&peer));
    state.importing.remove(&100);
    assert!(state.observe(arrival));
    state.refresh();
    assert_eq!(state.owner(100).unwrap().id, other);
}

#[test]
fn slot_primaries_exclude_replicas_and_nodes_that_gave_up_their_last_slot() {
    let mut state = state();
    let own = state.own.id.clone();
    let peer = id(2);
    let replica = state.nodes.get_mut(&id(3)).unwrap();
    replica.master = Some(peer.clone());
    claim(&mut replica.slots, 0);
    assert_eq!(state.slot_primaries().count(), 0);
    state.assign_slot(0, own.as_str().into());
    state.assign_slot(16383, peer.as_str().into());
    claim(&mut state.nodes.get_mut(&id(3)).unwrap().slots, 16383);
    let ids = |state: &State| {
        state
            .slot_primaries()
            .map(|node| node.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&state), [own, peer.clone()]);
    assert_eq!(state.quorum(), 2);
    state.assign_slot(0, peer.as_str().into());
    assert_eq!(ids(&state), [peer]);
    assert_eq!(state.quorum(), 1);
}

#[test]
fn slot_masks_validate_inclusive_ranges_and_preserve_overlap() {
    let slots = super::slot_mask(&[(0, 1), (1, 2), (16383, 16383)]).unwrap();
    let selected = slots
        .iter()
        .enumerate()
        .filter_map(|(slot, &selected)| selected.then_some(slot))
        .collect::<Vec<_>>();
    assert_eq!(selected, [0, 1, 2, 16383]);
    assert!(super::slot_mask(&[(2, 1)]).is_none());
    assert!(super::slot_mask(&[(0, 16384)]).is_none());
}
