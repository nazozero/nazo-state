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
