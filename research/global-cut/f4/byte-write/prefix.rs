use nazo_state::WriteStore;
use std::{env,fs,path::Path,time::{Duration,Instant}};
fn main() {
    let p=env::args().nth(1).unwrap();
    let flag=env::var("PREFIX_ARM").unwrap();
    let entered=env::var("PREFIX_ENTERED").unwrap();
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&p,8).unwrap();
    db.insert_bytes(vec![1],vec![42]).unwrap();
    let old=db.written_prefix().unwrap();
    old.sync().unwrap();
    fs::write(&flag,[]).unwrap();
    std::thread::scope(|s| {
        let writer=s.spawn(|| db.insert_bytes(vec![2],vec![43]).unwrap());
        let until=Instant::now()+Duration::from_secs(5);
        while !Path::new(&entered).exists() {
            assert!(Instant::now()<until);std::thread::yield_now();
        }
        assert_eq!(db.written_prefix().unwrap().sequence(),old.sequence());
        assert!(!writer.is_finished());
        fs::remove_file(&flag).unwrap();
        writer.join().unwrap();
    });
    assert_eq!(db.written_prefix().unwrap().sequence(),old.sequence()+1);
    db.written_prefix().unwrap().sync().unwrap();
    drop(db);
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&p,8).unwrap();
    for (k,v) in [(1u8,42u8),(2,43)] {
        assert!(db.read([k].as_slice(),|x| x.is_some_and(|b|b.as_slice()==[v])).unwrap());
    }
    println!("blocked_io_excluded=true old_prefix=1 new_prefix=2 reopened_both=true");
}
