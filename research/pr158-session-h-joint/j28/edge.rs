    #[test]
    fn unchanged_net_is_not_an_unchanged_snapshot() {
        let db=crate::ByteStore::new(2);
        let read=||Totals::collect(&db.shards);
        let old=read();
        db.set(b"k",b"1234");
        assert_eq!(db.take(b"k").unwrap(),b"1234");
        assert_eq!(read(),(old.0+5,old.1+5));
        assert_eq!(db.memory_usage().payload_bytes,0);
    }
    #[test]
    fn an_old_local_writer_may_finish_after_the_reader_announces() {
        let db=crate::ByteStore::new(4);
        let t=&db.totals;
        let shard=&db.shards[0];
        let g=shard.table.prepare();
        let a=g.totals;
        let start=Totals::collect(&db.shards);
        assert_eq!(t.collecting.load(Ordering::SeqCst),0);
        let prior=a.plus.load(Ordering::Relaxed);
        t.collecting.fetch_add(1,Ordering::SeqCst);
        let saved=t.payload.load(Ordering::SeqCst);
        a.plus.store(prior+100,Ordering::Release);
        assert_ne!(start,Totals::collect(&db.shards));
        assert_eq!(saved,0);
        drop(g);
        {
            let q=shard.table.prepare();
            q.totals.resize(100,87);
            assert_eq!(q.totals.plus.load(Ordering::Relaxed),100);
            assert_eq!(q.totals.minus.load(Ordering::Relaxed),0);
        }
        assert_eq!(db.memory_usage().payload_bytes,87);
        t.collecting.fetch_sub(1,Ordering::SeqCst);
        assert_eq!(db.memory_usage().payload_bytes,87);
        let q=shard.table.prepare();
        q.totals.resize(87,0);
        assert_eq!(db.memory_usage().payload_bytes,0);
    }
    #[test]
    fn full_counters_do_not_wrap_and_keep_accepting_updates() {
        let db=crate::ByteStore::new(1);
        {
            let guard=db.shards[0].table.prepare();
            let a=guard.totals;
            a.plus.store(usize::MAX,Ordering::Relaxed);
            a.minus.store(usize::MAX,Ordering::Relaxed);
        }
        for n in [1usize,64,65,64,8192,3,32] {
            db.set(b"k",&vec![3;n]);
            assert_eq!(db.memory_usage().payload_bytes,n+1);
        }
        assert!(db.take(b"k").is_some());
        assert_eq!(db.memory_usage().payload_bytes,0);
        let g=db.shards[0].table.prepare();
        assert_eq!(g.totals.plus.load(Ordering::Relaxed),usize::MAX);
        assert_eq!(g.totals.minus.load(Ordering::Relaxed),usize::MAX);
    }
    #[test]
    fn layout_and_concurrent_overwrite_bounds() {
        use std::sync::atomic::AtomicBool;
        eprintln!("layout totals={} table={} shard={}",std::mem::size_of::<Totals>(),std::mem::size_of::<TableLock>(),std::mem::size_of::<super::super::Shard>());
        let db=crate::ByteStore::new(64);
        let done=AtomicBool::new(false);
        let gate=Barrier::new(6);
        for id in 0..4u8 {db.set(&[id],&[3;64]);}
        std::thread::scope(|s|{
            let mut writers=vec![];
            for id in 0..4u8 {
                let (db,gate)=(&db,&gate);
                writers.push(s.spawn(move||{
                    gate.wait();
                    for i in 0..16384 {
                        db.set(&[id],&[3;65][..65-i%2]);
                    }
                }));
            }
            for _ in 0..2 {
                s.spawn(||{
                    gate.wait();
                    loop {
                        let m=db.memory_usage();
                        assert_eq!(m.keys,4);
                        assert!((260..=264).contains(&m.payload_bytes),"{m:?}");
                        if done.load(Ordering::Acquire) {break;}
                    }
                });
            }
            let results=writers.into_iter().map(|w|w.join()).collect::<Vec<_>>();
            done.store(true,Ordering::Release);
            for r in results {r.unwrap();}
        });
        assert_eq!(db.memory_usage().payload_bytes,260);
        assert_eq!(db.totals.collecting.load(Ordering::Relaxed),0);
    }
