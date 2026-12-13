//! A failed SAVE may resume admission; an intervening malformed control may not.
use super::*;
use crate::{memory::Memory, session::Session};

fn args<R>(parts: &[&[u8]], run: impl FnOnce(Args<'_>) -> R) -> R {
    let mut wire = format!("*{}\r\n", parts.len()).into_bytes();
    for part in parts {
        resp::bulk(&mut wire, Some(part));
    }
    let mut decoder = resp::Decoder::default();
    assert!(matches!(
        decoder.parse(&wire).unwrap(),
        Some(resp::Frame::Command(_))
    ));
    run(decoder.command(&wire))
}

fn retains_finishing(parts: &[&[u8]]) {
    let registry = Registry::default();
    let session = Session::default();
    let record = &session.record;
    registry.register(record);
    let db = Memory::new(1);
    registry.shutdown_request(17);
    registry.shutdown_quiesce(&db, 17, true);

    args(parts, |args| {
        let barrier = session.pause_barrier(args);
        assert!(barrier != Barrier::None);
        assert!(session.pause_classification(args).is_none());
        let admitted = registry.admit_command(record, barrier, interrupt(args), || {
            session.pause_classification(args)
        });
        let rejected = match admitted {
            Admission::Blocked(mut wait) => {
                assert!(!wait.poll());
                assert!(wait.deadline().is_none());
                true
            }
            other => {
                drop(other);
                false
            }
        };
        // Drop an incorrectly admitted Exclusive before checking the gate.
        // Its original Drop is the source of the unwanted reopening.
        assert!(registry.pause.transition.load(Ordering::SeqCst));
        assert!(
            rejected,
            "malformed control took the finishing owner's gate"
        );
    });

    // The actual shutdown owner can still roll back a failed SAVE. The same
    // malformed request then enters its handler to produce the usual error.
    registry.shutdown_resume(&db, 17, true);
    assert!(!registry.pause.transition.load(Ordering::SeqCst));
    args(parts, |args| {
        assert!(matches!(
            registry.admit_command(record, session.pause_barrier(args), interrupt(args), || {
                session.pause_classification(args)
            }),
            Admission::Exclusive { .. }
        ));
    });
    for writes in [false, true] {
        assert!(matches!(
            registry.admit(record, false, false, || Some(writes)),
            Admission::Active { .. }
        ));
    }
}

#[test]
fn malformed_pause_cannot_reopen_finishing_shutdown() {
    retains_finishing(&[b"CLIENT", b"PAUSE"]);
}

#[test]
fn malformed_unpause_cannot_reopen_finishing_shutdown() {
    retains_finishing(&[b"CLIENT", b"UNPAUSE", b"extra"]);
}

#[test]
#[cfg(feature = "replication")]
fn malformed_role_change_cannot_reopen_finishing_shutdown() {
    retains_finishing(&[b"REPLICAOF"]);
}

#[test]
#[cfg(feature = "lua")]
fn malformed_script_cannot_reopen_finishing_shutdown() {
    retains_finishing(&[b"EVAL"]);
}
