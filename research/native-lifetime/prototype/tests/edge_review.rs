#![cfg(feature = "edge-support")]

use native_lifetime_research::{Change, Domain};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

#[derive(Debug, PartialEq, Eq)]
struct Collision(u64);

impl Hash for Collision {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u8(0);
    }
}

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
    fn new(id: usize, drops: &Drops) -> Self {
        Self {
            id,
            bytes: vec![id as u8; 257].into_boxed_slice(),
            drops: Arc::clone(drops),
            panic_on_drop: false,
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drops[self.id].fetch_add(1, SeqCst);
        assert!(!self.panic_on_drop, "independent native destructor panic");
    }
}

fn assert_once(log: &Drops) {
    for (id, count) in log.iter().enumerate() {
        assert_eq!(count.load(SeqCst), 1, "native identity {id}");
    }
}

#[test]
fn private_supersession_and_failed_proposals_never_deliver_deaths() {
    let log = drops(5);
    let domain = Domain::new(vec![(Collision(0), Native::new(0, &log))], 2);
    let mut writer = domain.participant(0);
    let mut stale_writer = domain.participant(1);
    let mut collector = domain.collector();

    writer
        .snapshot()
        .commit(vec![
            Change::Put(Collision(0), Native::new(1, &log)),
            Change::Put(Collision(0), Native::new(2, &log)),
            Change::Remove(Collision(0)),
            Change::Put(Collision(1), Native::new(3, &log)),
        ])
        .unwrap();
    assert_eq!(log[0].load(SeqCst), 0);
    assert_eq!(log[1].load(SeqCst), 1);
    assert_eq!(log[2].load(SeqCst), 1);
    let first = collector.collect();
    assert_eq!(first.examined_deaths, 1, "only published identity 0 died");
    assert_eq!(first.reclaimed_objects, 1);
    assert_eq!(first.retained_deaths, 0);

    let stale = stale_writer.snapshot();
    writer
        .snapshot()
        .try_replace(Collision(2), Native::new(4, &log))
        .unwrap();
    assert!(stale.try_remove(Collision(1)).is_err());
    let after_conflict = collector.collect();
    assert_eq!(after_conflict.examined_deaths, 0);
    assert_eq!(after_conflict.retained_deaths, 0);
    assert_eq!(writer.get(&Collision(1)).unwrap().id, 3);
    assert_eq!(writer.get(&Collision(2)).unwrap().id, 4);

    drop(collector);
    drop(stale_writer);
    drop(writer);
    drop(domain);
    assert_once(&log);
}

#[test]
fn a_pending_death_survives_its_birth_owners_late_arrival() {
    let log = drops(2);
    let domain = Domain::new(
        vec![
            (Collision(0), Native::new(0, &log)),
            (Collision(1), Native::new(1, &log)),
        ],
        2,
    );
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let birth_root = reader.snapshot();
    writer.snapshot().try_remove(Collision(0)).unwrap();

    let waiting = collector.collect();
    assert_eq!(waiting.retained_views, 1);
    assert_eq!(waiting.indexed_births, 0);
    assert_eq!(waiting.retained_deaths, 1);
    assert_eq!(waiting.reclaimed_objects, 0);
    let repeated = collector.collect();
    assert_eq!(repeated.detached_views, 0);
    assert_eq!(repeated.examined_deaths, 1);
    assert_eq!(repeated.retained_deaths, 1);
    assert_eq!(birth_root.get(&Collision(0)).unwrap().bytes[0], 0);

    drop(birth_root);
    let arrived = collector.collect();
    assert_eq!(
        arrived.indexed_births,
        if cfg!(feature = "edge-ownership") {
            0
        } else {
            2
        }
    );
    assert_eq!(arrived.reclaimed_objects, 1);
    assert_eq!(arrived.retained_deaths, 0);
    assert_eq!(log[0].load(SeqCst), 1);
    assert_eq!(log[1].load(SeqCst), 0);
    assert_eq!(writer.get(&Collision(1)).unwrap().id, 1);
    let quiet = collector.collect();
    assert_eq!(quiet.examined_deaths, 0);
    assert_eq!(quiet.indexed_births, 0);

    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_once(&log);
}

#[test]
fn an_old_cut_boundary_cannot_deliver_its_removed_bytes_again() {
    let log = drops(2);
    let domain = Domain::new(vec![(Collision(0), Native::new(0, &log))], 1);
    let mut writer = domain.participant(0);
    let mut collector = domain.collector();
    writer.snapshot().try_remove(Collision(0)).unwrap(); // r1 = {}
    let first = collector.collect();
    assert_eq!(first.examined_deaths, 1);
    assert_eq!(first.reclaimed_objects, 1);
    assert_eq!(first.retained_deaths, 0);

    writer
        .snapshot()
        .try_replace(Collision(1), Native::new(1, &log))
        .unwrap(); // r2 = {b}
    writer.snapshot().commit(Vec::new()).unwrap(); // r3 = {b}
    // This suffix now reaches r1, whose immutable removed vector still names
    // freed a. Its null previous pointer forbids re-delivering those bytes.
    let second = collector.collect();
    assert_eq!(second.detached_views, 2);
    assert_eq!(second.examined_deaths, 0);
    assert_eq!(second.retained_deaths, 0);
    assert_eq!(
        second.indexed_births,
        if cfg!(feature = "edge-ownership") {
            0
        } else {
            1
        }
    );
    assert_eq!(log[1].load(SeqCst), 0);
    assert_eq!(writer.get(&Collision(1)).unwrap().bytes[0], 1);

    drop(collector);
    drop(writer);
    drop(domain);
    assert_once(&log);
}

#[test]
fn ownership_return_removes_its_death_before_the_entry_can_be_reused() {
    let log = drops(2);
    let domain = Domain::new(vec![(Collision(0), Native::new(0, &log))], 1);
    let mut writer = domain.participant(0);
    let mut collector = domain.collector();
    let ticket = writer.snapshot().remove_owned(&Collision(0)).unwrap();
    let waiting = collector.collect();
    assert_eq!(waiting.retained_deaths, 1);
    assert_eq!(
        waiting.indexed_births,
        if cfg!(feature = "edge-ownership") {
            0
        } else {
            1
        }
    );
    let (_, recovered) = collector.try_recover(ticket).unwrap();
    let after_return = collector.collect();
    assert_eq!(after_return.examined_deaths, 0);
    assert_eq!(after_return.retained_deaths, 0);
    assert_eq!(after_return.retained_objects, 0);
    assert_eq!(recovered.bytes[0], 0);
    drop(recovered);

    writer
        .snapshot()
        .try_replace(Collision(1), Native::new(1, &log))
        .unwrap();
    writer.snapshot().commit(Vec::new()).unwrap();
    let new_lifetime = collector.collect();
    assert_eq!(new_lifetime.examined_deaths, 0);
    assert_eq!(new_lifetime.retained_deaths, 0);
    assert_eq!(writer.get(&Collision(1)).unwrap().id, 1);

    drop(collector);
    drop(writer);
    drop(domain);
    assert_once(&log);
}

#[test]
fn a_colliding_historical_entry_is_not_support_for_another_identity() {
    let log = drops(3);
    let domain = Domain::new(
        vec![
            (Collision(0), Native::new(0, &log)),
            (Collision(1), Native::new(1, &log)),
        ],
        2,
    );
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    writer.snapshot().try_remove(Collision(0)).unwrap();
    let only_b = reader.snapshot();
    writer
        .snapshot()
        .try_replace(Collision(2), Native::new(2, &log))
        .unwrap();
    let collected = collector.collect();
    assert_eq!(collected.retained_views, 1);
    assert!(collected.historical_queries > 0);
    assert_eq!(collected.examined_deaths, 1);
    assert_eq!(collected.reclaimed_objects, 1);
    assert_eq!(collected.retained_deaths, 0);
    assert_eq!(log[0].load(SeqCst), 1);
    assert_eq!(only_b.get(&Collision(1)).unwrap().id, 1);

    drop(only_b);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_once(&log);
}

#[test]
fn a_native_destructor_panic_keeps_other_pending_deaths_recoverable() {
    let log = drops(2);
    let mut a = Native::new(0, &log);
    a.panic_on_drop = true;
    let domain = Domain::new(
        vec![(Collision(0), a), (Collision(1), Native::new(1, &log))],
        2,
    );
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let held_b = reader.get(&Collision(1)).unwrap();
    writer
        .snapshot()
        .commit(vec![
            Change::Remove(Collision(0)),
            Change::Remove(Collision(1)),
        ])
        .unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| collector.collect())).is_err());
    assert_eq!(log[0].load(SeqCst), 1);
    assert_eq!(log[1].load(SeqCst), 0);
    assert_eq!(held_b.bytes[0], 1);
    let still_held = collector.collect();
    assert_eq!(still_held.retained_deaths, 1);
    assert_eq!(still_held.retained_objects, 1);
    drop(held_b);
    let drained = collector.collect();
    assert_eq!(drained.retained_deaths, 0);
    assert_eq!(drained.reclaimed_objects, 1);

    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_once(&log);
}
