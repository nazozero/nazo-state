//! Common oracle: terminal revocation must close transport and notify even when
//! notification bookkeeping was poisoned. This uses only the existing revoke API.
use super::Follower;
use crate::session::{Session, Wake};
use std::{
    collections::HashSet,
    io::{self, Read},
    net::{Shutdown, TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Mutex, atomic::Ordering},
    time::Duration,
};

const SLOT: usize = 29;

#[derive(Clone, Copy)]
enum Case {
    Notification,
    SlotsEmpty,
    SlotsAlreadyReady,
    ClosedWakeReader,
}

fn poison<T>(lock: &Mutex<T>, edit: impl FnOnce(&mut T)) {
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let mut guard = lock.lock().unwrap();
            edit(&mut guard);
            panic!("test-only poison before terminal wake");
        }))
        .is_err()
    );
    assert!(lock.is_poisoned());
}

fn check(case: Case) {
    let notification_poisoned = matches!(case, Case::Notification | Case::ClosedWakeReader);
    let slots_poisoned = !matches!(case, Case::Notification);
    let already_ready = matches!(case, Case::SlotsAlreadyReady | Case::ClosedWakeReader);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let transport = TcpStream::connect(address).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    // This is a failure bound, not a timing assertion. Successful revocation
    // synchronously shuts down a real transport before the peer observes EOF.
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();

    let follower = Follower::default();
    // Session::drop sets closed. Keep it, the original transport and the
    // Record's transport clone alive through every assertion; dropping only
    // State.socket on an unwind must not manufacture EOF or closed=true.
    let session = Session::default();
    let client = session.record.clone();
    client.socket(&transport).unwrap();
    let (wake, mut reader) = Wake::pair_for_test().unwrap();
    client.bind_notification(&wake, SLOT);
    assert!(!client.closed.load(Ordering::Acquire));
    {
        let mut state = follower.state.lock().unwrap();
        state.epoch = 17;
        state.upstream = Some(address);
        state.replid = "a".repeat(40);
        state.offset = 123;
        state.db = 2;
        state.connected = true;
        state.client = Some(client.clone());
        state.socket = Some(transport.try_clone().unwrap());
    }
    follower.active.store(true, Ordering::Release);
    poison(&follower.apply, |_| {});
    poison(&follower.state, |_| {});
    if notification_poisoned {
        poison(client.notification_lock_for_test(), |_| {});
    }
    if slots_poisoned {
        poison(wake.slots_lock_for_test(), |slots| {
            if already_ready {
                // Model interruption after inserting this exact slot but
                // before writing its byte. Preserve another pending slot too.
                slots.extend([SLOT, SLOT + 1]);
            }
        });
    }
    let mut byte = [0; 1];
    assert_eq!(
        reader.read(&mut byte).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    let mut reader = Some(reader);
    if matches!(case, Case::ClosedWakeReader) {
        drop(reader.take());
    }

    let revoked = catch_unwind(AssertUnwindSafe(|| follower.revoke_receiver()));
    let closed_before_cleanup = client.closed.load(Ordering::Acquire);
    let peer_result = peer.read(&mut [0; 1]);
    let wake_result = reader.as_mut().map(|reader| reader.read(&mut byte));
    let slots = wake
        .slots_lock_for_test()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone();
    let state = follower
        .state
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let metadata = (
        state.epoch,
        state.upstream,
        state.replid.clone(),
        state.offset,
        state.db,
        state.connected,
        state.client.is_none(),
        state.socket.is_none(),
    );
    drop(state);
    // Clean up after recording the real observations, including the expected
    // parent failure. Session remains alive while the assertions run.
    let _ = transport.shutdown(Shutdown::Both);

    assert!(
        revoked.is_ok(),
        "terminal revocation panicked before completing cancellation"
    );
    assert!(closed_before_cleanup);
    assert_eq!(peer_result.unwrap(), 0, "upstream did not observe EOF");
    if let Some(result) = wake_result {
        assert_eq!(
            result.unwrap(),
            1,
            "terminal wake did not write a real byte"
        );
        assert_eq!(byte, [1]);
    }
    assert_eq!(
        slots,
        if already_ready {
            HashSet::from([SLOT, SLOT + 1])
        } else {
            HashSet::from([SLOT])
        }
    );
    assert_eq!(
        metadata,
        (18, Some(address), "a".repeat(40), 123, 2, false, true, true)
    );
    assert!(follower.active());
    assert!(follower.apply.is_poisoned() && follower.state.is_poisoned());
    assert_eq!(
        client.notification_lock_for_test().is_poisoned(),
        notification_poisoned
    );
    assert_eq!(wake.slots_lock_for_test().is_poisoned(), slots_poisoned);
    assert!(catch_unwind(AssertUnwindSafe(|| follower.configure(None))).is_err());
    if notification_poisoned {
        assert!(catch_unwind(AssertUnwindSafe(|| client.wake())).is_err());
    }
    if slots_poisoned {
        assert!(catch_unwind(AssertUnwindSafe(|| wake.ready(SLOT))).is_err());
    }
    drop(session);
}

#[test]
fn revoke_receiver_recovers_poisoned_notification() {
    check(Case::Notification);
}

#[test]
fn revoke_receiver_recovers_poisoned_wake_slots() {
    check(Case::SlotsEmpty);
}

#[test]
fn revoke_receiver_notifies_existing_slot_without_a_byte() {
    check(Case::SlotsAlreadyReady);
}

#[test]
fn revoke_receiver_tolerates_a_closed_wake_reader() {
    check(Case::ClosedWakeReader);
}
