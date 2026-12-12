from pathlib import Path
p=Path('src/native/tests.rs')
s=p.read_text()
i=s.index('#[test]\nfn byte_strings_are_disjoint')
s=s[:i]+'''#[test]
fn getdel_moves_only_a_valid_live_string() -> io::Result<()> {
    let raw=std::sync::Arc::new(ByteStore::new(2));
    let db=Native::new(raw.clone());
    for key in [b"k".as_slice(), b"longer than the inline key"] {
        for bytes in [vec![], vec![ESC,ESC,0], vec![5;64], vec![ESC;4096]] {
            db.set(key,&bytes)?;
            let addr=raw.read(key,|row| row.unwrap().as_ptr() as usize);
            #[cfg(feature="key-watch")]
            let token=raw.watch_keys(&[key])?;
            let value=db.getdel(key)?.unwrap();
            assert_eq!(value,bytes);
            if value.len()==4096 {
                assert_eq!(value.as_ptr() as usize,addr);
            }
            #[cfg(feature="key-watch")]
            assert!(!token[0].unchanged_at(Instant::now()));
            assert_eq!(db.getdel(key)?,None);
            assert_eq!(raw.memory_usage().keys,0);
            assert_eq!(raw.memory_usage().payload_bytes,0);
        }
    }
    db.hset(b"h", b"f", b"value")?;
    raw.expire(b"h",Some(Instant::now()+Duration::from_secs(60)))?;
    #[cfg(feature="key-watch")]
    let token=raw.watch_keys(&[b"h"])?;
    assert!(db.getdel(b"h").unwrap_err().to_string().starts_with("WRONGTYPE"));
    #[cfg(feature="key-watch")]
    assert!(token[0].unchanged_at(Instant::now()));
    assert!(raw.ttl(b"h").flatten().is_some());
    assert_eq!(db.hget(b"h",b"f")?.unwrap(),b"value");
    Ok(())
}

#[test]
fn getdel_respects_expiry_pause_and_catalog_admission() -> io::Result<()> {
    let raw=ByteStore::new(2);
    let db=Native::new(&raw);
    raw.put(b"k", b"past", Some(Instant::now()))?;
    raw.native_set_expiry_pause(raw.native_time_millis()+60_000);
    assert_eq!(db.getdel(b"k")?,None);
    assert_eq!(raw.memory_usage().keys,1);
    raw.native_set_expiry_pause(0);
    assert_eq!(db.getdel(b"k")?,None);
    assert_eq!(raw.memory_usage().keys,0);
    raw.set(catalog::SEARCH, b"[[],[],[]]");
    raw.set(b"v",b"kept until indexed edit");
    assert!(raw.take_unindexed(b"v", |_| Ok::<_,()>(())).is_none());
    assert_eq!(db.getdel(b"v")?.unwrap(),b"kept until indexed edit");
    #[cfg(not(feature="search"))]
    {
        assert_eq!(db.getdel(catalog::SEARCH).unwrap_err().kind(),io::ErrorKind::Unsupported);
        assert!(raw.opaque_search_catalog());
    }
    Ok(())
}

'''+s[i:]
p.write_text(s)
