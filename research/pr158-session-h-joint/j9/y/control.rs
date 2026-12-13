
#[test]
fn removal_publication_matches_owners() {
    use std::panic::{AssertUnwindSafe,catch_unwind};
    let s=ByteStore::new(1);
    for mode in [AccessMode::Disabled,AccessMode::Lru,AccessMode::Lfu] {
        s.configure_access(config(mode)).unwrap();
        for (b,n) in [(0,0),(3,0),(15,8),(15,31),(16,64),(16,106),(16,107),(12,16384),(17,0),(55,256),(4096,11)] {
            let k=vec![0xdd;b];
            let v=vec![0xa5;n];
            s.set(&k,&v);
            check(&s);
            assert!(s.try_take(&k, |_|Err(42)).is_err());
            check(&s);
            assert!(catch_unwind(AssertUnwindSafe(||s.try_take::<()>(&k, |_|panic!("rejected")))).is_err());
            check(&s);
            assert_eq!(s.take(&k).as_deref(),Some(&v[..]));
            check(&s);
            assert_eq!(s.take(&k),None);
            s.put(&k,&v,Some(Instant::now())).unwrap();
            assert_eq!(s.take(&k),None);
            check(&s);
            s.set(&k,&v);
            assert_eq!(s.try_take::<()>(&k, |_|Ok(())).unwrap(),Some(v));
            check(&s);
        }
        let future=Instant::now()+Duration::from_secs(600);
        for i in 0..33_u64 {
            s.put(&i.to_le_bytes(),b"v",Some(future)).unwrap();
        }
        assert!(s.shards[0].table.read().short.check_overflow_for_control());
        check(&s);
        for i in (0..33_u64).rev() {
            let k=i.to_le_bytes();
            let v=if i%2==0 { s.take(&k) } else {s.try_take::<()>(&k, |_|Ok(())).unwrap()};
            assert_eq!(v.as_deref(),Some(&b"v"[..]));
            check(&s);
        }
        s.configure_access(config(AccessMode::Disabled)).unwrap();
    }
}

#[test]
#[cfg(feature="key-watch")]
fn removal_observer_unwind_reports_committed_delta() {
    use std::{panic::{AssertUnwindSafe, catch_unwind}, sync::Arc};
    for (n,size) in [(0,0),(7,5),(14,64),(16,8192),(18,0),(30,4096)] {
        let s=ByteStore::new(1);
        let key=vec![1;n];
        s.set(&key,&vec![3;size]);
        let listener: Arc<crate::KeyObserver>=Arc::new(|_,_| panic!("observer unwind"));
        s.observe_keys(&listener);
        assert!(catch_unwind(AssertUnwindSafe(||s.take(&key))).is_err());
        drop(listener);
        assert!(s.get_owned(&key).is_none());
        check(&s);
        s.set(&key,b"survives");
        check(&s);
    }
}
