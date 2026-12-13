#[cfg(test)]
mod transition_proof {
    use super::*;
    use std::sync::Barrier;
    #[test]
    fn terminal_round_and_reserved_residue_are_lossless() {
        let t=Totals::default();
        t.split(0);
        let slot=&t.lanes[0].keys;
        Lane::add(slot,&t.keys,CLOSED.wrapping_sub(1));
        Lane::add(slot,&t.keys,1);
        assert_eq!(slot.load(Ordering::SeqCst),CLOSED-1);
        assert_eq!(t.read().keys,CLOSED);
        Lane::add(slot,&t.keys,CLOSED);
        assert_eq!(t.read().keys,0);
        t.generation.store(usize::MAX-3,Ordering::SeqCst);
        t.split(usize::MAX-3);
        t.adjust(43,1);
        assert_eq!(t.read().payload_bytes,43);
        t.split(usize::MAX-1);
        assert_eq!(t.generation.load(Ordering::SeqCst),usize::MAX-1);
        t.adjust(43usize.wrapping_neg(),usize::MAX);
        assert_eq!(t.read(),MemoryUsage::default());
    }
    #[test]
    fn split_fold_and_stragglers_do_not_create_keys() {
        let t=Totals::default();
        for round in 0..5_000usize {
            t.split(2*round);
            let i=round%LANES;
            let slot=&t.lanes[i].keys;
            let old=slot.load(Ordering::SeqCst);
            t.adjust(64,1);
            assert_eq!(t.read().keys,1);
            assert!(slot.compare_exchange(old,3,Ordering::SeqCst,Ordering::Relaxed).is_err());
            t.split(2*round);
            Lane::add(slot,&t.keys,usize::MAX);
            t.adjust(64usize.wrapping_neg(),0);
            assert_eq!(t.read(),MemoryUsage::default());
        }
    }
    #[test]
    fn exact_bounds_during_handoffs_and_fold() {
        let t=Totals::default();
        let n=LANES*2+1;
        let begin=Barrier::new(n+3);
        std::thread::scope(|s|{
            for _ in 0..n {
                s.spawn(||{
                    begin.wait();
                    for _ in 0..24_000 {
                        t.adjust(75,1);
                        t.adjust(75usize.wrapping_neg(),usize::MAX);
                    }
                });
            }
            for i in 0..3 {
                let b=&begin;
                let t=&t;
                s.spawn(move||{
                    b.wait();
                    for _ in 0..30_000{
                        if i==0 {
                            let r=t.generation.load(Ordering::SeqCst);
                            if r&1==0 { t.split(r) }
                        }
                        let totals=t.read();
                        assert!(totals.keys<=n,"{totals:?}");
                        assert!(totals.payload_bytes<=n*75 && totals.payload_bytes%75==0,"{totals:?}");
                    }
                });
            }
        });
        assert_eq!(t.read(),MemoryUsage::default());
    }
    #[test]
    fn reading_inside_callback_and_unwinding_keep_the_same_charge() {
        let db=crate::ByteStore::new(64);
        db.set(b"one",b"two");
        let before=db.memory_usage();
        assert_eq!(before.keys,1);
        assert_eq!(before.payload_bytes,6);
        db.totals.split(0);
        let panic=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            db.read(b"one",|v|{
                assert_eq!(v,Some(b"two".as_slice()));
                assert_eq!(db.totals.read(),before);
                panic!("callback interrupted");
            });
        })).unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(),Some(&"callback interrupted"));
        assert_eq!(db.memory_usage(),before);
        assert_eq!(db.take(b"one").unwrap(),b"two");
        let after=db.memory_usage();
        assert_eq!((after.keys,after.payload_bytes),(0,0));
    }

    #[test]
    fn a_full_generation_cannot_be_hidden_by_testing_one_boolean() {
        let t=Totals::default();
        t.adjust(40,1);
        let start=t.generation.load(Ordering::SeqCst);
        assert_eq!(start,0);
        t.split(start);
        t.adjust(40,1);
        // A concurrent collision on another delta charges the primary.
        t.payload.fetch_add(40usize.wrapping_neg(),Ordering::SeqCst);
        t.keys.fetch_add(usize::MAX,Ordering::SeqCst);
        let sampled=t.direct();
        assert_eq!(sampled.keys,0);
        assert_eq!(t.read().keys,1);
        let finish=t.generation.load(Ordering::SeqCst);
        assert_eq!(start&1,finish&1);
        assert_ne!(start,finish);
        assert_eq!((t.read().keys,t.read().payload_bytes),(1,40));
    }
    #[test]
    fn exact_live_store_and_writes_make_progress_under_observation() {
        use std::sync::atomic::AtomicBool;
        let n=9;
        let db=crate::ByteStore::new(64);
        let begin=Barrier::new(n+2);
        let finished=AtomicBool::new(false);
        let key=|owner:usize,step:usize| (owner*256+step%256).to_le_bytes();
        for i in 0..n { db.set(&key(i,0),&[7;32]); }
        db.totals.split(0);
        std::thread::scope(|scope| {
            let mut workers=Vec::new();
            for i in 0..n {
                let begin=&begin;
                let db=&db;
                workers.push(scope.spawn(move || {
                    begin.wait();
                    for step in 0..8192{
                        db.set(&key(i,step+1),&[7;32]);
                        assert_eq!(db.take(&key(i,step)).unwrap(),[7;32]);
                    }
                }));
            }
            for _ in 0..2 {
                scope.spawn(||{
                    begin.wait();
                    loop{
                        let usage=db.memory_usage();
                        assert!((n..=n*2).contains(&usage.keys),"{usage:?}");
                        assert!((n*40..=n*80).contains(&usage.payload_bytes) &&
                             usage.payload_bytes%40==0,"{usage:?}");
                        if finished.load(Ordering::Acquire) { break; }
                    }
                });
            }
            let joined=workers.into_iter().map(|w|w.join()).collect::<Vec<_>>();
            finished.store(true,Ordering::Release);
            for result in joined {result.unwrap();}
        });
        let usage=db.memory_usage();
        assert_eq!((usage.keys,usage.payload_bytes),(n,n*40));
        assert!(usage.peak_bytes>=usage.allocated_bytes);
    }
}
