use super::*;
use crate::memory::Memory;
use nazo_state::native::NativeBackend;
use std::sync::mpsc;

#[test]
fn terminal_traversal_closes_and_wakes_already_closed_records_after_poison() {
    use std::{io::Read, net::TcpListener, panic::AssertUnwindSafe};

    let shared = crate::session::Waiters::default();
    let broker = nazo_state::pubsub::PubSub::default();
    let mut delivery = crate::session::Delivery::new(&broker, &shared);
    let wake = delivery.notifier().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut peer = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let (socket, _) = listener.accept().unwrap();
    let record = Record::new(173);
    record.socket(&socket).unwrap();
    record.bind_notification(&wake, 17);
    shared.clients.register(&record);
    record.closed.store(true, Ordering::Release);

    for lock in [&record.notification] {
        assert!(
            std::panic::catch_unwind(AssertUnwindSafe(|| {
                let _guard = lock.lock().unwrap();
                panic!("terminal notification poison");
            }))
            .is_err()
        );
    }
    assert!(
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _guard = shared.clients.clients.lock().unwrap();
            panic!("terminal registry poison");
        }))
        .is_err()
    );
    assert!(
        std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _guard = shared.clients.pause.controller.lock().unwrap();
            panic!("terminal controller poison");
        }))
        .is_err()
    );

    shared.clients.shutdown_close_terminal();
    shared.clients.shutdown_terminal_admission();
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    assert!(delivery.take_ready().unwrap().contains(&17));
    assert!(record.socket.lock().unwrap().is_none());
    assert!(record.notification.is_poisoned());
    assert!(shared.clients.clients.is_poisoned());
    assert!(shared.clients.pause.controller.is_poisoned());
    assert!(*shared.clients.pause.control.lock().unwrap());
    assert!(shared.clients.pause.transition.load(Ordering::SeqCst));
    // Even retaining the original socket cannot keep the transport open.
    drop(socket);
}

fn assert_terminal(registry: &Registry, db: &Memory, record: &Record) {
    for writes in [false, true] {
        let Admission::Blocked(mut wait) = registry.admit(record, false, false, || Some(writes))
        else {
            panic!("terminal admission accepted an ordinary command");
        };
        assert!(!wait.poll());
        assert!(wait.deadline().is_none());
    }
    // An unclassified control must not acquire an Exclusive and reopen the
    // terminal gate when dropped. Interrupts cannot bypass the cold latch.
    for classified in [None, Some(false), Some(true)] {
        assert!(matches!(
            registry.admit(record, true, true, || classified),
            Admission::Blocked(_)
        ));
    }
    // Resume ignores CLIENT PAUSE only. Classified and unclassified callers
    // must both retain the permanent latch, even when marked as interrupts.
    for classified in [None, Some(false), Some(true)] {
        for interrupt in [false, true] {
            let Admission::Blocked(mut wait) =
                registry.admit_command(record, Barrier::Resume, interrupt, || {
                    classified.map(|writes| Classification {
                        writes,
                        allow_busy: false,
                    })
                })
            else {
                panic!("terminal admission accepted a resume command");
            };
            assert!(!wait.poll());
            assert!(wait.deadline().is_none());
        }
    }
    assert!(registry.with_maintenance(|| ()).is_none());
    #[cfg(feature = "replication")]
    {
        assert!(registry.with_replication_active(|| ()).is_none());
        assert!(matches!(
            registry.admit_replication(record, || true),
            Admission::Blocked(_)
        ));
    }
    #[cfg(any(feature = "cluster", feature = "replication"))]
    assert!(registry.background_transition().is_err());
    assert!(!db.native_active_expiry_enabled());
    assert!(!db.native_lazy_expiry_enabled());
}

#[test]
fn terminal_latch_survives_late_shutdown_and_failover_restoration() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = Memory::new(1);
    registry.shutdown_request(10);
    registry.shutdown_quiesce(&db, 10, true);
    registry.shutdown_terminal(&db);
    assert_terminal(&registry, &db, &record);

    for generation in [10, 11] {
        registry.shutdown_resume(&db, generation, true);
        assert_terminal(&registry, &db, &record);
        registry.shutdown_request(generation);
        registry.shutdown_quiesce(&db, generation, false);
        assert_terminal(&registry, &db, &record);
        // A stale non-quiesced ABORT remains lock-free. It may clear its
        // generation, but must not resume expiry or reopen terminal admission.
        registry.shutdown_resume(&db, generation, false);
        assert_terminal(&registry, &db, &record);
        #[cfg(feature = "replication")]
        {
            registry.failover_request(generation);
            registry.failover_quiesce(&db, generation);
            assert_terminal(&registry, &db, &record);
            registry.failover_resume(&db, generation);
            registry.failover_cancel(generation);
            assert_terminal(&registry, &db, &record);
        }
    }
    registry.shutdown_terminal(&db);
    assert_terminal(&registry, &db, &record);
}

#[test]
fn failed_finishing_shutdown_remains_reversible_before_terminal_commit() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = Memory::new(1);
    registry.shutdown_request(1);
    registry.shutdown_quiesce(&db, 1, false);
    registry.shutdown_quiesce(&db, 1, true);
    assert!(!db.native_lazy_expiry_enabled());
    assert!(matches!(
        registry.admit(&record, false, false, || Some(false)),
        Admission::Blocked(_)
    ));

    // The lifecycle owner calls this after a failed SAVE. Finishing alone
    // must not commit an irreversible admission state.
    registry.shutdown_resume(&db, 1, true);
    assert!(db.native_active_expiry_enabled());
    assert!(db.native_lazy_expiry_enabled());
    for writes in [false, true] {
        assert!(matches!(
            registry.admit(&record, false, false, || Some(writes)),
            Admission::Active { .. }
        ));
    }
    drop(registry.admit(&record, true, true, || Some(false)));
    #[cfg(any(feature = "cluster", feature = "replication"))]
    drop(registry.background_transition().unwrap());
    assert!(!registry.pause_active());
    assert_eq!(registry.with_maintenance(|| 7), Some(7));
}

#[test]
fn terminal_commit_drains_an_admitted_command_after_transport_closes() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = Memory::new(1);
    std::thread::scope(|scope| {
        let activity = registry.admit(&record, false, false, || Some(true));
        record.closed.store(true, Ordering::Release);
        assert!(registry.live().iter().all(|client| client.id != record.id));
        let (completed, result) = mpsc::channel();
        let (registry, db) = (&registry, &db);
        scope.spawn(move || {
            registry.shutdown_terminal(db);
            completed.send(()).unwrap();
        });
        let until = Instant::now() + Duration::from_secs(2);
        while !registry.pause.transition.load(Ordering::Acquire) {
            assert!(
                Instant::now() < until,
                "terminal owner never closed admission"
            );
            std::thread::yield_now();
        }
        let premature = result.recv_timeout(Duration::from_millis(50));
        drop(activity);
        assert!(
            matches!(premature, Err(mpsc::RecvTimeoutError::Timeout)),
            "terminal owner overtook activity or failed before it completed"
        );
        result.recv_timeout(Duration::from_secs(2)).unwrap();
    });
    assert_terminal(&registry, &db, &record);
}

#[test]
fn nonquiesced_abort_does_not_wait_for_an_existing_exclusive_owner() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = Memory::new(1);
    std::thread::scope(|scope| {
        let owner = registry.admit(&record, true, false, || Some(false));
        assert!(matches!(owner, Admission::Exclusive { .. }));
        registry.shutdown_request(1);
        let (completed, result) = mpsc::channel();
        let (registry, db) = (&registry, &db);
        scope.spawn(move || {
            registry.shutdown_resume(db, 1, false);
            completed.send(()).unwrap();
        });
        let resumed = result.recv_timeout(Duration::from_secs(2));
        drop(owner);
        resumed.expect("ABORT waited for the owner it must leave running");
    });
    assert!(!registry.pause_active());
    assert!(db.native_lazy_expiry_enabled());
}

#[test]
fn terminal_cleanup_closes_a_poisoned_exclusive_without_clearing_poison() {
    let registry = Registry::default();
    let record = Record::new(1);
    registry.register(&record);
    let db = Memory::new(1);
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _owner = registry.admit(&record, true, false, || Some(false));
        panic!("owner failed while holding admission control");
    }));
    assert!(failed.is_err());
    assert!(registry.pause.control.is_poisoned());
    registry.shutdown_terminal(&db);
    registry.shutdown_terminal(&db);
    assert!(registry.pause.control.is_poisoned());
    assert!(registry.with_maintenance(|| ()).is_none());
    for writes in [false, true] {
        assert!(matches!(
            registry.admit(&record, false, false, || Some(writes)),
            Admission::Blocked(_)
        ));
    }
    assert!(!db.native_active_expiry_enabled());
    assert!(!db.native_lazy_expiry_enabled());
}
