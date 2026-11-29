use native_lifetime_research::{Change, Domain};
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Barrier};

struct Tracked {
    id: usize,
    bytes: Box<[u8]>,
    drops: Arc<AtomicUsize>,
}

impl Tracked {
    fn new(id: usize, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            id,
            bytes: vec![id as u8; 4096].into_boxed_slice(),
            drops: drops.clone(),
        }
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.drops.fetch_add(1, SeqCst);
    }
}

#[test]
fn point_projection_reclaims_unborrowed_native_values_and_old_layouts() {
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new((0..16).map(|k| (k, Tracked::new(k, &drops))).collect(), 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let held = reader.get(&0).unwrap();
    let value_address = ptr_of(&*held);
    let payload_address = held.bytes.as_ptr();
    for version in 1..=80 {
        writer
            .snapshot()
            .commit(
                (0..16)
                    .map(|key| Change::Put(key, Tracked::new(version * 16 + key, &drops)))
                    .collect(),
            )
            .unwrap();
        let stats = collector.collect();
        assert_eq!(stats.retained_views, 0);
        assert_eq!(stats.retained_objects, 1);
        assert_eq!(drops.load(SeqCst), (version + 1) * 16 - 17);
        assert_eq!(held.id, 0);
        assert_eq!(ptr_of(&*held), value_address);
        assert_eq!(held.bytes.as_ptr(), payload_address);
    }
    drop(held);
    assert_eq!(collector.collect().retained_objects, 0);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 81 * 16);
}

fn ptr_of<T>(value: &T) -> *const T {
    std::ptr::from_ref(value)
}

#[test]
fn root_guard_retains_complete_query_rights_and_shared_survivors() {
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new((0..8).map(|k| (k, Tracked::new(k, &drops))).collect(), 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let original = reader.snapshot();
    for version in 1..=100 {
        writer
            .snapshot()
            .try_replace(0, Tracked::new(version * 8, &drops))
            .unwrap();
        collector.collect();
        for key in 0..8 {
            assert_eq!(original.get(&key).unwrap().id, key);
        }
        assert_eq!(drops.load(SeqCst), version - 1);
    }
    assert_eq!(original.len(), 8);
    drop(original);
    collector.collect();
    assert_eq!(drops.load(SeqCst), 100);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 108);
}

#[test]
fn shared_survivor_is_not_freed_with_its_birth_view() {
    // R0={x}; R1={x,y}; R2={y}. Only R0 remains borrowed.
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new(vec![(0, Tracked::new(0, &drops))], 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let mut collector = domain.collector();
    let held = reader.snapshot();
    writer
        .snapshot()
        .try_replace(1, Tracked::new(1, &drops))
        .unwrap();
    writer.snapshot().try_remove(0).unwrap();
    collector.collect();
    assert_eq!(held.get(&0).unwrap().id, 0);
    assert_eq!(drops.load(SeqCst), 0);
    drop(held);
    collector.collect();
    assert_eq!(drops.load(SeqCst), 1);
    assert_eq!(reader.get(&1).unwrap().id, 1);
    drop(collector);
    drop(writer);
    drop(reader);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 2);
}

#[derive(Eq, PartialEq, Debug)]
struct CollisionKey(String);
impl Hash for CollisionKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        0u8.hash(state);
    }
}

#[test]
fn exact_collisions_dynamic_capacity_negative_queries_and_lazy_deadlines() {
    let domain = Domain::new(Vec::<(CollisionKey, Box<usize>)>::new(), 1);
    let mut handle = domain.participant(0);
    let mut collector = domain.collector();
    for size in 1..=128 {
        handle
            .snapshot()
            .try_replace(CollisionKey(format!("key-{size}")), Box::new(size))
            .unwrap();
        if size % 7 == 0 {
            collector.collect();
        }
    }
    for size in 1..=128 {
        assert_eq!(
            **handle.get(&CollisionKey(format!("key-{size}"))).unwrap(),
            size
        );
    }
    assert!(handle.get(&CollisionKey("missing".into())).is_none());
    handle
        .snapshot()
        .commit(vec![Change::PutUntil(
            CollisionKey("ttl".into()),
            Box::new(7),
            100,
        )])
        .unwrap();
    assert_eq!(**handle.get_at(&CollisionKey("ttl".into()), 99).unwrap(), 7);
    assert!(handle.get_at(&CollisionKey("ttl".into()), 100).is_none());
    for size in (1..=128).rev() {
        handle
            .snapshot()
            .try_remove(CollisionKey(format!("key-{size}")))
            .unwrap();
        collector.collect();
    }
    assert_eq!(handle.snapshot().len(), 1);
}

#[test]
fn conflicting_proposals_have_one_winner_and_drop_losing_private_values() {
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new(vec![(0, Tracked::new(0, &drops))], 4);
    let barrier = Barrier::new(4);
    let wins = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for id in 0..4 {
            let domain = &domain;
            let barrier = &barrier;
            let wins = &wins;
            let drops = &drops;
            scope.spawn(move || {
                let mut writer = domain.participant(id);
                let old = writer.snapshot();
                barrier.wait();
                if old.try_replace(0, Tracked::new(id + 1, drops)).is_ok() {
                    wins.fetch_add(1, SeqCst);
                }
            });
        }
    });
    assert_eq!(wins.load(SeqCst), 1);
    assert_eq!(drops.load(SeqCst), 3);
    domain.collector().collect();
    assert_eq!(drops.load(SeqCst), 4);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 5);
}

#[test]
fn concurrent_partial_transactions_preserve_pair_atomicity_during_collection() {
    let domain = Domain::new(vec![(0u64, Box::new(0u64)), (1, Box::new(0))], 7);
    let writers_done = AtomicUsize::new(0);
    let reads = AtomicUsize::new(0);
    let conflicts = AtomicUsize::new(0);
    let start = Barrier::new(8);
    std::thread::scope(|scope| {
        for id in 0..4 {
            let domain = &domain;
            let done = &writers_done;
            let start = &start;
            let conflicts = &conflicts;
            scope.spawn(move || {
                let mut writer = domain.participant(id);
                start.wait();
                for _ in 0..1_000 {
                    loop {
                        let old = writer.snapshot();
                        let next = **old.get(&0).unwrap() + 1;
                        if old
                            .commit(vec![
                                Change::Put(0, Box::new(next)),
                                Change::Put(1, Box::new(next)),
                            ])
                            .is_ok()
                        {
                            break;
                        }
                        conflicts.fetch_add(1, SeqCst);
                    }
                }
                done.fetch_add(1, SeqCst);
            });
        }
        for id in 4..7 {
            let domain = &domain;
            let done = &writers_done;
            let reads = &reads;
            let start = &start;
            scope.spawn(move || {
                let mut reader = domain.participant(id);
                start.wait();
                while done.load(SeqCst) < 4 {
                    let state = reader.snapshot();
                    assert_eq!(state.get(&0), state.get(&1));
                    reads.fetch_add(1, SeqCst);
                }
            });
        }
        let mut collector = domain.collector();
        start.wait();
        while writers_done.load(SeqCst) < 4 {
            collector.collect();
            std::thread::yield_now();
        }
        collector.collect();
    });
    let mut reader = domain.participant(0);
    assert_eq!(**reader.get(&0).unwrap(), 4_000);
    assert!(reads.load(SeqCst) > 0);
}

#[test]
fn native_destructor_panic_is_postcommit_and_preserves_collector_ownership() {
    struct Panics {
        id: usize,
        armed: bool,
    }
    impl Drop for Panics {
        fn drop(&mut self) {
            assert!(!self.armed, "postcommit native Drop");
        }
    }
    let domain = Domain::new(vec![(0, Panics { id: 0, armed: true })], 1);
    let mut writer = domain.participant(0);
    let mut collector = domain.collector();
    writer
        .snapshot()
        .try_replace(
            0,
            Panics {
                id: 1,
                armed: false,
            },
        )
        .unwrap();
    assert!(catch_unwind(AssertUnwindSafe(|| collector.collect())).is_err());
    assert_eq!(writer.get(&0).unwrap().id, 1);
    writer
        .snapshot()
        .try_replace(
            0,
            Panics {
                id: 2,
                armed: false,
            },
        )
        .unwrap();
    collector.collect();
    assert_eq!(writer.get(&0).unwrap().id, 2);
}

#[test]
fn collector_capability_can_be_released_without_dropping_live_borrows() {
    let domain = Domain::new(vec![(0, Box::new(5))], 2);
    let mut reader = domain.participant(0);
    let mut writer = domain.participant(1);
    let held = reader.get(&0).unwrap();
    writer.snapshot().try_replace(0, Box::new(9)).unwrap();
    {
        let mut collector = domain.collector();
        collector.collect();
    }
    assert_eq!(**held, 5);
    drop(held);
    assert_eq!(domain.collector().collect().reclaimed_objects, 1);
}

#[test]
fn repeated_same_key_changes_drop_private_superseded_values_exactly_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let domain = Domain::new(vec![(0, Tracked::new(0, &drops))], 1);
    let mut writer = domain.participant(0);
    writer
        .snapshot()
        .commit(vec![
            Change::Put(0, Tracked::new(1, &drops)),
            Change::Put(0, Tracked::new(2, &drops)),
        ])
        .unwrap();
    assert_eq!(drops.load(SeqCst), 1);
    domain.collector().collect();
    assert_eq!(writer.get(&0).unwrap().id, 2);
    assert_eq!(drops.load(SeqCst), 2);
    drop(writer);
    drop(domain);
    assert_eq!(drops.load(SeqCst), 3);
}

#[test]
fn paused_point_guard_does_not_block_writers_or_accumulate_intermediate_versions() {
    let domain = Domain::new(vec![(0, Box::new(0u64))], 2);
    let ready = Barrier::new(2);
    let release = Barrier::new(2);
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut reader = domain.participant(0);
            let held = reader.get(&0).unwrap();
            ready.wait();
            release.wait();
            assert_eq!(**held, 0);
            assert!(finished.load(SeqCst));
        });
        let mut writer = domain.participant(1);
        let mut collector = domain.collector();
        ready.wait();
        for n in 1..=5_000 {
            writer.snapshot().try_replace(0, Box::new(n)).unwrap();
            let stats = collector.collect();
            assert_eq!(stats.retained_views, 0);
            assert_eq!(stats.retained_objects, 1);
        }
        finished.store(true, SeqCst);
        release.wait();
    });
}
