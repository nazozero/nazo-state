use nazo_state::{ByteStore, Keyspace};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn independent_sessions_share_atomic_catalog_updates_and_watch_source_mutations() {
    let store = ByteStore::new(8);
    let first = EmbeddedCommands::memory(&store);
    let second = EmbeddedCommands::memory(&store);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            first
                .connect(RespVersion::Resp2)
                .command(&[b"FT.CREATE", b"a", b"SCHEMA", b"field", b"TAG"])
                .unwrap()
        });
        let b = scope.spawn(|| {
            second
                .connect(RespVersion::Resp2)
                .command(&[b"FT.CREATE", b"b", b"SCHEMA", b"field", b"TAG"])
                .unwrap()
        });
        assert_eq!(a.join().unwrap(), b"+OK\r\n");
        assert_eq!(b.join().unwrap(), b"+OK\r\n");
    });
    let mut a = first.connect(RespVersion::Resp2);
    let mut b = second.connect(RespVersion::Resp3);
    assert_eq!(a.command(&[b"FT._LIST"]).unwrap(), b"*2\r\n+a\r\n+b\r\n");
    assert_eq!(b.command(&[b"FT._LIST"]).unwrap(), b"~2\r\n+a\r\n+b\r\n");
    let query = &[b"FT.SEARCH".as_slice(), b"a", b"@field:{yes}", b"NOCONTENT"];
    assert_eq!(a.command(query).unwrap(), b"*1\r\n:0\r\n");
    let db = Keyspace::select(&store, 0);
    db.hset(b"key", b"field", b"yes").unwrap();
    assert_eq!(a.command(query).unwrap(), b"*2\r\n:1\r\n$3\r\nkey\r\n");
    assert_eq!(
        b.command(&[b"FT.ALIASADD", b"alias", b"a"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(a.command(&[b"FT.DROPINDEX", b"alias"]).unwrap(), b"+OK\r\n");
    assert_eq!(b.command(&[b"FT._LIST"]).unwrap(), b"~1\r\n+b\r\n");
}
