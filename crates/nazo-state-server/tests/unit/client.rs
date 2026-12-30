use super::*;

#[test]
fn client_verb_reuse_tracks_only_the_same_registered_command() {
    let record = Record::new(42);
    for (raw, expected) in [
        ("GET", "get"),
        ("gEt", "get"),
        ("GETDEL", "getdel"),
        ("GET", "get"),
        ("GET\0", "get"),
        ("EXPIREAT", "expireat"),
        ("expireat", "expireat"),
        ("CONFIG GET", "config|get"),
        ("CONFIG SET", "config|set"),
        ("MGET", "mget"),
    ] {
        let split = raw.find(' ').unwrap_or(raw.len());
        let spans = [(0, split), (split + 1, raw.len())];
        let args = Args::from_spans(
            raw.as_bytes(),
            &spans[..if split == raw.len() { 1 } else { 2 }],
        );
        record.note_command(args);
        assert!(
            record.description().contains(&format!(" cmd={expected} ")),
            "{raw:?}"
        );
    }
}

#[test]
fn batch_wal_completion_isolates_reused_slot_and_propagates_faults() {
    use crate::session::{Delivery, Waiters};
    use nazo_state::pubsub::PubSub;

    let broker = PubSub::default();
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&broker, &waiters);
    let wake = delivery.notifier().unwrap();

    // Old connection occupies slot 2, new connection reuses slot 2 before old batch callback runs.
    let old_peer = Arc::new(Record::new(10));
    let new_peer = Arc::new(Record::new(11));
    let sibling = Arc::new(Record::new(12));
    let armed_peer = Arc::new(Record::new(13));
    old_peer.bind_notification(&wake, 2);
    new_peer.bind_notification(&wake, 2);
    sibling.bind_notification(&wake, 3);
    armed_peer.bind_notification(&wake, 4);

    // Simulate armed optimistic send on peer 4; only non-armed or failed peers should wake.
    armed_peer.wal.store(WAL_ARMED, Ordering::Release);

    let mut pending_peers = vec![
        (old_peer.clone(), 2),
        (sibling.clone(), 3),
        (armed_peer.clone(), 4),
    ];
    let mut n = 0;
    for i in 0..pending_peers.len() {
        if pending_peers[i].0.finish_wal_batch(Ok(())) {
            pending_peers.swap(n, i);
            n += 1;
        }
    }
    assert_eq!(n, 2);
    wake.ready_iter(pending_peers[..n].iter().map(|&(_, slot)| slot));
    drop(pending_peers);

    // Old peer and sibling transitioned to Ok(1); reused slot's new peer stays untouched (0).
    assert_eq!(old_peer.wal.load(Ordering::Acquire), 1);
    assert_eq!(sibling.wal.load(Ordering::Acquire), 1);
    assert_eq!(armed_peer.wal.load(Ordering::Acquire), 1);
    assert_eq!(new_peer.wal.load(Ordering::Acquire), 0);

    let mut ready: Vec<usize> = delivery.take_ready().unwrap().into_iter().collect();
    ready.sort_unstable();
    assert_eq!(ready, vec![2, 3]);

    // Verify error mapping on batch completion: WouldBlock -> CHECKPOINT_BUSY, Other -> WAL_FAILED.
    assert!(new_peer.finish_wal_batch(Err(std::io::ErrorKind::WouldBlock)));
    assert_eq!(new_peer.wal.load(Ordering::Acquire), CHECKPOINT_BUSY);
    assert!(new_peer.finish_wal_batch(Err(std::io::ErrorKind::Other)));
    assert_eq!(new_peer.wal.load(Ordering::Acquire), WAL_FAILED);
}
