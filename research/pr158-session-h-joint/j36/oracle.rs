//! Diagnostic only. Count System allocations separately from the timed program.
use nazo_state::{ByteStore,native::Native};
use std::{alloc::{System,Layout,GlobalAlloc},sync::atomic::{AtomicUsize,Ordering::Relaxed},time::Instant};
struct Count;
static NEW:AtomicUsize=AtomicUsize::new(0);
static FREED:AtomicUsize=AtomicUsize::new(0);
static BYTES:AtomicUsize=AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
   unsafe fn alloc(&self,l:Layout)->*mut u8 {
      NEW.fetch_add(1,Relaxed);BYTES.fetch_add(l.size(),Relaxed);
      unsafe{System.alloc(l)}
   }
   unsafe fn dealloc(&self,p:*mut u8,l:Layout) {
      FREED.fetch_add(1,Relaxed);unsafe{System.dealloc(p,l)}
   }
}
#[global_allocator]
static C:Count=Count;
fn main(){
 let label=std::env::args().nth(1).unwrap();
 let mut checks=0;
 for shards in [1,2,64,128,256,512,1024] {
   let s=ByteStore::new(shards);
   let db=Native::new(&s);
   let keys:Vec<_>=(0u16..128).map(|i|i.to_le_bytes()).collect();
   let mut expected=Vec::new();
   for (i,k) in keys.iter().enumerate(){
      expected.push(match i%6 {
        0=>{db.sadd(k,&[b"a"]).unwrap();None},
        1=>{db.set(k,&[255, i as u8]).unwrap();Some(vec![255,i as u8])},
        2=>{s.put(k,b"d",Some(Instant::now())).unwrap();None},
        3=>{db.set(k,b"").unwrap();Some(vec![])},
        4=>None,
        _=>{db.set(k,k).unwrap();Some(k.to_vec())}
      });
   }
   for width in (0..=65).chain([97,128]) {
       for step in [0,1,2,13,17,64] {
           let ids:Vec<_>=(0..width).map(|j|(width+step*j)&127).collect();
           let q:Vec<_>=ids.iter().map(|&j|keys[j].as_slice()).collect();
           let want:Vec<_>=ids.iter().map(|&j|expected[j].as_deref()).collect();
           let mut calls=0;
           db.mread(&q,|v|{calls+=1;assert_eq!(v,want);}).unwrap();
           assert_eq!(calls,1);
           let got=db.mget(&q).unwrap();
           assert_eq!(got.len(),width);
           for (value,needed) in got.into_iter().zip(&want) {assert_eq!(value.as_deref(),*needed);}
           checks+=1;
        }
   }
   assert_eq!(db.get(&keys[0]).unwrap_err().kind(),std::io::ErrorKind::InvalidInput);
   if shards!=256 {continue;}
   for (kind,slot) in [("typed",0),("binary",1),("empty",3),("absent",4),("plain",5),("mixed",6)] {
      for width in [4,16] {
       let q:Vec<_>=(0..width).map(|j|keys[if slot==6{j}else{slot}].as_slice()).collect();
       for borrowed in [true,false] {
          let run=||{
             if borrowed {db.mread(&q,|v|{std::hint::black_box(v);}).unwrap();}
             else{drop(std::hint::black_box(db.mget(&q).unwrap()));}
          };
          run();
          NEW.store(0,Relaxed);BYTES.store(0,Relaxed);FREED.store(0,Relaxed);
          run();
          let n=NEW.load(Relaxed);let f=FREED.load(Relaxed);let b=BYTES.load(Relaxed);
          assert_eq!(n,f);
          println!(r#"{{"arm":"{label}","kind":"{kind}","n":{width},"borrow":{borrowed},"allocs":{n},"drop":{f},"bytes":{b}}}"#);
       }
      }
   }
 }
 assert_eq!(checks,7*68*6);
 eprintln!("matched {label} {checks} mixed snapshots for each API");
}
