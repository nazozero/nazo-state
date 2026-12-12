from pathlib import Path
p=Path('src/byte_memory/table/memory_tests.rs')
p.write_text(p.read_text()+'''
#[test]
fn stable_bucket_preserves_watch_word_and_post_callback_access() -> std::io::Result<()> {
    for (k,n) in [(b"short".as_slice(), 8), (b"a-longer-id",64)] {
        let store = ByteStore::new(1);
        store.configure_access(config(AccessMode::Lfu))?;
        store.set(k,&vec![0;n]);
        #[cfg(feature="key-watch")]
        let token = store.watch_keys(&[k])?;
        stamp(&store,k,old_word());
        let expected=store.memory_usage();
        let bytes=vec![9u8;n];
        let mut calls=0;
        store.update_borrowed(k,|row|{
            calls+=1;
            let access=row.unwrap().access.unwrap();
            assert_eq!(access.word() as u8,43);
            // Changes through an EntryRef are observable even before replacement.
            assert_eq!(access.observe() as u8,44);
            (Change::set(bytes.as_slice()),())
        })?;
        assert_eq!(calls,1);
        #[cfg(feature="key-watch")]
        assert!(!token[0].unchanged_at(Instant::now()));
        assert_eq!(store.key_memory(k).unwrap().frequency,44);
        assert_eq!(store.memory_usage(),expected);
        let no_touch=AccessNoTouch::enter();
        stamp(&store,k,0);
        store.update(k,|_|(Change::set(vec![8;n]),()))?;
        assert_eq!(store.key_memory(k).unwrap().frequency,5);
        drop(no_touch);
        assert_eq!(store.get_owned(k),Some(vec![8;n]));
        check(&store);
    }
    Ok(())
}
''')
