use native_lifetime_research::{Domain, RemoveError};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[derive(Debug)]
struct Native {
    bytes: Box<[u8]>,
    drops: Arc<AtomicUsize>,
}
impl Native {
    fn new(byte: u8, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            bytes: vec![byte; 4096].into_boxed_slice(),
            drops: Arc::clone(drops),
        }
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.drops.fetch_add(1, SeqCst);
    }
}

#[test]
fn whole_snapshot_blocks_owned_return_then_native_payload_moves_without_clone() {
    let drops = Arc::new(AtomicUsize::new(0));
    let value = Native::new(7, &drops);
    let buffer = value.bytes.as_ptr();
    let domain = Domain::new(vec![(String::from("original"), value)], 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let held = reader.snapshot();
    let ticket = writer
        .snapshot()
        .remove_owned(&String::from("original"))
        .unwrap();
    let ticket = collector
        .try_recover(ticket)
        .expect_err("old Root can still query it");
    assert_eq!(ticket.bytes.as_ptr(), buffer);
    assert_eq!(held.get(&String::from("original")).unwrap().bytes[0], 7);
    drop(held);
    let (key, mut recovered) = collector.try_recover(ticket).unwrap();
    assert_eq!(key, "original");
    assert_eq!(recovered.bytes.as_ptr(), buffer);
    assert_eq!(drops.load(SeqCst), 0);
    recovered.bytes[0] = 99; // unrestricted ownership, after all old &T drained
    writer.snapshot().try_replace(key, recovered).unwrap();
    assert_eq!(reader.get(&String::from("original")).unwrap().bytes[0], 99);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 1);
}

#[test]
fn another_projected_borrow_blocks_transfer_but_new_same_key_identity_does_not() {
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new(vec![(1, Native::new(1, &drops))], 3);
    let mut reader = domain.participant(0);
    let mut remover = domain.participant(1);
    let mut writer = domain.participant(2);
    let mut collector = domain.collector();
    let held = reader.get(&1).unwrap();
    let ticket = remover.snapshot().remove_owned(&1).unwrap();
    let ticket = collector
        .try_recover(ticket)
        .expect_err("point borrower still holds old Entry");
    assert!(writer.get(&1).is_none());
    writer
        .snapshot()
        .try_replace(1, Native::new(2, &drops))
        .unwrap();
    let ticket = collector
        .try_recover(ticket)
        .expect_err("key reuse does not erase old borrower");
    assert_eq!(ticket.bytes[0], 1);
    drop(held);
    let (_, recovered) = collector.try_recover(ticket).unwrap();
    assert_eq!(recovered.bytes[0], 1);
    assert_eq!(reader.get(&1).unwrap().bytes[0], 2);
    drop(recovered);
    assert_eq!(drops.load(SeqCst), 1);
    drop(collector);
    drop(writer);
    drop(remover);
    drop(reader);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 2);
}

#[test]
fn wrong_domain_cannot_consume_or_extract_another_domains_ticket() {
    let a = Domain::new(vec![(0, Box::new(7))], 1);
    let b = Domain::new(vec![(0, Box::new(9))], 1);
    let mut participant = a.participant(0);
    let ticket = participant.snapshot().remove_owned(&0).unwrap();
    let ticket = b.collector().try_recover(ticket).unwrap_err();
    assert_eq!(**ticket, 7);
    let (key, value) = a.collector().try_recover(ticket).unwrap();
    assert_eq!((key, *value), (0, 7));
    assert_eq!(**b.participant(0).get(&0).unwrap(), 9);
}

#[test]
fn failed_conditional_removal_never_grants_ownership() {
    let domain = Domain::new(vec![(0, Box::new(7))], 2);
    let mut a = domain.participant(0);
    let mut b = domain.participant(1);
    let old = a.snapshot();
    b.snapshot().try_replace(0, Box::new(9)).unwrap();
    assert!(matches!(old.remove_owned(&0), Err(RemoveError::Conflict)));
    assert_eq!(**a.get(&0).unwrap(), 9);
    assert!(matches!(
        a.snapshot().remove_owned(&1),
        Err(RemoveError::Missing)
    ));
    domain.collector().collect();
}
