use nazo_physics_lab::{Change, NEVER, inbox::InboxSlots};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Barrier, mpsc};
use std::time::Duration;

fn make<V>(eager: bool, n: usize) -> InboxSlots<V> {
    if eager {
        InboxSlots::new_eager(n)
    } else {
        InboxSlots::new(n)
    }
}

macro_rules! both_modes {
    ($lazy:ident, $eager:ident, $case:ident) => {
        #[test]
        fn $lazy() {
            $case(false);
        }
        #[test]
        fn $eager() {
            $case(true);
        }
    };
}

both_modes!(
    exact_boundaries_long_jumps_reuse_and_infinity,
    eager_exact_boundaries_long_jumps_reuse_and_infinity,
    exact_boundaries_long_jumps_reuse_and_infinity_case
);
both_modes!(
    expired_replacement_returns_none_and_invalid_deadline_preserves_old_state,
    eager_expired_replacement_returns_none_and_invalid_deadline_preserves_old_state,
    expired_replacement_returns_none_and_invalid_deadline_preserves_old_state_case
);
both_modes!(
    once_only_callback_panic_keeps_state_usable,
    eager_once_only_callback_panic_keeps_state_usable,
    once_only_callback_panic_keeps_state_usable_case
);
both_modes!(
    non_clone_native_value_retains_ownership_and_payload_address,
    eager_non_clone_native_value_retains_ownership_and_payload_address,
    non_clone_native_value_retains_ownership_and_payload_address_case
);
both_modes!(
    all_retired_value_paths_drop_after_slot_and_maintenance_unlock,
    eager_all_retired_value_paths_drop_after_slot_and_maintenance_unlock,
    all_retired_value_paths_drop_after_slot_and_maintenance_unlock_case
);
both_modes!(
    serialized_operations_match_exact_slot_oracle,
    eager_serialized_operations_match_exact_slot_oracle,
    serialized_operations_match_exact_slot_oracle_case
);
both_modes!(
    concurrent_callbacks_and_cleanup_preserve_once_only_effects,
    eager_concurrent_callbacks_and_cleanup_preserve_once_only_effects,
    concurrent_callbacks_and_cleanup_preserve_once_only_effects_case
);
both_modes!(
    renewal_does_not_accumulate_timer_nodes,
    eager_renewal_does_not_accumulate_timer_nodes,
    renewal_does_not_accumulate_timer_nodes_case
);

fn exact_boundaries_long_jumps_reuse_and_infinity_case(eager: bool) {
    let store = make(eager, 3);
    assert_eq!(store.len(), 3);
    assert!(!store.is_empty());
    store.set_at(0, 0, 7, Some(10));
    store.set_at(1, 0, 8, Some(NEVER - 1));
    store.set_at(2, 0, 9, None);
    assert_eq!(store.read_at(0, 9, |value| value.copied()), Some(7));
    assert_eq!(store.read_at(0, 10, |value| value.copied()), None);
    assert!(!store.renew_at(0, 10, Some(100)));
    assert_eq!(store.sweep_at(10).removed, 1);
    assert_eq!(store.set_at(0, 10, 11, Some(12)), None);
    assert_eq!(store.take_at(0, 11), Some(11));
    store.set_at(0, 11, 12, None);
    assert_eq!(store.sweep_at(NEVER - 1).removed, 1);
    assert_eq!(store.sweep_at(NEVER).removed, 0);
    assert_eq!(store.read_at(0, NEVER, |value| value.copied()), Some(12));
    assert_eq!(store.read_at(2, NEVER, |value| value.copied()), Some(9));
    assert_eq!(store.take_at(1, NEVER), None);
    let empty = make::<u8>(eager, 0);
    assert!(empty.is_empty());
    assert_eq!(empty.sweep_at(NEVER).removed, 0);
}

fn expired_replacement_returns_none_and_invalid_deadline_preserves_old_state_case(eager: bool) {
    let store = make(eager, 1);
    store.set_at(0, 0, 3, Some(2));
    assert_eq!(store.set_at(0, 2, 4, None), None);
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            store.set_at(0, 2, 5, Some(NEVER));
        }))
        .is_err()
    );
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            store.update_at(0, 2, |_| (Change::Put(6, Some(NEVER)), ()));
        }))
        .is_err()
    );
    assert_eq!(store.read_at(0, 2, |value| value.copied()), Some(4));
    assert!(store.renew_at(0, 2, Some(3)));
    assert_eq!(store.sweep_at(3).removed, 1);
}

fn once_only_callback_panic_keeps_state_usable_case(eager: bool) {
    let store = make(eager, 1);
    let calls = AtomicUsize::new(0);
    store.set_at(0, 0, 10, Some(100));
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            store.update_at(0, 0, |record| -> (Change<i32>, ()) {
                assert_eq!(record.unwrap().value, 10);
                calls.fetch_add(1, SeqCst);
                panic!("intentional callback failure");
            });
        }))
        .is_err()
    );
    assert_eq!(calls.load(SeqCst), 1);
    assert_eq!(store.read_at(0, 0, |value| value.copied()), Some(10));
    let returned = store.update_at(0, 0, |record| {
        calls.fetch_add(1, SeqCst);
        let record = record.unwrap();
        (Change::Put(record.value + 1, record.deadline), record.value)
    });
    assert_eq!(returned, 10);
    assert_eq!(calls.load(SeqCst), 2);
    assert_eq!(store.sweep_at(100).removed, 1);
    assert_eq!(store.take_at(0, 100), None);
}

fn non_clone_native_value_retains_ownership_and_payload_address_case(eager: bool) {
    struct Native {
        data: Box<[u8]>,
        drops: Arc<AtomicUsize>,
    }
    impl Drop for Native {
        fn drop(&mut self) {
            self.drops.fetch_add(1, SeqCst);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let value = Native {
        data: vec![7; 1024].into_boxed_slice(),
        drops: Arc::clone(&drops),
    };
    let ptr = value.data.as_ptr();
    let store = make(eager, 1);
    assert!(store.set_at(0, 0, value, Some(10)).is_none());
    assert!(store.renew_at(0, 0, Some(100)));
    store.read_at(0, 10, |value| assert_eq!(value.unwrap().data.as_ptr(), ptr));
    assert_eq!(store.sweep_at(10).removed, 0);
    let owned = store.take_at(0, 10).unwrap();
    assert_eq!(owned.data.as_ptr(), ptr);
    assert_eq!(drops.load(SeqCst), 0);
    drop(owned);
    assert_eq!(drops.load(SeqCst), 1);
}

fn all_retired_value_paths_drop_after_slot_and_maintenance_unlock_case(eager: bool) {
    struct BlockingDrop {
        gate: Option<(Arc<Barrier>, Arc<Barrier>)>,
    }
    impl Drop for BlockingDrop {
        fn drop(&mut self) {
            if let Some((entered, release)) = &self.gate {
                entered.wait();
                release.wait();
            }
        }
    }
    for path in 0..4 {
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let store = make(eager, 1);
        store.set_at(
            0,
            0,
            BlockingDrop {
                gate: Some((Arc::clone(&entered), Arc::clone(&release))),
            },
            Some(1),
        );
        std::thread::scope(|scope| {
            scope.spawn(|| match path {
                0 => {
                    assert!(
                        store
                            .set_at(0, 2, BlockingDrop { gate: None }, None)
                            .is_none()
                    );
                }
                1 => assert!(store.take_at(0, 2).is_none()),
                2 => store.update_at(0, 2, |_| {
                    (Change::Put(BlockingDrop { gate: None }, None), ())
                }),
                _ => assert_eq!(store.sweep_at(2).removed, 1),
            });
            entered.wait();
            let (done_tx, done_rx) = mpsc::channel();
            let store = &store;
            scope.spawn(move || {
                store.read_at(0, 2, |_| ());
                store.sweep_at(2);
                done_tx.send(()).unwrap();
            });
            // The timeout is only a deadlock detector. Barrier ordering establishes
            // the blocked-destructor interval; no model correctness uses timing.
            let unlocked = done_rx.recv_timeout(Duration::from_secs(2)).is_ok();
            release.wait();
            assert!(unlocked, "retired Drop retained a lock on path {path}");
        });
    }
}

fn serialized_operations_match_exact_slot_oracle_case(eager: bool) {
    let n = 70;
    let store = make(eager, n);
    let mut model: Vec<Option<(u64, Option<u64>)>> = vec![None; n];
    let mut random = 0x91ad_bc25_9e8f_7135_u64;
    let mut now = 0;
    for step in 0..20_000 {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        let slot = (random % n as u64) as usize;
        let deadline = match (random >> 9) & 7 {
            0 => None,
            1 => Some(now),
            _ => Some(now + ((random >> 20) & 127)),
        };
        match (random >> 16) % 7 {
            0 => {
                let expected = model[slot]
                    .replace((random, deadline))
                    .filter(|(_, d)| d.is_none_or(|d| d > now))
                    .map(|(value, _)| value);
                assert_eq!(store.set_at(slot, now, random, deadline), expected);
            }
            1 => {
                let expected = model[slot]
                    .take()
                    .filter(|(_, d)| d.is_none_or(|d| d > now))
                    .map(|(value, _)| value);
                assert_eq!(store.take_at(slot, now), expected);
            }
            2 => {
                let live = model[slot].is_some_and(|(_, d)| d.is_none_or(|d| d > now));
                assert_eq!(store.renew_at(slot, now, deadline), live);
                if live {
                    model[slot].as_mut().unwrap().1 = deadline;
                }
            }
            3 => {
                let old = model[slot].filter(|(_, d)| d.is_none_or(|d| d > now));
                let observed = store.update_at(slot, now, |record| {
                    let old = record.map(|record| (record.value, record.deadline));
                    (Change::Put(random, deadline), old)
                });
                assert_eq!(observed, old);
                model[slot] = Some((random, deadline));
            }
            4 => now += (random >> 32) & 15,
            5 => {
                let mut expired = 0;
                for value in &mut model {
                    if value.is_some_and(|(_, d)| d.is_some_and(|d| d <= now)) {
                        *value = None;
                        expired += 1;
                    }
                }
                assert_eq!(store.sweep_at(now).removed, expired);
            }
            _ => {
                let expected = model[slot]
                    .filter(|(_, d)| d.is_none_or(|d| d > now))
                    .map(|(value, _)| value);
                assert_eq!(store.read_at(slot, now, |v| v.copied()), expected);
            }
        }
        if step % 101 == 0 {
            for (slot, expected) in model.iter().enumerate() {
                let expected = expected
                    .filter(|(_, d)| d.is_none_or(|d| d > now))
                    .map(|(value, _)| value);
                assert_eq!(store.read_at(slot, now, |v| v.copied()), expected);
            }
        }
    }
    let expected = model
        .iter()
        .filter(|value| value.is_some_and(|(_, deadline)| deadline.is_some()))
        .count();
    assert_eq!(store.sweep_at(NEVER).removed, expected);
}

fn concurrent_callbacks_and_cleanup_preserve_once_only_effects_case(eager: bool) {
    let store = make(eager, 1);
    store.set_at(0, 0, 0_usize, Some(1));
    let calls = AtomicUsize::new(0);
    let start = Barrier::new(5);
    std::thread::scope(|scope| {
        for worker in 0..4 {
            let store = &store;
            let calls = &calls;
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for i in 0..1000 {
                    store.update_at(0, 0, |record| {
                        calls.fetch_add(1, SeqCst);
                        let value = record.unwrap().value;
                        let deadline = 1 + ((i * 17 + worker) % 127) as u64;
                        (Change::Put(value + 1, Some(deadline)), ())
                    });
                }
            });
        }
        start.wait();
        for _ in 0..1000 {
            assert_eq!(store.sweep_at(0).removed, 0);
        }
    });
    assert_eq!(calls.load(SeqCst), 4000);
    assert_eq!(store.read_at(0, 0, |v| v.copied()), Some(4000));
    assert!(store.renew_at(0, 0, Some(1)));
    assert_eq!(store.sweep_at(1).removed, 1);
}

fn renewal_does_not_accumulate_timer_nodes_case(eager: bool) {
    let store = make(eager, 65);
    for slot in 0..65 {
        store.set_at(slot, 0, slot, Some(1));
    }
    let metadata = store.metadata_bytes();
    let layout = store.layout_bytes();
    assert!(layout >= metadata);
    for round in 0..1000 {
        let slot = round % 65;
        assert!(store.renew_at(slot, 0, Some(1 + round as u64)));
        if round % 7 == 0 {
            assert_eq!(store.sweep_at(0).removed, 0);
        }
    }
    assert_eq!(store.metadata_bytes(), metadata);
    assert_eq!(store.layout_bytes(), layout);
    assert_eq!(store.sweep_at(NEVER).removed, 65);
    assert_eq!(store.metadata_bytes(), metadata);
}
