//! Public API probe. Build twice to keep allocation instrumentation outside timing windows.
#![allow(unexpected_cfgs)]
use nazo_state::{ByteStore, Codec, TypedStore, MAX_READ_KEYS};
use std::{cell::Cell, hint::black_box, io, sync::{Arc, atomic::{AtomicUsize,Ordering}}, time::Instant};
#[cfg(count_alloc)]
mod allocations {
    use std::{alloc::{GlobalAlloc,Layout,System}, sync::atomic::{AtomicU64,Ordering::Relaxed}};
    struct Counter;
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    #[global_allocator] static GLOBAL: Counter = Counter;
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self,l:Layout)->*mut u8 {
            CALLS.fetch_add(1,Relaxed); BYTES.fetch_add(l.size() as u64,Relaxed);
            unsafe {System.alloc(l)}
        }
        unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {
            CALLS.fetch_add(1,Relaxed); BYTES.fetch_add(n as u64,Relaxed);
            unsafe {System.realloc(p,l,n)}
        }
        unsafe fn dealloc(&self,p:*mut u8,l:Layout){unsafe {System.dealloc(p,l)}}
    }
    pub fn sample()->(u64,u64){(CALLS.load(Relaxed), BYTES.load(Relaxed))}
}
#[cfg(not(count_alloc))]
mod allocations {pub fn sample()->(u64,u64){(0,0)}}
#[repr(C)] struct Timespec {seconds:i64,nanos:i64}
unsafe extern "C" {fn clock_gettime(clock:i32, out:*mut Timespec)->i32;}
fn cpu()->u64 {
    let mut t=Timespec{seconds:0,nanos:0};
    assert_eq!(unsafe{clock_gettime(3,&mut t)},0);
    t.seconds as u64*1_000_000_000+t.nanos as u64
}
struct Key {raw:Arc<ByteStore>, id:u8, reject:bool, encoded:AtomicUsize, views:AtomicUsize, retired:AtomicUsize}
struct Wire<'a> {key:&'a Key, viewed:Cell<bool>}
impl AsRef<[u8]> for Wire<'_> {
    fn as_ref(&self)->&[u8] {
        assert!(!self.viewed.replace(true),"AsRef called twice for a position");
        self.key.views.fetch_add(1,Ordering::Relaxed);
        self.key.raw.set(b"reentrant",b"view");
        std::slice::from_ref(&self.key.id)
    }
}
impl From<Wire<'_>> for Vec<u8>{fn from(w:Wire<'_>)->Self{w.as_ref().to_vec()}}
impl Drop for Wire<'_>{fn drop(&mut self){self.key.retired.fetch_add(1,Ordering::Relaxed); self.key.raw.set(b"reentrant",b"dropped");}}
impl Codec for Key {
    type Encoded<'a>=Wire<'a>; type View<'a>=&'a [u8];
    fn encode(&self)->io::Result<Wire<'_>>{
        self.encoded.fetch_add(1,Ordering::Relaxed);
        if self.reject{return Err(io::ErrorKind::InvalidData.into())}
        Ok(Wire{key:self,viewed:Cell::new(false)})
    }
    fn decode(v:&[u8])->io::Result<&[u8]>{Ok(v)}
}
fn contracts(shards:usize) {
    let raw=Arc::new(ByteStore::new(shards));
    let typed=TypedStore::<Key,[u8]>::from_bytes(raw.clone());
    let k=|id,reject| Key{raw:raw.clone(),id,reject,encoded:0.into(),views:0.into(),retired:0.into()};
    let a=k(1,false);let absent=k(2,false);let malformed=k(3,true);
    raw.set(&[1],b"good");
    typed.read_many(&[&a,&absent,&a],|v| {
        assert_eq!(v.get(0)?,Some(&b"good"[..]));assert_eq!(v.get(1)?,None);
        assert_eq!(v.project(2,|b|Ok(&b[1..]))?,Some(&b"ood"[..]));Ok(())
    }).unwrap();
    assert_eq!(typed.read_many(&[&a,&malformed,&absent],|_|Ok(())).unwrap_err().kind(),io::ErrorKind::InvalidData);
    assert_eq!(typed.read_many(&[&a; MAX_READ_KEYS+1],|_|Ok(())).unwrap_err().kind(),io::ErrorKind::InvalidInput);
    assert_eq!([&a,&absent,&malformed].map(|x|[x.encoded.load(Ordering::Relaxed),x.views.load(Ordering::Relaxed),x.retired.load(Ordering::Relaxed)]),[[3,2,3],[1,1,1],[1,0,0]]);
    typed.read_many(&[],|v|{assert!(v.is_empty());Ok(())}).unwrap();
}
#[inline(never)]
fn stack_address()->usize{
    let byte=0u8;
    std::ptr::from_ref(std::hint::black_box(&byte)) as usize
}
// Capture live call depth at callback entry. Temporary peaks during encoding are outside this sample.
#[inline(never)]
fn stack_depth(shards:usize,width:usize)->usize{
    let raw=Arc::new(ByteStore::new(shards));
    let typed=TypedStore::<u64,[u8]>::from_bytes(raw);
    let vals:Vec<_>=(0..width as u64).collect();let keys:Vec<_>=vals.iter().collect();
    let before=black_box(stack_address());
    let during=typed.read_many(black_box(&keys),|v|{black_box(v.len());Ok(black_box(stack_address()))}).unwrap();
    black_box(before.abs_diff(during))
}
fn main(){
    let args:Vec<String>=std::env::args().collect();
    if args[1]=="depth" {for s in [1,64] {for width in [0,1,2,4,8,16,32,64] {
        println!("{s},{width},{}",stack_depth(s,width));
    }} return}
    if args[1]=="contracts" {for s in [1,64]{contracts(s)} println!("reentrant AsRef and Drop, ordering, missing, duplicate, failed encode, empty and bound passed");return}
    let mode=&args[1];let shards:usize=args[2].parse().unwrap();let width:usize=args[3].parse().unwrap();let n:usize=args[4].parse().unwrap();
    let raw=Arc::new(ByteStore::new(shards));let typed=TypedStore::<u64,[u8]>::from_bytes(raw.clone());
    let vals:Vec<_>=(0..width as u64).collect();
    for &k in &vals{typed.set(&k,&[k as u8;32]).unwrap();}
    let keys:Vec<_>=vals.iter().collect();let encs:Vec<_>=vals.iter().map(|k|k.to_le_bytes()).collect();let wire:Vec<_>=encs.iter().map(|v|&v[..]).collect();
    let read=|| ->u64 {
        if mode=="typed"{typed.read_many(black_box(&keys),|view|{
            let mut sum=0;for i in 0..view.len(){sum+=view.project(i,|v|Ok(v[0] as u64))?.unwrap();}Ok(sum)
        }).unwrap()}else{raw.read_many_dyn(black_box(&wire),|values|values.iter().map(|v|v.unwrap()[0] as u64).sum()).unwrap()}
    };
    let expected=(width*width.saturating_sub(1)/2)as u64;
    for _ in 0..128{assert_eq!(black_box(read()),expected);}
    let mut samples=Vec::with_capacity(n.div_ceil(32));let mut result=0;
    let start=Instant::now();let c=cpu();let (ac,ab)=allocations::sample();
    for i in 0..n{let t=(i%32==0).then(Instant::now);result+=black_box(read());if let Some(t)=t{samples.push(t.elapsed().as_nanos() as u64)}}
    let (bc,bb)=allocations::sample();let cost=cpu()-c;let wall=start.elapsed().as_nanos();
    assert_eq!(result,n as u64*expected);samples.sort_unstable();
    let p=|k:usize|samples[(samples.len()*k).div_ceil(1000)-1];
    println!("{mode},{shards},{width},{n},{wall},{cost},{},{},{},{},{}",bc-ac,bb-ab,p(990),p(999),samples.len());
}
