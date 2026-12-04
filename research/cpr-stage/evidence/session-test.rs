#![cfg(all(feature = "persistence", target_os = "linux"))]
//! Copy to tests/session_progress.rs in the SnapshotStore experimental tree.
//! Run: cargo test --release --features persistence --test session_progress
//!
//! Explicit application adaptation: each known session has its own durable key,
//! and the session counter plus both balances are changed in one native transaction.
//! Requests and their original cross-session dependency order must be retained by
//! the caller. A successfully saved image contains the counters and business state.
//! This establishes exactly-once *stored balance effects* when that ordered log is
//! replayed; it does not provide exactly-once external effects or durable requests.
//! This test implements no FASTER CPR epoch, asynchronous protocol, or auto-session API.

use nazo_state::{Change, SnapshotStore};
use std::{
    cell::Cell,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

const LEFT: u64 = 1;
const RIGHT: u64 = 2;
const SESSION_A: u64 = 101;
const SESSION_B: u64 = 102;
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-session-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Applied,
    Duplicate,
    Gap,
    Insufficient,
}

// The callback is invoked only when seq is exactly the next sequence. It computes
// staged in-store changes, not an external effect. No session may skip a number.
fn apply<F>(db: &SnapshotStore<u64, u64>, session: u64, seq: u64, business: F) -> Outcome
where
    F: FnOnce(u64, u64) -> Option<(u64, u64)>,
{
    assert!(session == SESSION_A || session == SESSION_B);
    db.state()
        .transaction([session, LEFT, RIGHT], |entries| {
            let prev = *entries[0].expect("known session initialized").value;
            if seq <= prev {
                return (
                    [Change::Keep, Change::Keep, Change::Keep],
                    Outcome::Duplicate,
                );
            }
            if prev.checked_add(1) != Some(seq) {
                return ([Change::Keep, Change::Keep, Change::Keep], Outcome::Gap);
            }
            let left = *entries[1].expect("left initialized").value;
            let right = *entries[2].expect("right initialized").value;
            match business(left, right) {
                Some((l, r)) => (
                    [Change::set(seq), Change::set(l), Change::set(r)],
                    Outcome::Applied,
                ),
                None => (
                    [Change::Keep, Change::Keep, Change::Keep],
                    Outcome::Insufficient,
                ),
            }
        })
        .unwrap()
}
#[derive(Clone, Copy)]
struct Request {
    session: u64,
    seq: u64,
    left_to_right: bool,
    amount: u64,
}
fn transfer(request: Request, calls: &Cell<usize>, l: u64, r: u64) -> Option<(u64, u64)> {
    calls.set(calls.get() + 1);
    if request.left_to_right {
        Some((
            l.checked_sub(request.amount)?,
            r.checked_add(request.amount)?,
        ))
    } else {
        Some((
            l.checked_add(request.amount)?,
            r.checked_sub(request.amount)?,
        ))
    }
}
fn get(db: &SnapshotStore<u64, u64>, key: u64) -> u64 {
    db.state().read(&key, |v| *v.unwrap())
}
fn state(db: &SnapshotStore<u64, u64>) -> (u64, u64, u64, u64) {
    (
        get(db, SESSION_A),
        get(db, SESSION_B),
        get(db, LEFT),
        get(db, RIGHT),
    )
}

#[test]
fn known_sessions_replay_ordered_suffix_once_in_store() {
    let dir = Directory::new();
    let db = SnapshotStore::<u64, u64>::open_with_shards(&dir.0, 8).unwrap();
    for (k, v) in [(SESSION_A, 0), (SESSION_B, 0), (LEFT, 100), (RIGHT, 0)] {
        db.state().insert(k, v);
    }
    let log = [
        Request {
            session: SESSION_A,
            seq: 1,
            left_to_right: true,
            amount: 60,
        },
        Request {
            session: SESSION_B,
            seq: 1,
            left_to_right: false,
            amount: 15,
        },
        Request {
            session: SESSION_A,
            seq: 2,
            left_to_right: true,
            amount: 40,
        },
        // B2 supplies A3; B3 follows A3 in its own session.
        Request {
            session: SESSION_B,
            seq: 2,
            left_to_right: false,
            amount: 30,
        },
        Request {
            session: SESSION_A,
            seq: 3,
            left_to_right: true,
            amount: 45,
        },
        Request {
            session: SESSION_B,
            seq: 3,
            left_to_right: false,
            amount: 20,
        },
    ];
    let calls = Cell::new(0);
    for req in &log[..3] {
        assert_eq!(
            apply(&db, req.session, req.seq, |l, r| transfer(
                *req, &calls, l, r
            )),
            Outcome::Applied
        );
    }
    assert_eq!(state(&db), (2, 1, 15, 85));
    db.save().unwrap();
    for req in &log[3..] {
        assert_eq!(
            apply(&db, req.session, req.seq, |l, r| transfer(
                *req, &calls, l, r
            )),
            Outcome::Applied
        );
    }
    assert_eq!(state(&db), (3, 3, 20, 80));
    assert_eq!(calls.get(), 6);
    drop(db); // The unsaved suffix is intentionally lost, as after process loss.

    let db = SnapshotStore::<u64, u64>::open_with_shards(&dir.0, 8).unwrap();
    assert_eq!(state(&db), (2, 1, 15, 85));
    let replay_calls = Cell::new(0);
    // Replaying A3 before B2 fails due to its actual balance dependency and
    // advances neither its session nor either account.
    let a3 = log[4];
    assert_eq!(
        apply(&db, a3.session, a3.seq, |l, r| transfer(
            a3,
            &replay_calls,
            l,
            r
        )),
        Outcome::Insufficient
    );
    assert_eq!(state(&db), (2, 1, 15, 85));
    replay_calls.set(0);
    // A skipped sequence is rejected without executing the business callback.
    assert_eq!(
        apply(&db, SESSION_B, 3, |_, _| panic!("gap ran business")),
        Outcome::Gap
    );
    // The retained original ordered request log can include already-saved requests.
    let outcomes: Vec<_> = log
        .iter()
        .map(|&req| {
            apply(&db, req.session, req.seq, |l, r| {
                transfer(req, &replay_calls, l, r)
            })
        })
        .collect();
    assert_eq!(
        outcomes,
        [
            Outcome::Duplicate,
            Outcome::Duplicate,
            Outcome::Duplicate,
            Outcome::Applied,
            Outcome::Applied,
            Outcome::Applied
        ]
    );
    assert_eq!(replay_calls.get(), 3);
    assert_eq!(state(&db), (3, 3, 20, 80));
    assert_eq!(get(&db, LEFT) + get(&db, RIGHT), 100);
    assert_eq!(
        apply(&db, SESSION_A, 3, |_, _| panic!("duplicate ran business")),
        Outcome::Duplicate
    );
    db.save().unwrap();
    drop(db);
    let reopened = SnapshotStore::<u64, u64>::open_with_shards(&dir.0, 8).unwrap();
    assert_eq!(state(&reopened), (3, 3, 20, 80));
}
