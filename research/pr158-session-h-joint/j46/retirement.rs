#[test]
fn closed_embedded_clients_release_registration_without_listing() {
    use std::sync::Arc;
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut live = runtime.connect(RespVersion::Resp2);
    for v in [RespVersion::Resp2, RespVersion::Resp3] {
        for kind in 0..4 {
            let mut c = runtime.connect(v);
            let witness = Arc::clone(&c.session.record);
            match kind {
                0 => (),
                1 => ask(&mut c, &[b"PING"], b"+PONG\r\n"),
                2 => ask(&mut c, &[b"MONITOR"], b"+OK\r\n"),
                _ => {
                    ask(&mut c, &[b"MULTI"],b"+OK\r\n");
                    ask(&mut c, &[b"SET",b"uncommitted",b"1"],b"+QUEUED\r\n");
                }
            }
            drop(c);
            assert!(witness.closed.load(std::sync::atomic::Ordering::Acquire));
            assert_eq!(Arc::weak_count(&witness), 0);
            assert!(!runtime.waiters.clients.diagnostics.monitors.active());
            ask(&mut live,&[b"GET",b"uncommitted"],b"$-1\r\n");
        }
    }
}

#[test]
fn an_idle_handle_does_not_extend_the_runtime_borrow() {
    let store=ByteStore::new(8);
    let runtime=EmbeddedCommands::memory(&store);
    let mut c=runtime.connect(RespVersion::Resp2);
    ask(&mut c,&[b"PING"],b"+PONG\r\n");
    drop(runtime);
    drop(store);
}
