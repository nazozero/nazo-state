#![cfg(feature = "edge-ownership")]

use native_lifetime_research::{Change, Domain};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[derive(Debug, Hash, PartialEq, Eq)]
struct Key(usize);

type Drops = Arc<[AtomicUsize]>;

fn drops(count: usize) -> Drops {
    (0..count)
        .map(|_| AtomicUsize::new(0))
        .collect::<Vec<_>>()
        .into()
}

#[derive(Debug)]
struct Native {
    id: usize,
    bytes: Box<[u8]>,
    drops: Drops,
    panic_on_drop: bool,
}

impl Native {
    fn new(id: usize, drops: &Drops, panic_on_drop: bool) -> Self {
        Self {
            id,
            bytes: vec![id as u8 + 41; 513].into_boxed_slice(),
            drops: Arc::clone(drops),
            panic_on_drop,
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, SeqCst);
        assert!(!self.panic_on_drop, "partition review native Drop panic");
    }
}

fn assert_once(log: &Drops) {
    for (id, count) in log.iter().enumerate() {
        assert_eq!(count.load(SeqCst), 1, "native identity {id}");
    }
}

fn drop_mixed_partition(panic_on_active_death: bool) {
    let log = drops(4);
    let domain = Domain::new(
        vec![
            (Key(0), Native::new(0, &log, false)),
            (Key(1), Native::new(1, &log, false)),
            (Key(2), Native::new(2, &log, panic_on_active_death)),
        ],
        2,
    );
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();

    writer.snapshot().try_remove(Key(0)).unwrap(); // r1 = {b,c}, D = {a}
    let old_root = reader.snapshot(); // retains r1 metadata, including its D
    writer.snapshot().try_remove(Key(1)).unwrap(); // r2 = {c}, D = {b}
    let collected = collector.collect();
    assert_eq!(collected.reclaimed_objects, 1); // a is destroyed
    assert_eq!(collected.retained_views, 1); // r1 remains
    assert_eq!(collected.retained_deaths, 1); // b is pending
    assert_eq!(collected.retained_objects, 1);
    assert_eq!(collected.indexed_births, 0);
    assert_eq!(log[0].load(SeqCst), 1);
    assert_eq!(old_root.get(&Key(1)).unwrap().bytes[0], 42);

    writer
        .snapshot()
        .try_replace(Key(2), Native::new(3, &log, false))
        .unwrap(); // r3 = {d}, still-owning D(r3) = {c}
    assert_eq!(writer.get(&Key(2)).unwrap().id, 3);
    assert_eq!(log[1].load(SeqCst), 0);
    assert_eq!(log[2].load(SeqCst), 0);
    assert_eq!(log[3].load(SeqCst), 0);

    // No additional collection: Domain Drop must enumerate current d,
    // active-edge c, and pending b. It must ignore already-consumed D(r1)=a
    // in known metadata, and D(r2)=b at the null cut boundary.
    drop(old_root);
    drop(collector);
    drop(writer);
    drop(reader);
    let result = catch_unwind(AssertUnwindSafe(|| drop(domain)));
    assert_eq!(result.is_err(), panic_on_active_death);
    assert_once(&log);
}

#[test]
fn domain_drop_owns_current_active_edges_and_pending_exactly_once() {
    drop_mixed_partition(false);
}

#[test]
fn domain_drop_panic_preserves_the_rest_of_the_mixed_partition() {
    drop_mixed_partition(true);
}

#[test]
fn failed_cas_private_drop_panic_still_destroys_every_unpublished_birth() {
    let log = drops(4);
    let domain = Domain::new(vec![(Key(0), Native::new(0, &log, false))], 2);
    let mut stale_writer = domain.participant(0);
    let mut winner = domain.participant(1);
    let mut collector = domain.collector();
    let old = stale_writer.snapshot();
    winner
        .snapshot()
        .try_replace(Key(0), Native::new(1, &log, false))
        .unwrap();

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        old.commit(vec![
            Change::Put(Key(0), Native::new(2, &log, true)),
            Change::Put(Key(1), Native::new(3, &log, false)),
        ])
    }));
    assert!(outcome.is_err(), "the failed proposal invokes private Drop");
    assert_eq!(log[2].load(SeqCst), 1);
    assert_eq!(log[3].load(SeqCst), 1);
    assert_eq!(winner.get(&Key(0)).unwrap().id, 1);
    assert!(winner.get(&Key(1)).is_none());
    assert_eq!(log[1].load(SeqCst), 0);
    let collected = collector.collect();
    assert_eq!(
        collected.examined_deaths, 1,
        "only the winning edge emitted D"
    );
    assert_eq!(collected.reclaimed_objects, 1);
    assert_eq!(log[0].load(SeqCst), 1);

    drop(collector);
    drop(winner);
    drop(stale_writer);
    drop(domain);
    assert_once(&log);
}

#[test]
fn recovered_native_owner_outlives_domain_and_consumed_death_metadata() {
    let log = drops(2);
    let a = Native::new(0, &log, false);
    let original_buffer = a.bytes.as_ptr();
    let domain = Domain::new(vec![(Key(0), a)], 1);
    let mut writer = domain.participant(0);
    let mut collector = domain.collector();
    let ticket = writer.snapshot().remove_owned(&Key(0)).unwrap();
    let (key, mut recovered) = collector.try_recover(ticket).unwrap();
    assert_eq!(key.0, 0);
    assert_eq!(recovered.bytes.as_ptr(), original_buffer);
    let after_return = collector.collect();
    assert_eq!(after_return.retained_deaths, 0);
    assert_eq!(after_return.retained_objects, 0);

    // Leave the earlier consumed removal bytes on the current predecessor
    // chain, then destroy that entire Domain while the external owner survives.
    writer
        .snapshot()
        .try_replace(Key(1), Native::new(1, &log, false))
        .unwrap();
    drop(collector);
    drop(writer);
    drop(domain);
    assert_eq!(log[0].load(SeqCst), 0);
    assert_eq!(log[1].load(SeqCst), 1);
    recovered.bytes[0] = 207;
    assert_eq!(recovered.bytes.as_ptr(), original_buffer);
    drop(recovered);
    assert_once(&log);
}
