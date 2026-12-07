use nazo_state::{DurableStore, WriteStore};
use std::{env, fs, path::Path, time::{Duration, Instant}};
fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(37) % 256) as u8).collect()
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let path = Path::new(&args[1]);
    let mut previous = None;
    for (label, bulk) in [("generic",false), ("bulk",true)] {
        let live = path.join(label);
        let db = WriteStore::open_with_shards(&live,8).unwrap();
        let mut last = None;
        for n in [0,1,64,127,128,255,4096,65536,65537] {
            let value = data(n);
            let old = if bulk {db.insert_bytes(vec![],value.clone())} else {db.insert(vec![],value.clone())}.unwrap();
            assert_eq!(old,last);
            last = Some(value);
        }
        db.written_prefix().unwrap().sync().unwrap();
        drop(db);
        let bytes = fs::read(live.join("state.wal")).unwrap();
        if let Some(prev) = &previous {assert_eq!(prev,&bytes);} else {previous = Some(bytes);}
        let db = DurableStore::<Vec<u8>,Vec<u8>>::open_with_shards(&live,8).unwrap();
        assert_eq!(db.read(&[][..], |v| v.cloned()).unwrap(),last);
        db.insert_until(vec![255],vec![18],Instant::now()+Duration::from_secs(60)).unwrap();
        assert_eq!(db.insert_bytes(vec![255],vec![42]).unwrap(),Some(vec![18]));
        db.checkpoint().unwrap();
        drop(db);
        let db = WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&live,8).unwrap();
        assert_eq!(db.read(&[255][..],|v|v.cloned()).unwrap(),Some(vec![42]));
        assert_eq!(db.read(&[][..],|v|v.cloned()).unwrap(),last);
    }
    println!("matched 9 Write WAL frames byte-for-byte; Sync recovery, TTL overwrite, Checkpoint, Write reopen passed");
}
