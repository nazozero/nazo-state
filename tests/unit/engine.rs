use super::*;

#[test]
fn concurrent_raw_and_typed_opens_share_a_collection() {
    let db = NazoState::new();
    let gate = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for i in 0..4u64 {
            let db = &db;
            let gate = &gate;
            scope.spawn(move || {
                gate.wait();
                if i % 2 == 0 {
                    db.collection::<u64, u64>("ids").set(&i, &i).unwrap();
                } else {
                    db.bytes("ids").set(&i.to_le_bytes(), &i.to_le_bytes());
                }
            });
        }
    });
    let ids = db.collection::<u64, u64>("ids");
    let raw = db.bytes("ids");
    assert!(std::ptr::eq(ids.raw(), Arc::as_ptr(&raw)));
    for i in 0..4u64 {
        assert_eq!(ids.read(&i, |v| v).unwrap(), Some(i));
    }
    assert!(!db.bytes("other").contains_key(&0u64.to_le_bytes()));
    drop(db);
    assert_eq!(ids.read(&3, |v| v).unwrap(), Some(3));
}

#[test]
fn a_conflicting_typed_open_preserves_the_original_collection() {
    let db = NazoState::new();
    db.bytes("ids").set(&1u64.to_le_bytes(), b"one");
    let ids = db.collection::<u64, str>("ids");
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            db.collection::<u64, u32>("ids");
        }))
        .is_err()
    );
    assert!(ids.read(&1, |v| v == Some("one")).unwrap());
}
