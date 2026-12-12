#[test]
fn h_read_only_its_own_ticket() {
    let hub = Arc::new(Hub::default());
    let key: Key = Arc::from(b"k".as_slice());
    let client = configured(&hub, 7, 0);
    let begin = || hub.begin_read(client.id, vec![key.clone()]);
    let pending = || hub.state.lock().unwrap().keys.get(&key)
        .and_then(|s| s.pending.get(&client.id).copied());
    let old = begin();
    let first = pending().unwrap();
    let fresh = begin();
    let second = pending().unwrap();
    assert_ne!(first.0, second.0);
    drop(old);
    assert_eq!(pending(), Some(second));
    fresh.finish(false);
    assert!(hub.state.lock().unwrap().keys.get(&key).is_none());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _read = begin();
        assert!(pending().is_some());
        panic!("cancel");
    }));
    assert!(result.is_err());
    assert!(hub.state.lock().unwrap().keys.get(&key).is_none());
    begin().finish(true);
    let state = hub.state.lock().unwrap();
    let row = &state.keys[&key];
    assert!(row.pending.is_empty());
    assert!(row.clients.contains(&client.id));
}
