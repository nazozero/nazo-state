use nazo_state::NazoState;

#[test]
fn flat_default_and_sparse_handles_share_only_the_selected_database() {
    let db = NazoState::new();
    let high = db.select(u64::MAX);
    let last = db.select(u64::MAX - 1);
    let physical = [b"\xff".as_slice(), &u64::MAX.to_be_bytes(), b"k"].concat();
    db.set(&physical, b"\xffh\x00").unwrap();
    db.select(0).set(b"k", b"zero").unwrap();
    high.set(b"k", b"high").unwrap();
    assert!(!last.exists(b"k").unwrap());
    assert_eq!(db.get(b"k").unwrap().as_deref(), Some(&b"zero"[..]));
    assert_eq!(
        db.get(&physical).unwrap().as_deref(),
        Some(&b"\xffh\x00"[..])
    );
    assert!(!high.exists(&physical).unwrap());
    drop(db);
    assert_eq!(high.get(b"k").unwrap().as_deref(), Some(&b"high"[..]));
}

#[test]
fn physical_key_prefix_agrees_with_atomic_batches_at_the_inline_limit() {
    let db = NazoState::new();
    for id in [0, 1, u64::MAX] {
        let db = db.select(id);
        for size in [1, 54, 55, 56, 57, 512] {
            let mut key = vec![0xff; size];
            key[size - 1] = 0;
            let escaped = vec![0xff; size];
            db.mset(&[(&key, b"first"), (&escaped, b"escaped")])
                .unwrap();
            assert_eq!(db.get(&key).unwrap().as_deref(), Some(b"first".as_slice()));
            db.set(&escaped, b"next").unwrap();
            assert_eq!(
                db.mget(&[&key, &escaped]).unwrap(),
                [Some(b"first".to_vec()), Some(b"next".to_vec())]
            );
        }
    }
}

#[test]
fn flat_string_updates_preserve_types_and_use_inclusive_signed_indexes() {
    let db = NazoState::new();
    assert_eq!(db.append(b"k", b"abc").unwrap(), 3);
    assert_eq!(db.getrange(b"k", -10, -9).unwrap(), b"a");
    assert_eq!(db.getrange(b"k", -9, -10).unwrap(), b"");
    assert_eq!(db.setrange(b"k", usize::MAX, b"").unwrap(), 3);
    assert_eq!(db.setrange(b"k", 5, b"x").unwrap(), 6);
    assert_eq!(db.getdel(b"k").unwrap().unwrap(), b"abc\0\0x");
    assert!(db.set_nx(b"k", b"1").unwrap());
    assert_eq!(db.incr(b"k", 12).unwrap(), 13);
    assert_eq!(db.decr(b"k", 4).unwrap(), 9);
    db.hset(b"h", b"f", b"v").unwrap();
    assert!(!db.set_nx(b"h", b"1").unwrap());
    assert!(db.getset(b"h", b"2").is_err());
    assert!(db.getdel(b"h").is_err());
    assert_eq!(db.hget(b"h", b"f").unwrap().unwrap(), b"v");
}

#[test]
fn embedded_pubsub_is_instance_scoped_and_releases_unsubscribed_channels() {
    let db = NazoState::new();
    let mut sub = db.subscribe(b"ch", 1024);
    assert_eq!(NazoState::new().publish(b"ch", b"other"), 0);
    assert_eq!(db.publish(b"ch", b"here"), 1);
    let msg = sub.try_recv().unwrap().unwrap();
    assert_eq!(&*msg.payload, b"here");
    sub.unsubscribe(b"ch");
    assert_eq!(db.publish(b"ch", b"gone"), 0);
}

#[test]
fn atomic_multi_routing_preserves_repeats_and_mixed_escape_paths() -> std::io::Result<()> {
    let state = NazoState::new();
    let ordinary = [b'a'; 96];
    let mut escaped = [0xff; 256];
    escaped[1] = 0;
    for id in [0, u64::MAX] {
        let db = state.select(id);
        db.mset(&[
            (&ordinary, b"a"),
            (&escaped, b"old"),
            (&escaped, b"\xffh"),
            (b"", b"empty"),
        ])?;
        db.hset(b"hash", b"field", b"value")?;
        let keys = [
            escaped.as_slice(),
            b"hash",
            b"missing",
            &ordinary,
            &escaped,
            b"",
        ];
        assert_eq!(
            db.mget(&keys)?,
            [
                Some(b"\xffh".to_vec()),
                None,
                None,
                Some(b"a".to_vec()),
                Some(b"\xffh".to_vec()),
                Some(b"empty".to_vec())
            ]
        );
        db.mset(&[(ordinary.as_slice(), b"wide".as_slice()); 129])?;
        assert_eq!(db.get(&ordinary)?.as_deref(), Some(&b"wide"[..]));
        assert_eq!(
            db.mget(&[ordinary.as_slice(); 129])?,
            vec![Some(b"wide".to_vec()); 129]
        );
    }
    Ok(())
}
