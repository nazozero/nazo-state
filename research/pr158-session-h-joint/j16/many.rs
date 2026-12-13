// Deterministic diagnostics only. These run in a test-only copy.
fn group(db:&ByteStore, k:&[&[u8]]){
    let mut seen=0;
    db.read_many_all(k, |vals| {
        seen+=1;
        assert_eq!(vals.len(),k.len());
        for v in vals {assert_eq!(v.unwrap().first(),Some(&22u8));}
    }).unwrap();
    assert_eq!(seen,1);
}
#[test]
fn group_boundaries() {
    let batch=std::env::var("H_SHAPE").unwrap()=="batch";
    for n in [1,16]{
        for mode in [AccessMode::Disabled,AccessMode::Lru,AccessMode::Lrm,AccessMode::Lfu]{
            at(100,100);
            let db=ByteStore::new(n);
            db.configure_access(AccessConfig{mode,lfu_log_factor:0,lfu_decay_minutes:1}).unwrap();
            let wide=[b'b';192];
            let keys=&[b"k".as_slice(),b"heap",&wide,b"k"];
            for (k,s) in keys[..3].iter().zip([31,4096,96]) {db.set(k,&vec![22u8;s]);}
            for length in [2,4,9,136]{
                let list=keys.iter().copied().cycle().take(length).collect::<Vec<_>>();
                at(101,101);
                group(&db,&list);
                at(101,101);
                group(&db,&list);
                let count=reads();
                let expect=match mode {
                   AccessMode::Lfu=>length,
                   AccessMode::Lru=>if batch {1}else{length},
                   _=>0,
                };
                assert_eq!(count,expect,"{mode:?} {length}");
                let before=db.key_memory(b"k").unwrap();
                at(102,102);
                { let _off=AccessNoTouch::enter();group(&db,&list); }
                assert_eq!(reads(),0);
                let after=db.key_memory(b"k").unwrap();
                assert_eq!(after.frequency,before.frequency);
                if mode!=AccessMode::Disabled {assert_eq!(after.idle_seconds,before.idle_seconds+1)}
                at(102,102);
                { let _capture=AccessSnapshot::enter();group(&db,&list); }
                assert_eq!(reads(),0);
            }
            if mode==AccessMode::Lfu {assert_eq!(db.key_memory(b"k").unwrap().frequency,157);}
        }
    }
}
#[test]
fn paused_multi_cannot_restore_an_old_second(){
    for birth in [0,0xff_ffff-59]{
        for size in [31,4096]{
            let db=initialized(AccessMode::Lru,size,birth);
            db.set(b"m",&[22;24]);
            let (ready,paused)=std::sync::mpsc::sync_channel(0);
            let (resume,go)=std::sync::mpsc::sync_channel(0);
            let db=&db;
            std::thread::scope(|scope|{
                let first=scope.spawn(move||{
                    at(birth+59,birth+60);
                    HOLD.set(Some((ready,go)));
                    group(db,&[b"m",b"k",b"k",b"m"]);
                });
                paused.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                at(birth+60,birth+60);
                hit(db,size);
                resume.send(()).unwrap();
                first.join().unwrap();
            });
            assert_eq!(db.key_memory(b"k").unwrap().idle_seconds,0);
        }
    }
}
