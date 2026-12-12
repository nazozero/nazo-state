//! Fixed-result cleanup with an owned empty receiver; no bind or protocol I/O.
use super::*;
use crate::engine::Memory;
use std::sync::atomic::AtomicBool;

struct Fixture {
    db: Arc<Memory>,
    shared: Arc<Waiters>,
    replica: Arc<AtomicBool>,
    target: SocketAddr,
}

#[derive(Debug, PartialEq, Eq)]
struct Observation {
    target: Option<SocketAddr>,
    follower_active: bool,
    storage_replica: bool,
    attempt_slot_present: bool,
    paused: bool,
}

impl Fixture {
    fn new() -> Self {
        let db = Arc::new(Memory::new(1));
        let shared = Arc::new(Waiters::default());
        let replica = Arc::new(AtomicBool::new(false));
        let role = db.clone();
        let observed = replica.clone();
        shared
            .follower
            .install_failover_lifecycle_transport(move |value| {
                role.set_replica_mode(value);
                observed.store(value, Ordering::Release);
            });
        let fixture = Self {
            db,
            shared,
            replica,
            // State marker only; the fixture owns an empty receiver thread.
            target: ([0, 0, 0, 0], 0).into(),
        };
        fixture
            .shared
            .follower
            .configure(Some(fixture.target))
            .unwrap();
        fixture
    }

    fn observe(&self) -> Observation {
        Observation {
            target: self.shared.follower.role_view().upstream(),
            follower_active: self.shared.follower.active(),
            storage_replica: self.replica.load(Ordering::Acquire),
            attempt_slot_present: self.shared.failover.active.lock().unwrap().is_some(),
            paused: self.shared.clients.pause_active(),
        }
    }

    fn close(&self) -> io::Result<()> {
        self.shared.failover.request_stop();
        let owner = self.shared.failover.join();
        let role = self.shared.follower.configure(None);
        self.shared.follower.request_stop();
        // Attempt the actual receiver join even when earlier cleanup failed.
        let receivers = self.shared.follower.join_receivers();
        owner.and(role).and(receivers)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Also own every empty receiver through an assertion's unwind path.
        let _ = self.close();
    }
}

#[test]
fn switching_error_fixed_before_stop_still_clears_target() {
    const NEGATIVE: &str = "F_FAILOVER_STOP_SUPPRESSED_ERROR_CLEANUP";
    let fixture = Fixture::new();
    let attempt = Arc::new(Attempt {
        generation: 1,
        phase: AtomicU8::new(SWITCHING),
        target: Some(fixture.target),
        deadline: None,
        force: false,
    });
    // Publish only the fixed owner's local state, without a worker or mailbox.
    let owner = fixture.shared.failover.publish_owner().unwrap();
    assert!(owner.recover().worker.is_none());
    *fixture.shared.failover.active.lock().unwrap() = Some(attempt.clone());
    fixture.shared.follower.coordinating(true);
    fixture.shared.clients.failover_request(attempt.generation);
    fixture
        .shared
        .clients
        .failover_quiesce(&*fixture.db, attempt.generation);
    assert_eq!(fixture.observe().target, Some(fixture.target));

    // This error is already determined. A later stop must not erase the
    // SWITCHING-error cleanup decision by replacing its protocol phase.
    let result = Err(io::Error::other("controlled pre-stop switching error"));
    fixture.shared.failover.request_stop();
    let phase_after_stop = attempt.phase.load(Ordering::Acquire);
    finish_attempt(&*fixture.db, &fixture.shared, &attempt, result);
    let observed = fixture.observe();
    assert!(owner.recover().worker.is_none());

    // Capture before fixture cleanup, and require cleanup success before a
    // negative marker. No timeout or destructor failure is a valid negative.
    fixture.close().unwrap();
    assert!(
        !(phase_after_stop == CANCELLED
            && observed.target == Some(fixture.target)
            && observed.follower_active
            && observed.storage_replica
            && !observed.attempt_slot_present
            && !observed.paused),
        "{NEGATIVE}: a fixed SWITCHING error lost its role rollback after request_stop changed the phase; local owner and fixture cleanup completed"
    );
    assert_eq!(
        observed,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_slot_present: false,
            paused: false,
        }
    );
}
