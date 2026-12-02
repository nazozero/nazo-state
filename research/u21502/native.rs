use nazo_state::WriteStore;
use std::{env, fs, path::PathBuf, thread, sync::{Arc,mpsc},time::{Duration,Instant}};
use std::os::unix::fs::MetadataExt;
use std::io::Write;

fn main() {
    let args: Vec<String> = env::args().collect();
    let root=PathBuf::from(&args[1]); let mode=&args[2]; let db=root.join("db");
    let store=Arc::new(WriteStore::<u64, Vec<u8>>::open(&db).unwrap());
    let begin=Instant::now();
    for k in 0..1024 {store.insert(k,vec![0;4096]).unwrap();}
    store.sync().unwrap();
    let setup_ns=begin.elapsed().as_nanos();
    let work=Instant::now();
    for n in 0..4096 {store.insert(n%1024,vec![(n/1024+1) as u8;4096]).unwrap();}
    let write_ns=work.elapsed().as_nanos();
    let prefix=store.written_prefix().unwrap();
    let sequence=prefix.sequence();
    let size=|p:PathBuf| {let m=fs::metadata(p).unwrap();(m.len(),m.blocks()*512)};
    let old=size(db.join("state.wal"));
    if mode=="before" || mode=="direct" {
        let barrier_ns=if mode=="before" {let t=Instant::now(); prefix.sync().unwrap();t.elapsed().as_nanos()} else {0};
        let t=Instant::now();store.checkpoint().unwrap();let checkpoint_ns=t.elapsed().as_nanos();
        println!("cost {setup_ns} {write_ns} {barrier_ns} {checkpoint_ns} {sequence} {} {}",old.0,old.1);
    } else {
        fs::write(root.join("armed"),b"1").unwrap();
        let owner=Arc::clone(&store);
        let is_checkpoint=mode=="checkpoint";
        let actor=thread::spawn(move || if is_checkpoint {owner.checkpoint().unwrap()}else{owner.written_prefix().unwrap().sync().unwrap()});
        let start=Instant::now();
        while !root.join("reached").exists() {assert!(start.elapsed()<Duration::from_secs(6));thread::sleep(Duration::from_millis(1));}
        if is_checkpoint {let new=size(db.join("checkpoint.tmp"));println!("coexist {} {} {} {}",old.0,old.1,new.0,new.1);}
        let tasks:Vec<&'static str>=match mode.as_str() {
            "readwrite" => vec!["read","write"], "maintenance" => vec!["checkpoint"],
            "checkpoint" => vec!["read","write","barrier"], _=>panic!()
        };
        // First read alone while the held barrier owns no shard. This distinguishes
        // it from any later writer which can hold its shard while waiting for the journal.
        if mode=="readwrite" {assert_eq!(store.read(&999,|v|v.unwrap()[0]).unwrap(),4);println!("initial_read_completed 1");}
        let (beg,entered)=mpsc::channel();let (sent,finished)=mpsc::channel();let mut handles=Vec::new();
        for &op in &tasks {
            let db=Arc::clone(&store);let beg=beg.clone();let sent=sent.clone();
            handles.push(thread::spawn(move||{
                beg.send(op).unwrap();
                match op {"read"=>{assert_eq!(db.read(&999,|v|v.unwrap()[0]).unwrap(),4);},
                    "write"=>{db.insert(7,vec![9;4096]).unwrap();}, "barrier"=>db.sync().unwrap(),
                    "checkpoint"=>db.checkpoint().unwrap(),_=>unreachable!()}
                sent.send(op).unwrap();
            }));
        }
        for _ in &tasks {entered.recv_timeout(Duration::from_secs(2)).unwrap();}
        thread::sleep(Duration::from_millis(100));
        let early:Vec<_>=finished.try_iter().collect();
        println!("held {:?} prior_to_release {:?} observed_ns {}",tasks,early,start.elapsed().as_nanos());
        std::io::stdout().flush().unwrap();
        fs::write(root.join("release"),b"1").unwrap(); actor.join().unwrap();
        for h in handles {h.join().unwrap();}
        let later:Vec<_>=finished.try_iter().collect();assert_eq!(early.len()+later.len(),tasks.len());
        println!("after_release {:?}",later);
        store.sync().unwrap();
    }
    let final_bytes=size(db.join("state.wal"));let t=Instant::now();drop(store);let drop_ns=t.elapsed().as_nanos();
    let t=Instant::now();let reopened=WriteStore::<u64, Vec<u8>>::open(&db).unwrap();let open_ns=t.elapsed().as_nanos();
    assert_eq!(reopened.resident_len().unwrap(),1024);
    for k in 0..1024 {let b=if (mode=="readwrite"||mode=="checkpoint")&&k==7 {9}else{4};
        assert!(reopened.read(&k,|v|v==Some(&vec![b;4096])).unwrap());}
    println!("final {} {} {drop_ns} {open_ns} {} 1024", final_bytes.0,final_bytes.1,t.elapsed().as_nanos());
}
