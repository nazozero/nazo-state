use super::{Cluster, Node, State};
use crate::session::Waiters;
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) fn id(number: u8) -> String {
    format!("{number:040x}")
}

pub(super) fn claim(slots: &mut [u8], slot: u16) {
    slots[usize::from(slot) / 8] |= 1 << (slot % 8);
}

pub(super) fn bitmap(slots: impl IntoIterator<Item = u16>) -> Vec<u8> {
    let mut result = vec![0; 2048];
    for slot in slots {
        claim(&mut result, slot);
    }
    result
}

pub(super) fn node_with_bus(number: u8, slots: impl IntoIterator<Item = u16>) -> Node {
    Node {
        id: id(number),
        shard_id: id(number),
        address: ([127, 0, 0, 1], 6379 + u16::from(number)).into(),
        bus: 16379 + u16::from(number),
        epoch: 1,
        offset: 0,
        slots: bitmap(slots),
        last: Instant::now(),
        master: None,
        failed: false,
    }
}

// No bus worker runs in these tests. Broadcasts must not reach another endpoint.
pub(super) fn node(number: u8, slots: impl IntoIterator<Item = u16>) -> Node {
    Node {
        bus: 0,
        ..node_with_bus(number, slots)
    }
}

pub(super) fn state(own: Node, peers: impl IntoIterator<Item = Node>, epoch: u64) -> State {
    State {
        own,
        internal_secret: [0; 40],
        nodes: peers
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect(),
        seeds: Default::default(),
        released_task: None,
        forgotten: Default::default(),
        importing: Default::default(),
        migrating: Default::default(),
        owners: vec![None; super::SLOT_COUNT],
        unclaimed: Default::default(),
        epoch,
        voted_epoch: 0,
        election: None,
        manual: None,
        paused_until: None,
        paused_offset: None,
        reports: Default::default(),
        sent: 0,
        received: 0,
        fenced: false,
    }
}

pub(super) fn view(directory: &Path, name: &str, state: State, shared: &Waiters) -> Cluster {
    Cluster {
        links: Default::default(),
        migration: Default::default(),
        state: Mutex::new(state),
        file: directory.join(format!("{name}.conf")),
        timeout: Duration::from_secs(3600),
        broker: shared.channels.clone(),
        shards: shared.shards.clone(),
        _lock: std::fs::File::create(directory.join(format!("{name}.lock"))).unwrap(),
        primary: shared.primary.clone(),
        follower: shared.follower.clone(),
    }
}

pub(super) fn words(arguments: &[&[u8]]) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for argument in arguments {
        let start = bytes.len();
        bytes.extend_from_slice(argument);
        spans.push((start, bytes.len()));
    }
    (bytes, spans)
}
