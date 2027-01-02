use super::*;

#[cfg(feature = "disk")]
#[test]
fn checkpoint_completed_before_registration_wakes_and_cannot_be_cancelled() -> io::Result<()> {
    let db = crate::Memory::new(4);
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&waiters);
    let mut target = Session::default();
    waiters.clients.register(&target.record);
    let done = Arc::new(std::sync::OnceLock::new());
    target.wait = Some(Blocked::Checkpoint(done.clone()).into_wait());
    done.set(Ok(())).unwrap();
    target.record.wake();
    target.register_wait(&mut delivery, 7)?;
    assert_eq!(delivery.take_ready()?, [7]);

    let mut out = Vec::new();
    let id = target.record.id.to_string();
    assert!(waiters.clients.command(
        &Session::default().record,
        Args::Borrowed(&[b"CLIENT", b"UNBLOCK", id.as_bytes(), b"ERROR"]),
        &mut out
    ));
    assert_eq!(out, b":0\r\n");
    out.clear();
    let completed = target.poll_wait(&db, &waiters, &mut out)?.unwrap();
    assert!(matches!(completed.command, Blocked::Checkpoint(_)));
    assert_eq!(out, b"+OK\r\n");
    assert!(target.blocked().is_none());
    assert!(!target.record.waiting());
    Ok(())
}

#[test]
fn only_the_first_unblock_claims_a_wait_and_no_reason_survives_reuse() -> io::Result<()> {
    let db = crate::Memory::new(4);
    let waiters = Waiters::default();
    let mut delivery = Delivery::new(&waiters);
    let mut target = Session::default();
    let admin = Session::default();
    waiters.clients.register(&target.record);
    let id = target.record.id.to_string();
    let unblock = |reason: &[u8]| {
        let mut reply = Vec::new();
        assert!(waiters.clients.command(
            &admin.record,
            Args::Borrowed(&[b"CLIENT", b"UNBLOCK", id.as_bytes(), reason]),
            &mut reply
        ));
        reply
    };
    for (first, second, expected) in [
        (
            b"TIMEOUT".as_slice(),
            b"ERROR".as_slice(),
            b":0\r\n".as_slice(),
        ),
        (
            b"ERROR",
            b"TIMEOUT",
            b"-UNBLOCKED client unblocked via CLIENT UNBLOCK\r\n",
        ),
    ] {
        let mut out = Vec::new();
        assert!(target.blocking_command(
            &db,
            Args::Borrowed(&[b"WAIT", b"1", b"0"]),
            &mut out,
            &mut delivery,
            0
        )?);
        target.register_wait(&mut delivery, 0)?;
        assert!(target.poll_wait(&db, &waiters, &mut out)?.is_none());
        assert_eq!(unblock(first), b":1\r\n");
        // Both attempts complete before the owner can consume the first one.
        assert_eq!(unblock(second), b":0\r\n");
        assert!(target.poll_wait(&db, &waiters, &mut out)?.is_some());
        assert_eq!(out, expected);
        assert!(!target.record.waiting());
        assert_eq!(unblock(second), b":0\r\n");
    }
    Ok(())
}

#[test]
fn resumed_xread_observes_the_waiting_clients_no_touch_setting() -> io::Result<()> {
    for no_touch in [true, false] {
        let db = crate::Memory::new(4);
        db.configure_access(crate::test_engine::COUNT_ACCESSES)?;
        let waiters = Waiters::default();
        let mut delivery = Delivery::new(&waiters);
        let mut target = Session::default();
        target.record.no_touch.store(no_touch, Ordering::Relaxed);
        let mut out = Vec::new();
        assert!(target.blocking_command(
            &db,
            Args::Borrowed(&[b"XREAD", b"BLOCK", b"0", b"STREAMS", b"s", b"0-0"]),
            &mut out,
            &mut delivery,
            0
        )?);
        target.register_wait(&mut delivery, 0)?;
        let writer = nazo_state::native::Native::new(&db);
        writer.xadd(b"s", b"1-0", &[(b"k", b"v")])?;
        let before = db.key_memory(b"s").unwrap().frequency;
        assert!(target.poll_wait(&db, &waiters, &mut out)?.is_some());
        assert!(out.starts_with(b"*1\r\n"));
        assert_eq!(
            db.key_memory(b"s").unwrap().frequency,
            before + u8::from(!no_touch)
        );
    }
    Ok(())
}

#[test]
fn a_resumed_write_and_an_unblock_cannot_both_win() -> io::Result<()> {
    for list in [true, false] {
        for unblock_first in [true, false] {
            let db = crate::Memory::new(4);
            let writer = nazo_state::native::Native::new(&db);
            let waiters = Waiters::default();
            let mut delivery = Delivery::new(&waiters);
            let mut target = Session::default();
            let admin = Session::default();
            waiters.clients.register(&target.record);
            let id = target.record.id.to_string();
            let unblock = || {
                let mut reply = Vec::new();
                assert!(waiters.clients.command(
                    &admin.record,
                    Args::Borrowed(&[b"CLIENT", b"UNBLOCK", id.as_bytes(), b"ERROR"]),
                    &mut reply
                ));
                reply
            };
            let args: &[&[u8]] = if list {
                &[b"BLPOP", b"k", b"0"]
            } else {
                writer.xgroup_create(b"k", b"g", b"0-0", true)?;
                &[
                    b"XREADGROUP",
                    b"GROUP",
                    b"g",
                    b"c",
                    b"BLOCK",
                    b"0",
                    b"STREAMS",
                    b"k",
                    b">",
                ]
            };
            let mut out = Vec::new();
            let args = Args::Borrowed(args);
            assert!(if list {
                target.blocking_list(&db, args, &mut out, &mut delivery, 0)?
            } else {
                target.blocking_stream(&db, args, &mut out, &mut delivery, 0)?
            });
            target.register_wait(&mut delivery, 0)?;
            if list {
                writer.rpush(b"k", &[b"v"])?;
            } else {
                writer.xadd(b"k", b"1-0", &[(b"f", b"v")])?;
            }

            // Place UNBLOCK after the poll's snapshot, on either side of
            // staged publication, without racing threads or sleeping.
            let action = target.record.wait_state();
            if unblock_first {
                assert_eq!(unblock(), b":1\r\n");
            }
            let ready = target.poll_inner(&db, &waiters, &mut out, action)?;
            assert_eq!(ready, !unblock_first);
            if unblock_first {
                assert!(out.is_empty());
                assert!(target.poll_wait(&db, &waiters, &mut out)?.is_some());
                assert_eq!(out, b"-UNBLOCKED client unblocked via CLIENT UNBLOCK\r\n");
            } else {
                assert_eq!(unblock(), b":0\r\n");
                assert!(out.starts_with(b"*"));
            }
            if list {
                assert_eq!(writer.llen(b"k")?, usize::from(unblock_first));
            } else {
                assert_eq!(
                    writer.xpending(b"k", b"g")?.count,
                    usize::from(!unblock_first)
                );
            }
        }
    }
    Ok(())
}
