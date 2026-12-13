//! Check ownership on normal completion, cancellation and callback unwind.
use super::*;

#[test]
fn pending_read_releases_owners_on_every_exit() {
    for exit in 0..4 {
        let hub = Arc::new(Hub::default());
        let key: Key = Arc::from(b"pending-owner".as_slice());
        hub.state
            .lock()
            .unwrap()
            .clients
            .insert(7, Client::default());
        let pending = hub.begin_read(7, vec![key.clone()]);
        assert_eq!(Arc::strong_count(&hub), 2);
        assert_eq!(hub.state.lock().unwrap().keys[&key].pending.len(), 1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let owned = pending;
            match exit {
                0 => owned.finish(true),
                1 => owned.finish(false),
                2 => drop(owned),
                _ => panic!("read body unwind"),
            }
        }));
        assert_eq!(result.is_err(), exit == 3);
        assert_eq!(Arc::strong_count(&hub), 1);
        let state = hub.state.lock().unwrap();
        if exit == 0 {
            let slot = &state.keys[&key];
            assert!(slot.pending.is_empty());
            assert_eq!(slot.clients.iter().copied().collect::<Vec<_>>(), [7]);
        } else {
            assert!(state.keys.is_empty());
        }
        drop(state);
        drop(hub);
        assert_eq!(Arc::strong_count(&key), 1);
    }
}

#[test]
fn failed_read_completion_transfers_ownership_before_callback() {
    let hub = Arc::new(Hub::default());
    let key: Key = Arc::from(b"callback-owner".as_slice());
    hub.state
        .lock()
        .unwrap()
        .clients
        .insert(8, Client::default());
    let pending = hub.begin_read(8, vec![key.clone()]);
    let poison = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _state = hub.state.lock().unwrap();
        panic!("end_read lock fault");
    }));
    assert!(poison.is_err());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pending.finish(true);
    }));
    assert!(result.is_err());
    // A second callback from guard Drop would panic during unwind and abort.
    assert_eq!(Arc::strong_count(&hub), 1);
    drop(hub);
    assert_eq!(Arc::strong_count(&key), 1);
}

#[test]
fn staged_read_preserves_events_and_releases_discarded_keys() {
    for exit in 0..5 {
        let hub = Arc::new(Hub::default());
        hub.registered.store(true, Ordering::Release);
        let record = Record::new(9);
        let scope = hub.enter(&record, true);
        let atomic = atomic();
        let wire = b"*2\r\n$3\r\nGET\r\n$6\r\nstaged\r\n";
        let mut decoder = resp::Decoder::default();
        assert!(decoder.parse(wire).unwrap().is_some());
        let pending = read(decoder.command(wire), true);
        // This coercion works with both the original field and its owner wrapper.
        let state: &Reading = &pending.0;
        let Reading::Staged(keys, _) = state else {
            panic!("expected a staged read");
        };
        let key = Arc::downgrade(&keys[0]);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let owned = pending;
            match exit {
                0 => owned.finish(true),
                1 => owned.finish(false),
                2 => drop(owned),
                3 => panic!("staged body unwind"),
                _ => CURRENT.with_borrow_mut(|_| owned.finish(true)),
            }
        }));
        assert_eq!(result.is_err(), exit >= 3);
        CURRENT.with_borrow(|current| {
            let log = current.as_ref().unwrap().atomic.as_ref().unwrap();
            assert_eq!(log.events.len(), usize::from(exit == 0));
            if exit == 0 {
                assert!(
                    matches!(&log.events[0], Event::Read(keys) if keys[0].as_ref() == b"staged")
                );
            }
        });
        assert_eq!(key.upgrade().is_some(), exit == 0);
        drop(atomic);
        drop(scope);
        assert!(key.upgrade().is_none());
        assert!(CURRENT.with_borrow(Option::is_none));
        assert_eq!(Arc::strong_count(&hub), 1);
        assert_eq!(Arc::strong_count(&record), 1);
    }
}
