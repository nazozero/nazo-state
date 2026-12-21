use super::{Adapter, Change, Native, NativeBackend, io};
use nazo_state::{ByteStore, native::WriteIntent};
#[test]
fn indexed_and_unindexed_replies() {
    let db = ByteStore::new(4);
    let adapter = Adapter(&db);
    let native = Native::new(&adapter);
    native.set(b"a", b"42").unwrap();
    assert!(!native.set_nx(b"a", b"other").unwrap());
    assert!(native.set_nx(b"b", b"initial").unwrap());
    assert_eq!(native.incr(b"a", 2).unwrap(), 44);
    assert_eq!(native.decr(b"a", 2).unwrap(), 42);
    assert_eq!(native.append(b"a", b"0").unwrap(), 3);
    assert_eq!(
        native.mget(&[b"a", b"c", b"b"]).unwrap(),
        vec![Some(b"420".to_vec()), None, Some(b"initial".to_vec())]
    );
    assert_eq!(
        native
            .mread(&[b"a", b"b", b"c"], |rows| rows.iter().flatten().count())
            .unwrap(),
        2
    );
    assert_eq!(native.hset(b"h", b"x", b"z").unwrap(), 1);
    assert_eq!(native.sadd(b"s", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.srem(b"s", &[b"y"]).unwrap(), 1);
    assert_eq!(native.zadd(b"z", b"x", 1.).unwrap(), 1);
    assert!(native.del(b"s").unwrap());
    assert!(!native.del(b"s").unwrap());
}
#[test]
fn prepared_bytes_preserve_or_propagate_errors() {
    let db = ByteStore::new(4);
    let a = Adapter(&db);
    let native = Native::new(&a);
    assert_eq!(native.lpush(b"l", &[b"x", b"y", b"z"]).unwrap(), 3);
    assert_eq!(native.rpop(b"l").unwrap(), Some(b"x".to_vec()));
    native.ltrim(b"l", 0, 0).unwrap();
    assert_eq!(native.lpop(b"l").unwrap(), Some(b"z".to_vec()));
    assert_eq!(native.lpop(b"l").unwrap(), None);
    native.set(b"l", b"string").unwrap();
    assert!(native.lpush(b"l", &[b"invalid"]).is_err());
    let reply: io::Result<()> = a.native_byte_edit(b"l", WriteIntent::All, |_| {
        Err(io::ErrorKind::AlreadyExists.into())
    });
    assert_eq!(reply.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(native.get(b"l").unwrap(), Some(b"string".to_vec()));
}
#[test]
fn transactions_and_noncopy_outputs_survive() {
    let db = ByteStore::new(4);
    let a = Adapter(&db);
    let owned = String::from("test");
    let borrowed = &owned;
    assert_eq!(
        a.native_indexed_update(b"k", WriteIntent::All, |_| (Change::set(vec![4]), borrowed))
            .unwrap(),
        "test"
    );
    let moved = String::from("moved");
    let result = a
        .native_transaction(&[b"k"], |rows| {
            Ok((
                vec![Change::Keep.into()],
                (rows[0].unwrap().value.len(), moved),
            ))
        })
        .unwrap();
    assert_eq!(result, (1, String::from("moved")));
    let result: io::Result<()> =
        a.native_indexed_transaction(&[b"k"], |_| Err(io::ErrorKind::Interrupted.into()));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let result = a
        .native_indexed_rename(&[b"k", b"j"], |entries| {
            Ok((
                vec![
                    Change::Delete.into(),
                    Change::set(entries[0].unwrap().value.to_vec()).into(),
                ],
                7,
            ))
        })
        .unwrap();
    assert_eq!(result, 7);
    assert!(
        a.native_read_many(&[b"k", b"j"], |rows| rows[0].is_none()
            && rows[1] == Some(&[4]))
            .unwrap()
    );
}

#[cfg(feature = "lua")]
#[test]
fn lua_sorted_range_counts_wire_bytes_before_copying_members() {
    use super::{Args, RespVersion, lua_sorted_read};

    let db = ByteStore::new(4);
    let adapter = Adapter(&db);
    let native = Native::new(&adapter);
    native.zadd(b"z", b"aaaa", 1.).unwrap();
    native.zadd(b"z", b"bbbb", 2.).unwrap();
    let words = [b"ZRANGE".as_slice(), b"z", b"0", b"-1"];
    let args = Args::Borrowed(&words);
    let mut out = Vec::new();
    let error =
        lua_sorted_read(&db, words[0], args, &mut out, RespVersion::Resp2, 23, 128).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(out, b"*2\r\n$4\r\naaaa\r\n");
    out.clear();
    lua_sorted_read(&db, words[0], args, &mut out, RespVersion::Resp2, 24, 128).unwrap();
    assert_eq!(out, b"*2\r\n$4\r\naaaa\r\n$4\r\nbbbb\r\n");
}
