use super::*;
use std::sync::mpsc;

#[test]
fn maintenance_expires_producers_during_pause_and_resumes() {
    use nazo_state::native::{Native, NativeBackend};

    let registry = Registry::default();
    let controller = Record::new(1);
    registry.register(&controller);
    let db = crate::memory::Memory::new(2);
    let stream = Native::new(&db);
    stream.xadd(b"s", b"1-0", &[(b"f", b"value")]).unwrap();
    stream
        .xidmprecord(b"s", b"producer", b"chosen", b"1-0")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(600);
    db.native_expire(b"s", Some(deadline)).unwrap();

    let barrier = registry.admit(&controller, true, || Some(false));
    registry.publish_pause(
        &db,
        Pending {
            state: millis(Instant::now()) + 60_000,
            changed: true,
        },
    );
    assert!(registry.with_maintenance(|| Engine::sweep(&db)).is_none());
    drop(barrier);
    #[cfg(feature = "replication")]
    assert!(registry.replication_paused());
    registry
        .with_maintenance(|| Engine::sweep(&db))
        .unwrap()
        .unwrap();
    stream
        .visit_xinfo_stream(b"s", |info| {
            assert_eq!((info.producer.entries, info.producer.added), (0, 1));
            Ok(())
        })
        .unwrap();
    assert_eq!(db.expiration(b"s"), Some(Some(deadline)));
    assert_eq!(stream.xlen(b"s").unwrap(), 1);

    let barrier = registry.admit(&controller, true, || Some(false));
    registry.publish_pause(
        &db,
        Pending {
            state: 0,
            changed: true,
        },
    );
    drop(barrier);

    assert_eq!(registry.with_maintenance(|| 1), Some(1));
}

#[cfg(feature = "replication")]
#[test]
fn overlapping_generations_restore_the_client_pause_only_after_both_resume() {
    for shutdown_first in [false, true] {
        let registry = Registry::default();
        let controller = Record::new(1);
        registry.register(&controller);
        let db = crate::memory::Memory::new(2);
        let deadline = millis(Instant::now()) + 60_000;
        let barrier = registry.admit(&controller, true, || Some(false));
        registry.publish_pause(
            &db,
            Pending {
                state: ALL | deadline,
                changed: true,
            },
        );
        drop(barrier);
        registry.failover_request(7);
        registry.failover_quiesce(&db, 7);
        assert!(!registry.pause.transition.load(Ordering::SeqCst));
        registry.shutdown_request(8);
        registry.shutdown_quiesce(&db, 8, true);
        registry.shutdown_resume(&db, 7);
        registry.failover_resume(&db, 8);
        assert!(registry.pause.transition.load(Ordering::SeqCst));
        assert!(registry.pause.controller.lock().unwrap().is_some());
        assert!(registry.background_transition().is_err());

        if shutdown_first {
            registry.shutdown_resume(&db, 8);
        } else {
            registry.failover_resume(&db, 7);
        }
        assert_eq!(
            registry.pause.transition.load(Ordering::SeqCst),
            !shutdown_first
        );
        assert_eq!(registry.pause.expiry_deadline(None), DEADLINE);
        if shutdown_first {
            registry.failover_resume(&db, 7);
        } else {
            registry.shutdown_resume(&db, 8);
        }
        assert!(!registry.pause.transition.load(Ordering::SeqCst));
        assert!(registry.pause.controller.lock().unwrap().is_none());
        assert_eq!(registry.pause.expiry_deadline(None), deadline);
        assert!(registry.pause.client_blocked(false));
    }
}

#[test]
fn transition_waits_for_running_commands_including_closed_transports() {
    for closed in [false, true] {
        let registry = Registry::default();
        let writer = Record::new(1);
        let controller = Record::new(2);
        registry.register(&writer);
        registry.register(&controller);
        std::thread::scope(|scope| {
            let activity = registry.admit(&writer, false, || Some(true));
            if closed {
                writer.closed.store(true, Ordering::Release);
                assert!(registry.live().iter().all(|record| record.id != writer.id));
            }
            let (acquired, result) = mpsc::channel();
            let gate = &registry;
            let controller = &controller;
            scope.spawn(move || {
                let _barrier = gate.admit(controller, true, || Some(false));
                acquired.send(()).unwrap();
            });
            let until = Instant::now() + Duration::from_secs(2);
            while !registry.pause.transition.load(Ordering::Acquire) {
                assert!(
                    Instant::now() < until,
                    "controller never entered its barrier"
                );
                std::thread::yield_now();
            }
            assert!(
                result.try_recv().is_err(),
                "barrier overtook an admitted command"
            );
            drop(activity);
            result.recv_timeout(Duration::from_secs(2)).unwrap();
        });
    }
}

#[test]
fn transition_keeps_reactors_available_while_commands_wait() {
    let registry = Registry::default();
    let controller = Record::new(1);
    let ordinary = Record::new(2);
    for record in [&controller, &ordinary] {
        registry.register(record);
    }
    std::thread::scope(|scope| {
        let barrier = registry.admit(&controller, true, || Some(false));
        let (finished, result) = mpsc::channel();
        let (gate, ordinary) = (&registry, &ordinary);
        scope.spawn(move || {
            let queued = gate.admit(ordinary, false, || Some(false));
            assert!(matches!(queued, Admission::Blocked(_)));
            finished.send(()).unwrap();
        });
        result
            .recv_timeout(Duration::from_secs(2))
            .expect("reactor waited on the controller's mutex");
        drop(barrier);
    });
}
