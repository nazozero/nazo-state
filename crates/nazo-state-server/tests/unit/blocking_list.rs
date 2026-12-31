use super::*;

#[test]
fn first_poll_timeout_keeps_the_blocking_reply_type() -> io::Result<()> {
    let store = nazo_state::ByteStore::new(1);
    let waiters = crate::session::Waiters::default();
    let mut delivery = crate::session::Delivery::new(&waiters);
    let wake = delivery.notifier()?;
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for ready in [false, true] {
            let source = b"timeout:source";
            let target = b"timeout:target";
            if ready {
                Native::new(&store).rpush(source, &[b"ready"])?;
            }
            let request = Request {
                keys: vec![(source.to_vec(), source.to_vec())],
                database: DatabaseId(0),
                deadline: Some(Instant::now()),
                action: Action::Move {
                    dst: target.to_vec(),
                    from_left: true,
                    to_left: false,
                    batch: None,
                    blocking: true,
                },
            };
            let mut block = Block::register(&waiters.lists, wake.clone(), 0, request)
                .map_err(io::Error::other)?;
            assert!(!block.attempted);
            let mut reply = Vec::new();
            assert!(block.poll(&store, version, &mut reply)?);
            assert_eq!(
                reply,
                if ready {
                    b"$5\r\nready\r\n".as_slice()
                } else if version == RespVersion::Resp2 {
                    b"*-1\r\n".as_slice()
                } else {
                    b"_\r\n".as_slice()
                }
            );
        }
    }
    Ok(())
}

#[test]
fn sorted_writers_only_signal_waiters_after_valid_execution() -> io::Result<()> {
    let store = nazo_state::ByteStore::new(1);
    let waiters = crate::session::Waiters::default();
    let db = crate::database::Database::new(&store, 0).with_waiters(&waiters);
    let mut delivery = crate::session::Delivery::new(&waiters);
    let request = Request::parse(DatabaseId(0), Args::Borrowed(&[b"BZPOPMIN", b"z", b"0"]))
        .map_err(io::Error::other)?;
    // Register before the first poll so only the command's explicit wakeup is observed.
    let mut block = Block::register(&waiters.lists, delivery.notifier()?, 7, request)
        .map_err(io::Error::other)?;
    let cases: &[(&[&[u8]], bool)] = &[
        (&[b"ZADD", b"z"], false),
        (&[b"ZINCRBY", b"z", b"1"], false),
        (&[b"GEOADD", b"z"], false),
        (&[b"GEOADD", b"z", b"0", b"100", b"p"], false),
        (&[b"ZADD", b"z", b"1", b"m"], true),
        (&[b"ZADD", b"z", b"NX", b"2", b"m"], true),
        (&[b"ZINCRBY", b"z", b"0", b"m"], true),
        (&[b"GEOADD", b"z", b"0", b"0", b"p"], true),
    ];
    let mut reply = Vec::new();
    for &(args, valid) in cases {
        reply.clear();
        assert!(crate::commands::execute(
            &db,
            args[0],
            Args::Borrowed(args),
            &mut reply,
            RespVersion::Resp2,
        )?);
        assert_eq!(reply.starts_with(b"-ERR "), !valid, "{args:?}");
        assert_eq!(delivery.take_ready()?.contains(&7), valid, "{args:?}");
    }
    reply.clear();
    assert!(block.poll(&store, RespVersion::Resp2, &mut reply)?);
    assert_eq!(reply, b"*3\r\n$1\r\nz\r\n$1\r\nm\r\n$1\r\n1\r\n");
    Ok(())
}
