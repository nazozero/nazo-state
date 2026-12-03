use nazo_shard_persistence::{CheckpointMode, Config, Engine, WriteError};
use std::{io::{self,BufRead,Write}, path::Path, time::Instant};
fn cfg()->Config {Config{shards:8,snapshot_wal_bytes:32*1024,..Config::default()}}
fn key(k:usize)->Vec<u8>{ (k as u64).wrapping_mul(0x9e3779b97f4a7c15).to_le_bytes().to_vec() }
fn value(k:usize, rev:usize)->Vec<u8>{let mut v=vec![(k%239)as u8;4096];v[..8].copy_from_slice(&(k as u64).to_le_bytes());v[8..16].copy_from_slice(&(rev as u64).to_le_bytes());v}
fn put(db:&Engine,k:usize,v:usize){loop {match db.try_put(key(k),value(k,v)){Ok(())=>break,Err(WriteError::Full)=>std::thread::yield_now(),Err(e)=>panic!("{e}")}}}
fn rev(k:usize,g:usize)->usize{(1..=g).rev().find(|step|(0..3).any(|j|(step*19+j*31)%256==k)).unwrap_or(0)}
fn main(){
 let a:Vec<_>=std::env::args().collect();
 if a[1]=="restore" {
   let g=a[4].parse::<usize>().unwrap();
   let now=Instant::now();let db=Engine::restore_checkpoint(&a[2],&a[3],cfg()).unwrap(); let ns=now.elapsed().as_nanos();
   for k in 0..256{db.read(&key(k),|x|assert_eq!(x.unwrap(),value(k,rev(k,g))));}
   assert!(db.read(b"never-present",|x|x.is_none()));
   put(&db,256,1);db.flush_shard(db.shard_for(&key(256))).unwrap();db.close().unwrap();
   let reopened=Engine::open_sealed(&a[3],cfg()).unwrap();reopened.read(&key(256),|x|assert_eq!(x.unwrap(),value(256,1)));
   reopened.close().unwrap();println!("{ns}");return;
 }
 let src=Path::new(&a[2]);let live=src.join("live");let archive=src.join("archive");
 let db=Engine::open_sealed(&live,cfg()).unwrap();for k in 0..256{put(&db,k,0);}db.close().unwrap();
 let db=Engine::open_sealed(&live,cfg()).unwrap();let mode=if a[1]=="full"{CheckpointMode::FullCopy}else{CheckpointMode::ReuseSnapshot};
 for step in 0..5 {
   if step>0 {for j in 0..3{put(&db,(step*19+j*31)%256,step);}}
   eprintln!("SAVE_START_{step}");let now=Instant::now();let cut=db.save_checkpoint_with(&archive,mode).unwrap();let ns=now.elapsed().as_nanos();
   eprintln!("SAVE_END_{step}");assert_eq!(cut.iter().sum::<u64>(),256+3*step as u64);
   println!("{step} {ns}");io::stdout().flush().unwrap();let mut s=String::new();
   io::stdin().lock().read_line(&mut s).unwrap();assert_eq!(s.trim(),"next");
 }
 db.close().unwrap();
}
