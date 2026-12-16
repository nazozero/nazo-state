use nazo_state::ByteStore;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn atomic_expiration_borrows_existing_bytes_and_can_reject() {
    let db = ByteStore::new(1);
    let payload = vec![7; 1024];
    let address = payload.as_ptr() as usize;
    db.insert_bytes(b"alpha", payload);
    let future = Instant::now() + Duration::from_secs(3600);
    let old = db
        .try_update_expiration(b"alpha", |entry| {
            let e = entry.unwrap();
            assert_eq!(e.value.as_ptr() as usize, address);
            Ok::<_, ()>((Some(future), e.value.to_vec()))
        })
        .unwrap();
    assert_eq!(old, vec![7; 1024]);
    let rejected = db.try_update_expiration(b"alpha", |entry| {
        assert_eq!(entry.unwrap().expires_at, Some(future));
        Err::<(Option<Instant>, ()), _>("rejected")
    });
    assert_eq!(rejected, Err("rejected"));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: Result<(), ()> = db.try_update_expiration(b"alpha", |_| panic!("abort"));
        }))
        .is_err()
    );
    assert_eq!(db.expiration(b"alpha"), Some(Some(future)));
    for deadline in [None, Some(Instant::now())] {
        db.try_update_expiration(b"alpha", |entry| {
            assert_eq!(entry.unwrap().value.as_ptr() as usize, address);
            Ok::<_, ()>((deadline, ()))
        })
        .unwrap();
    }
    for key in [b"alpha".as_slice(), b"absent"] {
        assert_eq!(
            db.try_update_expiration(key, |entry| {
                assert!(entry.is_none());
                Ok::<_, ()>((Some(future), 123))
            }),
            Ok(123)
        );
        assert!(!db.contains_key(key));
    }
}

#[test]
fn stale_summaries_and_concurrent_renewal_preserve_the_replacement() {
    let db = ByteStore::new(1);
    let past = Instant::now();
    let near = past + Duration::from_secs(3600);
    let far = near + Duration::from_secs(3600);
    db.put(b"a", b"old", Some(past)).unwrap();
    assert!(!db.expire(b"a", Some(far)).unwrap());
    let value = vec![4; 4096];
    let address = value.as_ptr() as usize;
    assert!(db.insert_bytes(b"a", value).is_none());
    thread::scope(|s| {
        for p in 0..2 {
            let db = &db;
            s.spawn(move || {
                for i in 0..1000 {
                    let at = [Some(near), Some(far), None][(i + p) % 3];
                    assert!(db.expire(b"a", at).unwrap());
                }
            });
        }
        for _ in 0..2 {
            s.spawn(|| {
                for _ in 0..1000 {
                    assert_eq!(db.sweep_budget(1).removed, 0);
                    db.read(b"a", |v| {
                        let v = v.unwrap();
                        assert_eq!(v.as_ptr() as usize, address);
                        assert_eq!(v[0], 4);
                    });
                }
            });
        }
    });
    for at in [Some(far), Some(near), Some(far), None, None] {
        assert!(db.expire(b"a", at).unwrap());
        assert_eq!(db.expiration(b"a"), Some(at));
        db.read(b"a", |v| assert_eq!(v.unwrap().as_ptr() as usize, address));
    }
    assert_eq!(db.ttl(b"a"), Some(None));
    assert_eq!(db.resident_len(), 1);
}

#[test]
fn expiration_setter_waits_for_a_borrow_and_checks_liveness_after_admission() {
    let db = ByteStore::new(1);
    let observed = Instant::now();
    let deadline = observed + Duration::from_millis(100);
    db.put(b"k", b"v", Some(deadline)).unwrap();
    let (borrowed, acquired) = mpsc::channel();
    let (attempt, attempting) = mpsc::channel();
    let completed = AtomicUsize::new(0);
    thread::scope(|scope| {
        let db = &db;
        let completed = &completed;
        scope.spawn(move || {
            // A command's fixed observation keeps the initial borrow live even
            // if this thread is first scheduled after the deadline. The setter
            // must still wait for the guard and check the real clock afterward.
            db.read_entry_at(b"k", observed, |entry| {
                let value = entry.map(|entry| entry.value);
                assert_eq!(value, Some(&b"v"[..]));
                borrowed.send(()).unwrap();
                attempting.recv().unwrap();
                thread::sleep(
                    deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
                );
                assert_eq!(completed.load(Ordering::Acquire), 0);
                assert_eq!(value, Some(&b"v"[..]));
            })
        });
        acquired.recv().unwrap();
        scope.spawn(move || {
            attempt.send(()).unwrap();
            let renewed = db.expire(b"k", None).unwrap();
            completed.store(if renewed { 1 } else { 2 }, Ordering::Release);
        });
    });
    assert_eq!(completed.load(Ordering::Acquire), 2);
    assert!(!db.contains_key(b"k"));
}

#[test]
fn ttl_distinguishes_missing_permanent_live_and_elapsed_deadlines() {
    let db = ByteStore::new(4);
    assert_eq!(db.ttl(b"k"), None);
    assert!(!db.expire(b"k", None).unwrap());
    db.set(b"k", b"v");
    assert_eq!(db.ttl(b"k"), Some(None));
    let life = Duration::from_secs(120);
    assert!(db.expire(b"k", Some(Instant::now() + life)).unwrap());
    let remaining = db.ttl(b"k").flatten().unwrap();
    assert!(!remaining.is_zero() && remaining <= life);
    assert!(db.expire(b"k", None).unwrap());
    assert_eq!(db.ttl(b"k"), Some(None));
    assert!(db.expire(b"k", Some(Instant::now())).unwrap());
    assert!(!db.expire(b"k", None).unwrap());
    assert!(!db.expire(b"k", Some(Instant::now() + life)).unwrap());
    assert_eq!(db.ttl(b"k"), None);
    db.sweep_budget(usize::MAX);
    assert_eq!(db.resident_len(), 0);
}
