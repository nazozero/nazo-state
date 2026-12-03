use std::{alloc::{GlobalAlloc, Layout, System},env,sync::atomic::{AtomicBool,AtomicU64,Ordering::Relaxed}};
use nazo_state::WriteStore;
struct Counting;
static ON: AtomicBool=AtomicBool::new(false);
static ALLOC: AtomicU64=AtomicU64::new(0);
static REALLOC: AtomicU64=AtomicU64::new(0);
#[global_allocator] static GLOBAL: Counting=Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        if ON.load(Relaxed){ALLOC.fetch_add(1,Relaxed);}
        unsafe {System.alloc(l)}
    }
    unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {
        if ON.load(Relaxed){REALLOC.fetch_add(1,Relaxed);}
        unsafe {System.realloc(p,l,n)}
    }
    unsafe fn dealloc(&self,p:*mut u8,l:Layout) {unsafe{System.dealloc(p,l)}}
}
fn main() {
    let args:Vec<_>=env::args().collect();
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&args[1],8).unwrap();
    let sz:usize=args[2].parse().unwrap();
    let make=|i:u64|((i%256).to_le_bytes().to_vec(),vec![i as u8;sz]);
    for i in 0..256 {let(k,v)=make(i);db.insert_bytes(k,v).unwrap();}
    db.written_prefix().unwrap().sync().unwrap();
    let pairs:Vec<_>=(0..8192).map(make).collect();
    ON.store(true,Relaxed);
    for (k,v) in pairs { drop(db.insert_bytes(k,v).unwrap().unwrap()); }
    db.written_prefix().unwrap().sync().unwrap();
    ON.store(false,Relaxed);
    drop(db);
    let db=WriteStore::<Vec<u8>,Vec<u8>>::open_with_shards(&args[1],8).unwrap();
    for i in 0u64..256 {db.read(i.to_le_bytes().as_slice(),|v| assert!(v.unwrap().iter().all(|&x|x==i as u8))).unwrap();}
    println!("bytes={sz} operations=8192 alloc={} realloc={} verified=256",ALLOC.load(Relaxed),REALLOC.load(Relaxed));
}
