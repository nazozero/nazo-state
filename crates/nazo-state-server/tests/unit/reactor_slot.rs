use super::PeerSlot;

#[test]
fn failed_connection_releases_slot_for_next_accept() {
    let (mut free, mut peers, mut queued, mut pending) =
        (vec![], vec![None, None], vec![false; 2], vec![0; 2]);
    let slot = PeerSlot::reserve(&mut free, &mut peers, &mut queued, &mut pending);
    let failed = slot.index;
    drop(slot);
    let next = PeerSlot::reserve(&mut free, &mut peers, &mut queued, &mut pending);
    assert_eq!(next.index, failed);
    next.install(1);
    assert_eq!(peers[failed], Some(1));
    assert!(free.is_empty());
}
