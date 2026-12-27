use super::*;

#[test]
fn reading_an_unnamed_session_keeps_optional_settings_unallocated() {
    let mut client = Session::default();
    let waiters = Waiters::default();
    let db = crate::Memory::new(8);
    let run = |client: &mut Session, args: &[&[u8]]| {
        let mut out = Vec::new();
        assert!(
            client
                .controls()
                .command(&db, 0, &waiters, Args::Borrowed(args), &mut out)
                .unwrap()
        );
        out
    };
    assert_eq!(run(&mut client, &[b"CLIENT", b"GETNAME"]), b"$-1\r\n");
    assert!(client.settings.is_none());
    assert_eq!(
        run(&mut client, &[b"CLIENT", b"SETNAME", b"writer"]),
        b"+OK\r\n"
    );
    assert_eq!(
        run(&mut client, &[b"CLIENT", b"GETNAME"]),
        b"$6\r\nwriter\r\n"
    );
    #[cfg(all(feature = "cluster", feature = "search"))]
    {
        assert!(!waiters.search_distributed());
        assert!(std::sync::LazyLock::get(&waiters.search_cluster).is_none());
    }
}

#[cfg(feature = "lua")]
#[test]
fn only_catalog_publication_requires_strict_deferred_commit() {
    use crate::scripting::ldb::Mode;
    let mut session = Session::default();
    let strict = |session: &Session, args: &[&[u8]]| {
        let args = Args::Borrowed(args);
        assert!(session.requires_strict_commit(args));
        assert!(session.deferrable(args));
    };
    for mode in [Mode::Off, Mode::Sync, Mode::Discard] {
        session.lua_debugger = mode;
        strict(&session, &[b"FUNCTION", b"LOAD", b"source"]);
        assert!(!session.requires_strict_commit(Args::Borrowed(&[b"FUNCTION", b"LIST"])));
        assert!(!session.requires_strict_commit(Args::Borrowed(&[
            b"SCRIPT",
            b"LOAD",
            b"return 1"
        ])));
        assert!(!session.requires_strict_commit(Args::Borrowed(&[b"EVAL", b"return 1", b"0"])));
        for command in [
            &[b"FUNCTION".as_slice(), b"FLUSH"][..],
            &[b"SCRIPT".as_slice(), b"FLUSH"][..],
            &[b"SCRIPT".as_slice(), b"LOAD", b"return 1"][..],
        ] {
            let mut tx = crate::transaction::Transaction::default();
            let mut reply = Vec::new();
            tx.queue(Args::Borrowed(command), &mut reply);
            assert_eq!(reply, b"+QUEUED\r\n");
            session.transaction = Some(Box::new(tx));
            strict(&session, &[b"EXEC"]);
            assert!(!session.requires_strict_commit(Args::Borrowed(&[b"DISCARD"])));
            session.transaction = None;
        }
        let mut tx = crate::transaction::Transaction::default();
        let mut reply = Vec::new();
        tx.queue(Args::Borrowed(&[b"SET", b"k", b"v"]), &mut reply);
        assert_eq!(reply, b"+QUEUED\r\n");
        session.transaction = Some(Box::new(tx));
        assert!(!session.requires_strict_commit(Args::Borrowed(&[b"EXEC"])));
        assert!(!session.deferrable(Args::Borrowed(&[b"EXEC"])));
        session.transaction = None;
    }
}
