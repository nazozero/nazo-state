//! Local phase/role controls with owned empty receivers; no bind or protocol I/O.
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
        let owner = shared.failover.publish_owner().unwrap();
        assert!(owner.recover().worker.is_none());
        assert!(owner.recover().pending.is_none());
        Self {
            db,
            shared,
            replica,
            // State marker only; the fixture owns an empty receiver thread.
            target: ([0, 0, 0, 0], 0).into(),
        }
    }

    fn install(&self, phase: u8) -> Arc<Attempt> {
        let attempt = Arc::new(Attempt {
            generation: 1,
            phase: AtomicU8::new(phase),
            target: Some(self.target),
            deadline: None,
            force: false,
        });
        *self.shared.failover.active.lock().unwrap() = Some(attempt.clone());
        if phase & SWITCHING != 0 {
            self.shared.follower.configure(Some(self.target)).unwrap();
        }
        self.shared.follower.coordinating(true);
        self.shared.clients.failover_request(attempt.generation);
        self.shared
            .clients
            .failover_quiesce(&*self.db, attempt.generation);
        attempt
    }

    fn observe(&self) -> Observation {
        let owner = self.shared.failover.owner.get().unwrap().recover();
        assert!(owner.worker.is_none());
        assert!(owner.pending.is_none());
        drop(owner);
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
fn successful_switching_result_survives_owner_stop() {
    let fixture = Fixture::new();
    let attempt = fixture.install(SWITCHING);
    let result = Ok(());
    fixture.shared.failover.request_stop();
    let phase = attempt.phase.load(Ordering::Acquire);
    let still_active = fixture.shared.failover.active();
    let state = fixture.shared.failover.state();
    finish_attempt(&*fixture.db, &fixture.shared, &attempt, result);
    let observed = fixture.observe();
    fixture.close().unwrap();

    assert_eq!(phase, SWITCHING | CANCELLED);
    assert!(!still_active);
    assert_eq!(state, "no-failover");
    assert_eq!(
        observed,
        Observation {
            target: Some(fixture.target),
            follower_active: true,
            storage_replica: true,
            attempt_slot_present: false,
            paused: false,
        }
    );
}

#[test]
fn waiting_owner_stop_prevents_late_begin_switch() {
    let fixture = Fixture::new();
    let attempt = fixture.install(WAITING);
    fixture.shared.failover.request_stop();
    let mut captured = false;
    let began =
        fixture
            .shared
            .failover
            .begin_switch(&fixture.shared, &attempt, fixture.target, || {
                captured = true;
                (String::from("controlled-local-history"), 0)
            });
    let phase = attempt.phase.load(Ordering::Acquire);
    let before_cleanup = fixture.observe();
    finish_attempt(&*fixture.db, &fixture.shared, &attempt, Ok(()));
    let after_cleanup = fixture.observe();
    fixture.close().unwrap();

    assert!(
        captured,
        "begin_switch must run its ordinary revalidation path"
    );
    assert!(!began.unwrap());
    assert_eq!(phase, CANCELLED);
    assert_eq!(
        before_cleanup,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_slot_present: true,
            paused: true,
        }
    );
    assert_eq!(
        after_cleanup,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_slot_present: false,
            paused: false,
        }
    );
}

#[test]
fn abort_rolls_back_switched_role_before_attempt_cleanup() {
    let fixture = Fixture::new();
    let attempt = fixture.install(SWITCHING);
    let aborted = fixture.shared.failover.abort(&fixture.shared);
    let phase = attempt.phase.load(Ordering::Acquire);
    let owner_open = fixture.shared.failover.publication.load(Ordering::Acquire) == OWNER_PUBLISHED
        && !fixture
            .shared
            .failover
            .owner
            .get()
            .unwrap()
            .recover()
            .closed;
    let before_cleanup = fixture.observe();
    finish_attempt(&*fixture.db, &fixture.shared, &attempt, Ok(()));
    let after_cleanup = fixture.observe();
    fixture.close().unwrap();

    assert!(aborted);
    assert!(owner_open, "ABORT must leave the fixed owner reusable");
    assert_eq!(phase, SWITCHING | CANCELLED);
    assert_eq!(
        before_cleanup,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_slot_present: false,
            paused: true,
        }
    );
    assert_eq!(
        after_cleanup,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_slot_present: false,
            paused: false,
        }
    );
}
