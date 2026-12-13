use super::*;

fn assert_idle(registry: &Registry, record: &Record) {
    assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 0);
    assert!(matches!(
        registry.admit(record, false, false, || panic!("idle command classified")),
        Admission::Active { .. }
    ));
}

#[test]
fn replaced_shutdown_generation_keeps_its_reservation_across_stale_cancel() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = crate::memory::Memory::new(2);
    for _ in 0..64 {
        registry.shutdown_request(1);
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let start = &start;
            let registry = &registry;
            let db = &db;
            scope.spawn(move || {
                start.wait();
                registry.shutdown_request(2);
            });
            scope.spawn(move || {
                start.wait();
                registry.shutdown_resume(db, 1, false);
            });
        });
        assert_eq!(registry.pause.shutdown.load(Ordering::SeqCst), 2);
        assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 1);
        assert!(matches!(
            registry.admit(&record, false, false, || Some(true)),
            Admission::Blocked(_)
        ));
        assert!(matches!(
            registry.admit(&record, false, false, || Some(false)),
            Admission::Active { .. }
        ));
        registry.shutdown_resume(&db, 2, false);
        assert_idle(&registry, &record);
    }
}

#[cfg(feature = "replication")]
#[test]
fn failover_and_shutdown_retire_only_their_matching_generation() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = crate::memory::Memory::new(2);
    registry.failover_request(17);
    registry.shutdown_request(19);
    registry.failover_cancel(16);
    registry.shutdown_resume(&db, 18, false);
    assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 2);
    registry.failover_resume(&db, 17);
    assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 1);
    assert!(matches!(
        registry.admit(&record, false, false, || Some(true)),
        Admission::Blocked(_)
    ));
    registry.shutdown_resume(&db, 19, false);
    assert_idle(&registry, &record);
}

#[test]
fn expired_pause_and_exclusive_drop_restore_idle_without_clearing_shutdown() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = crate::memory::Memory::new(2);
    let exclusive = registry.admit(&record, true, false, || Some(false));
    assert!(matches!(exclusive, Admission::Exclusive { .. }));
    registry.publish_pause(
        &db,
        Pending {
            state: 1,
            changed: true,
        },
    );
    registry.shutdown_request(9);
    assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 3);
    drop(exclusive);
    assert!(!registry.pause.client_blocked(false));
    assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 1);
    assert!(matches!(
        registry.admit(&record, false, false, || Some(true)),
        Admission::Blocked(_)
    ));
    registry.shutdown_resume(&db, 9, false);
    assert_idle(&registry, &record);
    // A later no-op controller must also return to the ordinary state.
    drop(registry.admit(&record, true, false, || Some(false)));
    assert_idle(&registry, &record);
}

#[cfg(feature = "lua")]
#[test]
fn script_pending_running_busy_and_retirement_keep_exact_source_ownership() {
    let registry = Registry::default();
    let owner = Record::new(1);
    let observer = Record::new(2);
    registry.register(&owner);
    registry.register(&observer);
    for function in [false, true] {
        let exclusive = registry.admit_command(&owner, Barrier::Script, false, || {
            Some(Classification {
                writes: true,
                allow_busy: false,
            })
        });
        assert!(matches!(exclusive, Admission::Exclusive { .. }));
        assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 2);
        let (mut handle, running) = registry.begin_script(function, 0);
        handle.deadline = Some(Instant::now());
        handle.poll();
        assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 2);
        let busy = registry.admit_command(&observer, Barrier::None, false, || {
            Some(Classification {
                writes: false,
                allow_busy: false,
            })
        });
        assert_eq!(
            busy.busy_message(),
            Some(if function {
                FUNCTION_BUSY_ERROR
            } else {
                EVAL_BUSY_ERROR
            })
        );
        drop(busy);
        drop(running);
        assert_eq!(
            registry.pause.script_phase(Ordering::SeqCst),
            SCRIPT_PENDING
        );
        assert_eq!(registry.pause.sources.load(Ordering::SeqCst), 2);
        drop(exclusive);
        assert_idle(&registry, &observer);
    }
}
