#[test]
fn accounted_replacement_keeps_heap_ownership_and_totals() -> std::io::Result<()> {
    use crate::native::Native;
    let store=ByteStore::new(1);
    store.configure_access(config(AccessMode::Lfu))?;
    let key=b"owner";
    store.set(key,&[4;4096]);
    store.set(&[2;64], &[5;512]);
    Native::new(&store).set_no_evict(key,true)?;
    let mut len=4096;
    for (index,size) in [4097,4096,16384,4096,4095,16385,511,4097].into_iter().enumerate(){
        let at=(index%3==1).then(|| Instant::now()+Duration::from_secs(90));
        let previous=store.memory_usage();
        #[cfg(feature="key-watch")]
        let watch=store.watch_keys(&[key])?;
        let bytes=vec![(index+7) as u8;size];
        let mut count=0;
        stamp(&store,key,old_word());
        let mut visit=|e: Option<crate::EntryRef<'_,[u8]>>|{
            count+=1;
            let p=e.unwrap();
            assert_eq!(p.value.len(),len);
            assert!(p.no_evict);
            assert_eq!(p.access.unwrap().observe() as u8,44);
        };
        if index%2==0 {
            store.update_borrowed(key,|e|{visit(e);(Change::Put{value:bytes.as_slice(),expires_at:at},())})?;
        } else {
            let mut v=Vec::with_capacity(size+31);
            v.extend_from_slice(&bytes);
            store.update(key,|e|{visit(e); (Change::Put{value:v,expires_at:at},())})?;
        }
        assert_eq!(count,1);
        check(&store);
        let after=store.memory_usage();
        assert_eq!(after.keys,previous.keys);
        assert_eq!(after.payload_bytes,previous.payload_bytes-len+size);
        assert!(after.peak_bytes>=previous.peak_bytes.max(after.allocated_bytes));
        let meta=store.key_memory(key).unwrap();
        assert_eq!(meta.expires_at,at);
        assert!(meta.no_evict);
        assert_eq!(meta.frequency,44);
        #[cfg(feature="key-watch")]
        assert!(!watch[0].unchanged_at(Instant::now()));
        assert_eq!(store.get_owned(key).unwrap(),bytes);
        len=size;
    }
    let before=store.memory_usage();
    let failure=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let _=store.update(key,|_|->(Change<Vec<u8>>,()){panic!("before replacement")});
    }));
    assert!(failure.is_err());
    assert_eq!(before,store.memory_usage());
    check(&store);
    Ok(())
}
