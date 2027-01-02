use super::*;

#[test]
fn an_inactive_command_is_observed_after_first_replication_enable() {
    let primary = Arc::new(Primary::default());
    let db = crate::engine::Memory::new(1);
    assert!(
        primary
            .lock_if_active_unless(|| panic!("inactive history classified a command"))
            .is_none()
    );

    // Activation can fall between the command's admission and publication.
    // Observer registration precedes active, so this write remains visible
    // even though the command did not obtain a history guard.
    db.configure_access(crate::test_engine::COUNT_ACCESSES)
        .unwrap();
    primary.enable(&db).unwrap();
    Engine::put(
        &db,
        b"late",
        &nazo_state::native::encode_string(b"published"),
        None,
    )
    .unwrap();
    assert!(
        primary
            .dirty
            .lock()
            .unwrap()
            .contains_key(b"late".as_slice())
    );
    let mut history = primary.lock_if_active_unless(|| false).unwrap();
    let frequency = || db.key_memory(b"late").unwrap().frequency;
    let before = frequency();
    let offset = primary.capture(&mut history, &db);
    assert_eq!(frequency(), before);
    assert!(offset > 0);
    assert!(!history.backlog.is_empty());
    assert!(primary.dirty.lock().unwrap().is_empty());
}

#[test]
fn excluded_commands_remain_reachable_while_history_is_owned() {
    let primary = Arc::new(Primary::default());
    primary.active.store(true, Ordering::Release);
    let history = primary.lock_if_active().unwrap();
    let other = primary.clone();
    let (send, receive) = std::sync::mpsc::channel();
    let command = thread::spawn(move || {
        let excluded = other.lock_if_active_unless(|| true).is_none();
        let _ = send.send(excluded);
    });
    let reachable = receive.recv_timeout(Duration::from_secs(5));
    // Release before joining even on failure, so a regression reports a
    // failed assertion instead of leaving the test process deadlocked.
    drop(history);
    command.join().unwrap();
    assert!(reachable.expect("excluded command waited for history"));
}

#[test]
fn ordered_commands_preserve_history_without_a_dataset_snapshot() {
    let mut publication = Publications::default();
    let mut expected = Vec::new();
    for command in [
        vec![b"SELECT".as_slice(), b"3"],
        vec![b"HSET", b"doc", b"title", b"first"],
        vec![
            b"_FT.SYNUPDATE",
            b"index",
            b"group",
            b"SKIPINITIALSCAN",
            b"first",
            b"second",
        ],
        vec![b"HSET", b"doc", b"title", b"second"],
    ] {
        let mut frame = Vec::new();
        wire(&mut frame, &command);
        expected.extend_from_slice(&frame);
        publication.effect(frame, vec![b"doc".to_vec()], 7);
    }
    let mut state = State::default();
    state
        .refresh(
            None,
            &BTreeMap::from([(b"doc".to_vec(), Ownership::new(7))]),
            publication,
        )
        .unwrap();
    let mut atomic = Vec::new();
    wire(&mut atomic, &[b"MULTI"]);
    atomic.extend(expected);
    wire(&mut atomic, &[b"EXEC"]);
    assert_eq!(state.backlog.len(), 1);
    assert_eq!(state.backlog[0].1.as_ref(), atomic);
    assert_eq!(state.offset, atomic.len() as i64);
}

#[test]
fn foreign_writes_cannot_be_suppressed_by_command_coverage() {
    let mut publication = Publications::default();
    publication.effect(b"command".to_vec(), vec![b"key".to_vec()], 8);
    let mut state = State::default();
    let result = state.refresh(
        None,
        &BTreeMap::from([(b"key".to_vec(), Ownership::new(0))]),
        publication,
    );
    assert!(result.is_err());
    assert_eq!(state.offset, 0);
    assert!(state.backlog.is_empty());
}

#[test]
fn an_earlier_host_write_remains_visible_after_a_later_command_write() {
    let mut owner = Ownership::new(0);
    owner.observe(Ownership::new(9));
    let mut publication = Publications::default();
    let mut frame = Vec::new();
    wire(&mut frame, &[b"INCR", b"key"]);
    publication.effect(frame, vec![b"key".to_vec()], 9);
    let mut state = State::default();
    assert!(
        state
            .refresh(
                None,
                &BTreeMap::from([(b"key".to_vec(), owner)]),
                publication
            )
            .is_err()
    );
    assert!(state.backlog.is_empty());
}

#[test]
fn omitted_effect_prefix_is_never_replayed_as_a_complete_transaction() {
    let mut publication = Publications::default();
    publication.effect(vec![b'x'; BACKLOG], vec![b"first".to_vec()], 1);
    publication.effect(vec![b'y'; 32], vec![b"second".to_vec()], 1);
    assert!(publication.failed);
    assert!(publication.covered.is_empty());
    assert!(publication.bytes <= BACKLOG);
    let mut state = State::default();
    assert!(state.refresh(None, &BTreeMap::new(), publication).is_err());
    assert!(state.backlog.is_empty());
}

#[cfg(feature = "lua")]
#[test]
fn late_function_catalog_publication_has_a_protected_replication_afterimage() {
    use crate::rdb::function_payload as catalog;
    let primary = Arc::new(Primary::default());
    let db = crate::engine::Memory::new(1);
    assert!(primary.lock_if_active().is_none());
    primary.enable(&db).unwrap();
    let raw = catalog::encode(
        &[b"#!lua name=late\nredis.register_function('late',function() return 7 end)".as_slice()],
        catalog::MAX_LIBRARIES,
        catalog::MAX_BYTES,
    )
    .unwrap();
    db.commit_lookup(&[catalog::KEY], |_, _| {
        Ok((
            vec![nazo_state::TransactionEdit::Put {
                value: raw.clone(),
                no_evict: true,
                expires_at: None,
                access: Default::default(),
            }],
            (),
        ))
    })
    .unwrap();
    assert!(primary.dirty.lock().unwrap().contains_key(catalog::KEY));
    let mut history = primary.lock_if_active().unwrap();
    assert!(primary.capture(&mut history, &db) > 0);
    let mut expected = Vec::new();
    wire(&mut expected, &[b"MULTI"]);
    wire(&mut expected, &[b"FUNCTION", b"RESTORE", &raw, b"FLUSH"]);
    wire(&mut expected, &[b"EXEC"]);
    assert_eq!(history.backlog.back().unwrap().1.as_ref(), expected);
}
