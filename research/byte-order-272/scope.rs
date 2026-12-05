use std::{cell::Cell,time::Instant};
thread_local!{
 static ACTIVE:Cell<bool>=const{Cell::new(false)};
 static TOTAL:Cell<[u64;8]>=const{Cell::new([0;8])};
}
pub fn active(b:bool){ACTIVE.set(b)}
pub fn sum(i:usize,n:u64){TOTAL.update(|mut a|{a[i]+=n;a})}
pub fn measured<R>(i:usize,f:impl FnOnce()->R)->R{
 if !ACTIVE.get(){return f()}
 let begin=Instant::now();let v=f();let end=Instant::now();sum(i,(end-begin).as_nanos() as u64);v
}
pub fn prepare(value:&[u8])->Vec<u8>{
 let mut v=measured(0,||Vec::<u8>::with_capacity(value.len()));
 measured(1,||v.extend_from_slice(value));v
}
pub fn finish(){let a=TOTAL.get();eprintln!("PHASES {:?}",a)}
