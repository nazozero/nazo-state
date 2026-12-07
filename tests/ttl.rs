use nazo_state::{Change, Store};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

// Deliberately neither Clone nor Copy: changing a deadline must preserve this
// owner and its allocation, including when an old summary triggers a sweep.
struct Native {
    id: u64,
    bytes: Vec<u8>,
    drops: Arc<AtomicUsize>,
}

impl Native {
    fn new(id: u64, drops: &Arc<AtomicUsize>) -> Self {
        Self {
            id,
            bytes: vec![id as u8; 1024],
            drops: Arc::clone(drops),
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn identity(store: &Store<String, Native>) -> (usize, usize, u64, Option<Instant>) {
    store.update(String::from("alpha"), |entry| {
        let entry = entry.unwrap();
        (
            Change::Keep,
            (
                entry.value as *const Native as usize,
                entry.value.bytes.as_ptr() as usize,
                entry.value.id,
                entry.expires_at,
            ),
        )
    })
}

#[test]
fn atomic_expiration_callback_borrows_the_native_owner_and_can_reject() {
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::with_shards(0, 1);
    store.insert(String::from("alpha"), Native::new(7, &drops));
    let original = identity(&store);
    let future = Instant::now() + Duration::from_secs(3600);

    let bytes = store
        .try_update_expiration("alpha", |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.expires_at, None);
            assert_eq!(entry.value as *const Native as usize, original.0);
            Ok::<_, ()>((Some(future), entry.value.bytes.clone()))
        })
        .unwrap();
    assert_eq!(bytes, vec![7; 1024]);
    let rejected = store.try_update_expiration("alpha", |entry| {
        assert_eq!(entry.unwrap().expires_at, Some(future));
        Err::<(Option<Instant>, ()), _>("rejected")
    });
    assert_eq!(rejected, Err("rejected"));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: Result<(), ()> = store.try_update_expiration("alpha", |_| panic!("rejected"));
        }))
        .is_err()
    );
    assert_eq!(identity(&store), (original.0, original.1, 7, Some(future)));

    for deadline in [None, Some(Instant::now())] {
        store
            .try_update_expiration("alpha", |entry| {
                assert_eq!(entry.unwrap().value.bytes.as_ptr() as usize, original.1);
                Ok::<_, ()>((deadline, ()))
            })
            .unwrap();
    }
    for key in ["alpha", "absent"] {
        let returned = store.try_update_expiration(key, |entry| {
            assert!(entry.is_none());
            Ok::<_, ()>((Some(future), 123))
        });
        assert_eq!(returned, Ok(123));
        assert!(store.read(key, |v| v.is_none()));
    }
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(store.sweep(1).removed, 1);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}

#[test]
fn renewal_and_cancellation_preserve_non_clone_owner_and_native_address() {
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::with_shards(4, 1);
    store.insert(String::from("alpha"), Native::new(7, &drops));
    let original = identity(&store);
    let now = Instant::now();
    let short = now + Duration::from_secs(3600);
    let long = now + Duration::from_secs(7200);

    // Borrowed str queries exercise the same identity rules as reads/removes.
    for deadline in [Some(long), Some(short), Some(long), None, None] {
        assert!(store.set_expiration("alpha", deadline));
        let observed = identity(&store);
        assert_eq!(observed.0, original.0);
        assert_eq!(observed.1, original.1);
        assert_eq!(observed.2, original.2);
        assert_eq!(observed.3, deadline);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
    }
    assert!(!store.set_expiration("missing", Some(long)));
    assert!(!store.set_expiration("missing", None));
    assert_eq!(store.resident_len(), 1);
    drop(store);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}

#[test]
fn setting_an_elapsed_deadline_expires_live_state_but_cannot_revive_it() {
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::with_shards(1, 1);
    store.insert(String::from("alpha"), Native::new(11, &drops));
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);

    // True describes the live record observed by the setter, not post-call life.
    assert!(store.set_expiration("alpha", Some(past)));
    assert!(store.read("alpha", |value| value.is_none()));
    assert_eq!(store.resident_len(), 1);
    assert!(!store.set_expiration("alpha", None));
    assert!(!store.set_expiration("alpha", Some(future)));
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(store.sweep(1).removed, 1);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    assert!(!store.set_expiration("alpha", Some(future)));
}

#[test]
fn stale_expiration_summary_cannot_delete_a_replacement_incarnation() {
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::with_shards(1, 1);
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    store.insert_until(String::from("alpha"), Native::new(1, &drops), past);
    assert!(!store.set_expiration("alpha", Some(future)));

    // Replacement is the operation that creates a new live incarnation.
    assert!(
        store
            .insert(String::from("alpha"), Native::new(2, &drops))
            .is_none()
    );
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    let original = identity(&store);
    assert!(store.set_expiration("alpha", Some(future)));
    let swept = store.sweep(1);
    assert_eq!(swept.removed, 0);
    let current = identity(&store);
    assert_eq!(
        (current.0, current.1, current.2),
        (original.0, original.1, 2)
    );
    assert_eq!(current.3, Some(future));
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
}

#[test]
fn concurrent_renewal_cancel_and_sweep_preserve_the_live_native_incarnation() {
    let drops = Arc::new(AtomicUsize::new(0));
    let store = Store::with_shards(1, 1);
    let past = Instant::now() - Duration::from_secs(1);
    let short = Instant::now() + Duration::from_secs(3600);
    let long = short + Duration::from_secs(3600);
    // Seed a conservative overdue summary, then replace the old incarnation.
    store.insert_until(String::from("alpha"), Native::new(3, &drops), past);
    store.insert(String::from("alpha"), Native::new(4, &drops));
    let original = identity(&store);

    std::thread::scope(|scope| {
        for phase in 0..2 {
            let state = &store;
            scope.spawn(move || {
                for round in 0..1000 {
                    let deadline = match (round + phase) % 3 {
                        0 => Some(short),
                        1 => Some(long),
                        _ => None,
                    };
                    assert!(state.set_expiration("alpha", deadline));
                }
            });
        }
        for _ in 0..2 {
            let state = &store;
            scope.spawn(move || {
                for _ in 0..1000 {
                    assert_eq!(state.sweep(1).removed, 0);
                    assert_eq!(state.read("alpha", |v| v.map(|v| v.id)), Some(4));
                }
            });
        }
    });
    assert!(store.set_expiration("alpha", None));
    let current = identity(&store);
    assert_eq!(
        (current.0, current.1, current.2),
        (original.0, original.1, 4)
    );
    assert_eq!(current.3, None);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    drop(store);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
}

#[test]
fn expiration_setter_waits_for_a_borrow_and_checks_liveness_after_admission() {
    use std::sync::mpsc;

    let store = Store::with_shards(1, 1);
    let deadline = Instant::now() + Duration::from_millis(200);
    store.insert_until(1, 7u64, deadline);
    let (borrowed_tx, borrowed_rx) = mpsc::channel();
    let (attempt_tx, attempt_rx) = mpsc::channel();
    let completed = AtomicUsize::new(0);

    std::thread::scope(|scope| {
        let state = &store;
        let result = &completed;
        scope.spawn(move || {
            state.read(&1, |value| {
                assert_eq!(value, Some(&7));
                borrowed_tx.send(()).unwrap();
                attempt_rx.recv().unwrap();
                while Instant::now() <= deadline {
                    std::thread::yield_now();
                }
                assert_eq!(result.load(Ordering::Acquire), 0);
                assert_eq!(value, Some(&7));
            });
        });
        borrowed_rx.recv().unwrap();
        let state = &store;
        let result = &completed;
        scope.spawn(move || {
            attempt_tx.send(()).unwrap();
            let renewed = state.set_expiration(&1, None);
            result.store(if renewed { 1 } else { 2 }, Ordering::Release);
        });
    });
    assert_eq!(completed.load(Ordering::Acquire), 2);
    assert_eq!(store.read(&1, |v| v.copied()), None);
}

#[test]
fn borrowed_ttl_preserves_native_values_and_distinguishes_all_deadlines() {
    struct Token;
    let store = nazo_state::Store::new();
    store.insert(String::from("k"), Token);
    assert_eq!(store.ttl("absent"), None);
    assert_eq!(store.ttl("k"), Some(None));
    let future = std::time::Instant::now() + std::time::Duration::from_secs(120);
    assert!(store.set_expiration("k", Some(future)));
    let remaining = store.ttl("k").flatten().unwrap();
    assert!(!remaining.is_zero() && remaining <= std::time::Duration::from_secs(120));
    assert!(store.set_expiration("k", None));
    assert_eq!(store.ttl("k"), Some(None));
    let soon = Instant::now() + Duration::from_millis(2);
    store.insert_until(String::from("past"), Token, soon);
    while let Some(remaining) = soon.checked_duration_since(Instant::now()) {
        std::thread::sleep(remaining);
    }
    assert_eq!(store.ttl("past"), None);
    assert!(store.remove("k").is_some());
}
