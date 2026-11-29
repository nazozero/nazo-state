use native_lifetime_research::Domain;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[derive(Debug)]
struct Native {
    id: usize,
    bytes: Box<[u8]>,
    drops: Arc<[AtomicUsize; 2]>,
}

impl Native {
    fn new(id: usize, drops: &Arc<[AtomicUsize; 2]>) -> Self {
        Self {
            id,
            bytes: vec![id as u8 + 17; 1025].into_boxed_slice(),
            drops: Arc::clone(drops),
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, SeqCst);
    }
}

#[test]
fn inherited_root_blocks_an_orphan_owner_until_projection_to_another_entry() {
    let drops = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
    let a = Native::new(0, &drops);
    let original_buffer = a.bytes.as_ptr();
    // r0 owns a. Neither K nor V needs to be cloned by the protocol.
    let domain = Domain::new(vec![(0, a)], 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();

    // r1 inherits a and owns b. The paused Root is deliberately NOT a's
    // birth View, so retaining it does not keep a's Owner out of the pool.
    writer
        .snapshot()
        .try_replace(1, Native::new(1, &drops))
        .unwrap();
    let inherited_root = reader.snapshot();
    let ticket = writer.snapshot().remove_owned(&0).unwrap(); // r2 = {b}
    let collected = collector.collect();
    assert_eq!(collected.reclaimed_views, 1, "a's birth View r0 is freed");
    assert_eq!(collected.retained_views, 1, "only inherited r1 stays");
    assert_eq!(collected.reclaimed_objects, 0);
    assert_eq!(
        collected.retained_objects,
        if cfg!(feature = "edge-ownership") {
            1
        } else {
            2
        }
    );

    // a's unique Owner is now orphaned, yet the retained r1 can still borrow
    // a. The pool-membership test alone would incorrectly allow this return.
    let ticket = collector
        .try_recover(ticket)
        .expect_err("the second scan must inspect the retained inherited Root");
    assert_eq!(ticket.bytes.as_ptr(), original_buffer);
    assert_eq!(inherited_root.get(&0).unwrap().bytes[0], 17);
    assert_eq!(drops[0].load(SeqCst), 0);

    // The same paused reader keeps a DIFFERENT Entry rather than releasing
    // every borrow. Its narrower permission must cease blocking a's return.
    let b_guard = inherited_root.project(&1, None).unwrap();
    let (key, mut recovered) = collector.try_recover(ticket).unwrap();
    assert_eq!(key, 0);
    assert_eq!(recovered.bytes.as_ptr(), original_buffer);
    recovered.bytes[0] = 203;
    assert_eq!(b_guard.bytes[0], 18);
    assert_eq!(drops[0].load(SeqCst), 0);
    assert_eq!(drops[1].load(SeqCst), 0);

    drop(recovered);
    assert_eq!(drops[0].load(SeqCst), 1);
    drop(b_guard);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_eq!(drops[0].load(SeqCst), 1);
    assert_eq!(drops[1].load(SeqCst), 1);
}
