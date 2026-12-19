use super::*;

#[test]
fn reservation_covers_payload_and_spans_until_task_drop() {
    let args = Args::Borrowed(&[b"search", b"", b"x\0y"]);
    let charge = 9 + 3 * std::mem::size_of::<(usize, usize)>();
    let initial = MAX_PENDING_BYTES - charge;
    let pending = Arc::new(AtomicUsize::new(initial));
    let queued = QueuedArgs::capture(args, &pending).unwrap();
    assert_eq!(pending.load(Ordering::Acquire), MAX_PENDING_BYTES);
    assert!(QueuedArgs::capture(args, &pending).is_none());
    assert_eq!(pending.load(Ordering::Acquire), MAX_PENDING_BYTES);
    std::thread::spawn(move || {
        let parts = queued.args();
        assert_eq!(parts.at(0), b"search");
        assert_eq!(parts.at(1), b"");
        assert_eq!(parts.at(2), b"x\0y");
    })
    .join()
    .unwrap();
    assert_eq!(pending.load(Ordering::Acquire), initial);
}
