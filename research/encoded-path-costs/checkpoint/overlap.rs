use nazo_state::WriteStore;
use std::{env, thread, time::{Duration,Instant}, sync::mpsc};
fn main() {
    let args: Vec<_> = env::args().collect();
    let mode = &args[1];
    let db = WriteStore::open_with_shards(&args[2], 1).unwrap();
    let key=0u64.to_le_bytes();
    assert!(db.read(&key, |v|v.is_some()).unwrap());
    let (s,r)=mpsc::sync_channel(0);
    let start=Instant::now();
    thread::scope(|scope| {
        let data=&db;
        let cut=scope.spawn(move || {
            s.send(()).unwrap();
            let t=start.elapsed().as_nanos();
            data.checkpoint().unwrap();
            (t,start.elapsed().as_nanos())
        });
        r.recv().unwrap();
        thread::sleep(Duration::from_millis(1));
        let queued=(mode=="writer").then(||scope.spawn(||db.put(b"writer",b"ok",None).unwrap()));
        if queued.is_some(){thread::sleep(Duration::from_micros(250));}
        let a=start.elapsed().as_nanos();
        if mode=="barrier" {db.sync().unwrap()} else {db.read(&key, |v|assert!(v.is_some())).unwrap();}
        let b=start.elapsed().as_nanos();
        let (c,d)=cut.join().unwrap();
        if let Some(w)=queued{w.join().unwrap();}
        println!("{c},{d},{a},{b}");
    });
    drop(db);
    let db=WriteStore::open_with_shards(&args[2],1).unwrap();
    db.read(&key,|v|assert!(v.is_some())).unwrap();
    if mode=="writer" {db.read(b"writer", |v|assert_eq!(v,Some(&b"ok"[..]))).unwrap();}
}
