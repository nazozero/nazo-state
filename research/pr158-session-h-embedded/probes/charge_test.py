from pathlib import Path
p=Path('src/byte_memory/table/memory_tests.rs')
s=p.read_text()
s+='''
#[test]
fn validated_take_releases_only_the_physical_owner() -> std::io::Result<()> {
    for key in [b"tiny".as_slice(),b"this key is long enough for packed"] {
        for size in [0,16,64,4096] {
            let store=ByteStore::new(1);
            store.configure_access(config(AccessMode::Lfu))?;
            let v=vec![7;size];
            store.set(key,&v);
            for expiry in [None,Some(Instant::now()+Duration::from_secs(60))] {
                store.put(key,&v,expiry)?;
                check(&store);
                let peak=store.memory_usage().peak_bytes;
                let got=store.try_take(key,|_|Ok::<_,()>(())).unwrap();
                assert_eq!(got.as_deref(),Some(v.as_slice()));
                assert_eq!(store.memory_usage().peak_bytes,peak);
                check(&store);
            }
        }
    }
    Ok(())
}
'''
p.write_text(s)
p=Path('src/byte_memory/table/compact.rs')
s=p.read_text()
i=s.index('    #[test]\n    fn compact_sweep_rebinds')
s=s[:i]+'''    #[test]
    fn take_charges_an_overflow_deadline_key_once() {
        let hash=RandomState::new();
        let mut compact=Compact::default();
        let key=b"key";
        let h=hash.hash_bytes(key);
        compact.put(&hash,h,None,key,b"value",None);
        let i=compact.find(h,key).unwrap();
        visit!(&mut compact.width, bank => bank.rows.get_bucket_mut(i).unwrap().body.set_stored_deadline(BY_KEY));
        assert_eq!(compact.time.claim(key,Instant::now(),0),BY_KEY);
        let before=compact.memory_usage();
        let (bytes,released)=compact.take_live_at(i);
        assert_eq!(bytes,b"value");
        assert_eq!(released,key.len());
        assert_eq!(compact.memory_usage().allocated_bytes+released,before.allocated_bytes);
    }

'''+s[i:]
p.write_text(s)
