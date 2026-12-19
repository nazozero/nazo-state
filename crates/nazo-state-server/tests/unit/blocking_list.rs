use super::*;

#[test]
fn first_poll_timeout_keeps_the_blocking_reply_type() -> io::Result<()> {
    let store = nazo_state::ByteStore::new(1);
    let waiters = crate::session::Waiters::default();
    let mut delivery = crate::session::Delivery::new(&waiters.channels, &waiters);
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
