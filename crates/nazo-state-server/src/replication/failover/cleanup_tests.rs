//! Local cleanup/state controls only. No protocol initialization or I/O runs.
use super::*;
use crate::engine::Memory;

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
    attempt_active: bool,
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
            // An inert state marker. The fixture starts only an empty thread.
            target: ([0, 0, 0, 0], 0).into(),
        };
        fixture
            .shared
            .follower
            .configure(Some(fixture.target))
            .unwrap();
        fixture
    }

    fn attempt(&self, generation: u64) -> Arc<Attempt> {
        Arc::new(Attempt {
            generation,
            phase: AtomicU8::new(SWITCHING),
            target: Some(self.target),
            deadline: None,
            force: false,
        })
    }

    fn install(&self, attempt: &Arc<Attempt>) {
        *self.shared.failover.active.lock().unwrap() = Some(attempt.clone());
        self.shared.follower.coordinating(true);
        self.shared.clients.failover_request(attempt.generation);
        self.shared
            .clients
            .failover_quiesce(&*self.db, attempt.generation);
    }

    fn observe(&self) -> Observation {
        Observation {
            target: self.shared.follower.role_view().upstream(),
            follower_active: self.shared.follower.active(),
            storage_replica: self.replica.load(Ordering::Acquire),
            attempt_active: self.shared.failover.active(),
            paused: self.shared.clients.pause_active(),
        }
    }

    fn close(&self) -> (io::Result<()>, io::Result<()>) {
        self.shared.failover.request_stop();
        let failover = self.shared.failover.join();
        self.shared.follower.request_stop();
        let receivers = self.shared.follower.join_receivers();
        (failover, receivers)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Also join the real empty receiver when a control assertion unwinds.
        let _ = self.close();
    }
}

#[test]
fn current_switching_error_clears_target() {
    let fixture = Fixture::new();
    let attempt = fixture.attempt(1);
    fixture.install(&attempt);
    finish_attempt(
        &*fixture.db,
        &fixture.shared,
        &attempt,
        Err(io::Error::other("controlled cleanup result")),
    );
    let observed = fixture.observe();
    let (failover, receivers) = fixture.close();
    failover.unwrap();
    receivers.unwrap();
    assert_eq!(
        observed,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_active: false,
            paused: false,
        }
    );
    assert_eq!(attempt.phase.load(Ordering::Acquire), SWITCHING);
}

#[test]
fn current_switching_success_preserves_target() {
    let fixture = Fixture::new();
    let attempt = fixture.attempt(1);
    fixture.install(&attempt);
    finish_attempt(&*fixture.db, &fixture.shared, &attempt, Ok(()));
    let observed = fixture.observe();
    let (failover, receivers) = fixture.close();
    failover.unwrap();
    receivers.unwrap();
    assert_eq!(
        observed,
        Observation {
            target: Some(fixture.target),
            follower_active: true,
            storage_replica: true,
            attempt_active: false,
            paused: false,
        }
    );
    assert_eq!(attempt.phase.load(Ordering::Acquire), SWITCHING);
}

#[test]
fn stale_switching_error_preserves_current_attempt_and_target() {
    let fixture = Fixture::new();
    let stale = fixture.attempt(1);
    let current = fixture.attempt(2);
    fixture.install(&current);
    finish_attempt(
        &*fixture.db,
        &fixture.shared,
        &stale,
        Err(io::Error::other("controlled stale cleanup result")),
    );
    let observed = fixture.observe();
    let same_attempt = fixture
        .shared
        .failover
        .active
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|active| Arc::ptr_eq(active, &current));
    let (failover, receivers) = fixture.close();
    failover.unwrap();
    receivers.unwrap();
    assert!(same_attempt);
    assert_eq!(
        observed,
        Observation {
            target: Some(fixture.target),
            follower_active: true,
            storage_replica: true,
            attempt_active: true,
            paused: true,
        }
    );
    assert_eq!(current.phase.load(Ordering::Acquire), SWITCHING);
}

#[test]
fn failover_owner_finishes_cleanup_before_follower_fence() {
    let fixture = Fixture::new();
    let attempt = fixture.attempt(1);
    let completed = Arc::new(AtomicBool::new(false));
    let done = completed.clone();
    let shared = fixture.shared.clone();
    let db = fixture.db.clone();
    // This local Execute calls only cleanup with a fixed result. It never runs
    // the production attempt loop or initializes a replication transport.
    let execute: Arc<Execute> = Arc::new(move |attempt| {
        finish_attempt(
            &*db,
            &shared,
            &attempt,
            Err(io::Error::other("controlled owner cleanup result")),
        );
        done.store(true, Ordering::Release);
    });
    {
        let mut active = fixture.shared.failover.active.lock().unwrap();
        fixture
            .shared
            .failover
            .start(&fixture.shared, &mut active, attempt, execute)
            .unwrap();
    }
    fixture.shared.failover.request_stop();
    let failover = fixture.shared.failover.join();
    let finished_before_fence = completed.load(Ordering::Acquire);
    let observed = fixture.observe();
    let open_before_fence = fixture.shared.follower.configure(None).is_ok();
    fixture.shared.follower.request_stop();
    let receivers = fixture.shared.follower.join_receivers();
    let closed_after_fence = fixture.shared.follower.configure(None).is_err();
    failover.unwrap();
    receivers.unwrap();
    assert!(finished_before_fence);
    assert!(open_before_fence);
    assert!(closed_after_fence);
    assert_eq!(
        observed,
        Observation {
            target: None,
            follower_active: false,
            storage_replica: false,
            attempt_active: false,
            paused: false,
        }
    );
}
