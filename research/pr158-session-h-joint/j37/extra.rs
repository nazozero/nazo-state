#[test]
fn owned_and_borrowed_multi_reads_agree_on_non_strings_and_escapes() -> io::Result<()> {
    let db = Native::new(ByteStore::new(16));
    db.set(b"b", b"\xff\xff\0")?;
    db.sadd(b"s", &[b"member"])?;
    db.set(b"e", b"")?;
    let keys: &[&[u8]] = &[b"b", b"s", b"missing", b"e", b"b"];
    let escaped = Some(b"\xff\xff\0".as_slice());
    let expected = [escaped, None, None, Some(b"".as_slice()), escaped];
    let mut called = 0;
    db.mread(keys, |rows| {
        called += 1;
        assert_eq!(rows, expected);
    })?;
    assert_eq!(called, 1);
    let owned = db.mget(keys)?;
    assert_eq!(owned.len(), expected.len());
    for (row, want) in owned.iter().zip(expected) {
        assert_eq!(row.as_deref(), want);
    }
    assert_eq!(db.get(b"s").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    Ok(())
}
