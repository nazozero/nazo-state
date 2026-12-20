use super::{Node, State, owns};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

fn node(id: u8, epoch: u64) -> Node {
    Node {
        id: format!("{id:040x}"),
        shard_id: format!("{id:040x}"),
        address: ([127, 0, 0, 1], 6379 + u16::from(id)).into(),
        bus: 16379 + u16::from(id),
        epoch,
        offset: 0,
        slots: vec![0; 2048],
        last: Instant::now(),
        master: None,
        failed: false,
    }
}

fn state() -> State {
    let peer = node(2, 8);
    let other = node(3, 2);
    State {
        own: node(1, 1),
        internal_secret: [0; 40],
        nodes: [(peer.id.clone(), peer), (other.id.clone(), other)].into(),
        seeds: BTreeSet::new(),
        released_task: None,
        forgotten: BTreeMap::new(),
        importing: BTreeMap::new(),
        migrating: BTreeMap::new(),
        owners: vec![None; 16384],
        unclaimed: BTreeSet::new(),
        epoch: 8,
        voted_epoch: 0,
        election: None,
        manual: None,
        paused_until: None,
        paused_offset: None,
        reports: BTreeMap::new(),
        sent: 0,
        received: 0,
        fenced: false,
    }
}

fn claim(node: &mut Node, slot: u16) {
    node.slots[usize::from(slot) / 8] |= 1 << (slot % 8);
}

#[test]
fn closing_import_bumps_only_the_local_epoch_when_needed() {
    let mut state = state();
    let own = state.own.id.clone();
    let peer = node(2, 8).id;
    state.assign_slot(100, &peer);
    state.assign_slot(101, &own);
    assert_eq!(
        (state.epoch, state.own.epoch, state.nodes[&peer].epoch),
        (8, 1, 8)
    );

    // Assigning a foreign owner must preserve the local import marker and
    // must not create an epoch on behalf of the remote primary.
    state.importing.insert(100, peer.clone());
    state.assign_slot(100, &peer);
    assert_eq!(state.importing.get(&100), Some(&peer));
    assert_eq!(state.nodes[&peer].epoch, 8);
    state.assign_slot(100, &own);
    assert_eq!((state.epoch, state.own.epoch), (9, 9));
    assert!(!state.importing.contains_key(&100));

    state.importing.insert(102, peer.clone());
    state.assign_slot(102, &own);
    assert_eq!((state.epoch, state.own.epoch), (9, 9));
    state.epoch = 12; // A later election can exceed all node config epochs.
    state.importing.insert(103, peer);
    state.assign_slot(103, &own);
    assert_eq!((state.epoch, state.own.epoch), (13, 13));
}

#[test]
fn withdrawing_owner_remains_routable_until_another_claims_the_slot() {
    let mut state = state();
    let peer = node(2, 8).id;
    let other = node(3, 2).id;
    state.assign_slot(100, &peer);
    state.assign_slot(101, &peer);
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
    claim(&mut arrival, 100);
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
    let peer = node(2, 8).id;
    state.assign_slot(100, &peer);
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
    let peer = node(2, 8).id;
    let other = node(3, 2).id;
    state.assign_slot(100, &peer);
    let mut arrival = state.nodes[&other].clone();
    arrival.epoch = 8;
    claim(&mut arrival, 100);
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
