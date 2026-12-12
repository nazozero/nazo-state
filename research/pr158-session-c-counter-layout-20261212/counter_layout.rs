#![allow(dead_code,private_interfaces)]
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
use std::mem::{size_of,align_of,offset_of};
const BUCKETS:usize=32;
struct Counter {
    calls: AtomicU64,
    nanos: AtomicU64,
    failures: AtomicU64,
    rejected: AtomicU64,
    histogram: [AtomicU64; BUCKETS],
}
#[repr(C)]
struct CounterC {
    calls: AtomicU64,
    nanos: AtomicU64,
    failures: AtomicU64,
    rejected: AtomicU64,
    histogram: [AtomicU64; BUCKETS],
}
#[repr(align(64))]
struct CounterPadded {
    calls: AtomicU64,
    nanos: AtomicU64,
    failures: AtomicU64,
    rejected: AtomicU64,
    histogram: [AtomicU64; BUCKETS],
}
#[inline(never)]
#[unsafe(no_mangle)]
pub fn counter_hot(c:&Counter,nanos:u64,micros:u64) {
 c.calls.fetch_add(1,Relaxed);
 c.nanos.fetch_add(nanos,Relaxed);
 let bucket=(64-micros.max(1).leading_zeros()) as usize-1;
 c.histogram[bucket.min(BUCKETS-1)].fetch_add(1,Relaxed);
}
fn conflicts(base:usize,stride:usize,calls:usize,nanos:usize,hist:usize,bucket:usize)->Vec<(usize,usize)> {
 let mut pairs=Vec::new();
 for a in 0..16 {for b in a+1..16 {
  let ah=[base+a*stride+calls,base+a*stride+nanos,base+a*stride+hist+8*bucket];
  let bh=[base+b*stride+calls,base+b*stride+nanos,base+b*stride+hist+8*bucket];
  if ah.iter().any(|x|bh.iter().any(|y|x/64==y/64)){pairs.push((a,b));}
 }}pairs
}
fn main(){
 println!("counter size={} align={} calls={} nanos={} failures={} rejected={} histogram={}",size_of::<Counter>(),align_of::<Counter>(),offset_of!(Counter,calls),offset_of!(Counter,nanos),offset_of!(Counter,failures),offset_of!(Counter,rejected),offset_of!(Counter,histogram));
 println!("repr_c size={} align={} calls={} nanos={} histogram={}",size_of::<CounterC>(),align_of::<CounterC>(),offset_of!(CounterC,calls),offset_of!(CounterC,nanos),offset_of!(CounterC,histogram));
 println!("padded size={} align={} bytes_per_16={}",size_of::<CounterPadded>(),align_of::<CounterPadded>(),size_of::<[CounterPadded;16]>());
 let counters:Box<[Counter;16]>=Box::new(std::array::from_fn(|_|Counter{calls:AtomicU64::new(0),nanos:AtomicU64::new(0),failures:AtomicU64::new(0),rejected:AtomicU64::new(0),histogram:std::array::from_fn(|_|AtomicU64::new(0))}));
 let actual=counters.as_ptr() as usize%64;
 println!("allocated_base_mod64={actual} bytes_per_16={}",size_of::<[Counter;16]>());
 for base in [0,8,16,24,32,40,48,56] { for bucket in [0,1,4,8] {
  println!("overlap base={base} bucket={bucket} rust={:?} repr_c={:?}",conflicts(base,size_of::<Counter>(),offset_of!(Counter,calls),offset_of!(Counter,nanos),offset_of!(Counter,histogram),bucket),conflicts(base,size_of::<CounterC>(),offset_of!(CounterC,calls),offset_of!(CounterC,nanos),offset_of!(CounterC,histogram),bucket));
 }}
 counter_hot(&counters[0],std::hint::black_box(31),std::hint::black_box(1));
}
