use super::*;

fn ordinary<'a>(registry: &'a Registry, record: &'a Record) -> Admission<'a> {
    registry.admit_command(record, Barrier::None, false, || {
        Some(Classification {
            writes: true,
            allow_busy: false,
        })
    })
}

fn fresh() -> (Registry, Arc<Record>) {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    (registry, record)
}

#[test]
fn first_exclusive_and_terminal_controls_block_a_dormant_connection() {
    let (registry, record) = fresh();
    assert!(!registry.pause.checks_required.load(Ordering::SeqCst));
    assert!(matches!(ordinary(&registry, &record), Admission::Active { .. }));
    assert!(!registry.pause.checks_required.load(Ordering::SeqCst));
    let controller = Record::new(2);
    registry.register(&controller);
    let exclusive = registry.admit_command(&controller, Barrier::Pause, false, || {
        Some(Classification {
            writes: false,
            allow_busy: false,
        })
    });
    assert!(matches!(exclusive, Admission::Exclusive { .. }));
    assert!(registry.pause.checks_required.load(Ordering::SeqCst));
    assert!(matches!(ordinary(&registry, &record), Admission::Blocked(_)));
    drop(exclusive);
    assert!(matches!(ordinary(&registry, &record), Admission::Active { .. }));
    assert!(registry.pause.checks_required.load(Ordering::SeqCst));

    let (terminal, record) = fresh();
    terminal.shutdown_terminal_admission();
    assert!(terminal.pause.checks_required.load(Ordering::SeqCst));
    assert!(matches!(ordinary(&terminal, &record), Admission::Blocked(_)));
    #[cfg(any(feature = "cluster", feature = "replication"))]
    assert!(terminal.background_transition().is_err());
}

#[test]
fn lifecycle_request_and_restore_never_reset_the_summary() {
    let db = crate::memory::Memory::new(2);
    let (registry, record) = fresh();
    registry.shutdown_request(7);
    assert!(registry.pause.checks_required.load(Ordering::SeqCst));
    assert!(matches!(ordinary(&registry, &record), Admission::Blocked(_)));
    registry.shutdown_resume(&db, 7, false);
    assert!(matches!(ordinary(&registry, &record), Admission::Active { .. }));
    assert!(registry.pause.checks_required.load(Ordering::SeqCst));

    #[cfg(feature = "replication")]
    {
        let (registry, record) = fresh();
        registry.failover_request(9);
        assert!(registry.pause.checks_required.load(Ordering::SeqCst));
        assert!(matches!(ordinary(&registry, &record), Admission::Blocked(_)));
        registry.failover_resume(&db, 9);
        assert!(matches!(ordinary(&registry, &record), Admission::Active { .. }));
        assert!(registry.pause.checks_required.load(Ordering::SeqCst));
    }
    #[cfg(any(feature = "cluster", feature = "replication"))]
    {
        let (registry, record) = fresh();
        let background = registry.background_transition().unwrap();
        assert!(registry.pause.checks_required.load(Ordering::SeqCst));
        assert!(matches!(ordinary(&registry, &record), Admission::Blocked(_)));
        drop(background);
        assert!(matches!(ordinary(&registry, &record), Admission::Active { .. }));
    }
}

#[test]
fn a_dormant_pause_summary_does_not_bypass_monitor_ownership() {
    let (registry, record) = fresh();
    let monitor = Record::new(2);
    let other = Record::new(3);
    registry.register(&monitor);
    registry.register(&other);
    assert!(registry.diagnostics.monitors.enable(&monitor));
    // Exercise the Hub publication independently of the command-level
    // MONITOR Exclusive, so the summary really remains false on this path.
    assert!(!registry.pause.checks_required.load(Ordering::SeqCst));
    let first = ordinary(&registry, &record);
    assert!(matches!(first, Admission::Active { .. }));
    assert!(matches!(ordinary(&registry, &other), Admission::Blocked(_)));
    drop(first);
    assert!(matches!(ordinary(&registry, &other), Admission::Active { .. }));
    assert!(!registry.pause.checks_required.load(Ordering::SeqCst));
}
