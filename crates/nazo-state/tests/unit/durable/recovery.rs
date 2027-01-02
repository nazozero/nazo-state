use super::*;

#[test]
fn failed_full_delta_does_not_advance_rebuild_history() {
    let mut table = ByteStore::new(2);
    let mut recovery = Recovery::new(&mut table, None, SystemTime::now(), Instant::now());
    let mut row = Pending {
        final_stamp: None,
        value_len: NonZeroUsize::new(9),
        history: History::Present(5, None),
        materialized: false,
        verify_vector: false,
        replay_from: 7,
    };
    let delta = Operation::SetDelta {
        key: b"k".as_slice(),
        prior: None,
        len: 0,
        edits: vec![(b"member".as_slice(), Some(0))],
        expires_at: None,
        no_evict: false,
    };
    let error = rebuild(
        delta,
        &mut row,
        recovery.table,
        (recovery.wall, recovery.mono),
        &mut recovery.snapshot,
        11,
        false,
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "set delta length mismatch");
    assert!(row.history == History::Present(5, None));
    assert!(!row.materialized);
    assert_eq!(row.replay_from, 7);
}
