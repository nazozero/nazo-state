use nazo_state::{ByteStore,Change,Store};
use std::alloc::{GlobalAlloc,Layout,System};
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering::Relaxed};
use std::hint::black_box;

struct Meter;
#[global_allocator] static ALLOC:Meter=Meter;
static ACTIVE:AtomicBool=AtomicBool::new(false);
static ALLOCS:AtomicUsize=AtomicUsize::new(0);
static BYTES:AtomicUsize=AtomicUsize::new(0);
static FREES:AtomicUsize=AtomicUsize::new(0);
unsafe impl GlobalAlloc for Meter{
 unsafe fn alloc(&self,l:Layout)->*mut u8{
    if ACTIVE.load(Relaxed){ALLOCS.fetch_add(1,Relaxed);BYTES.fetch_add(l.size(),Relaxed);}
    unsafe{System.alloc(l)}
 }
 unsafe fn dealloc(&self,p:*mut u8,l:Layout){
    if ACTIVE.load(Relaxed){FREES.fetch_add(1,Relaxed);}
    unsafe{System.dealloc(p,l)}
 }
}
fn main(){
 let args:Vec<_>=std::env::args().collect();let arm=args[1].as_str();let cmd=args[2].as_str();
 let db=ByteStore::new(8);let typed=Store::with_shards(0,8);
 let mut keys=Vec::new();
 for i in 0u128..8192{
    let k=i.wrapping_mul(0xf397_38d2_a217_9cd1).to_le_bytes();keys.push(k);
    if arm=="typed"{typed.insert(k,vec![1;64]);}else{db.set(&k,&[1;64]);}
 }
 ACTIVE.store(true,Relaxed);
 for i in 0..65536 {
    let k=&keys[i*3583%8192];let value=[if i/8192%2==0{2}else{1};64];
    match (arm,cmd) {
     ("typed","rmw")=>{let x=typed.insert(*k,value.to_vec()).unwrap();assert_ne!(black_box(x[0]),value[0]);}
     ("legacy","rmw")=>{let x=db.update(k,|o|(Change::set(value.to_vec()),o.unwrap().value.to_vec())).unwrap();assert_ne!(black_box(x[0]),value[0]);}
     ("new","rmw")=>{let x=db.insert(k,&value).unwrap();assert_ne!(black_box(x[0]),value[0]);}
     ("typed","xx")=>assert!(typed.update(*k,|o|if o.is_some(){(Change::set(value.to_vec()),true)}else{(Change::Keep,false)})),
     ("legacy","xx")=>assert!(db.update(k,|o|if o.is_some(){(Change::set(value.to_vec()),true)}else{(Change::Keep,false)}).unwrap()),
     ("new","xx")=>assert!(db.replace_if_present(k,&value)),
     ("typed","exists")=>assert!(black_box(typed.read(k,|v|v.is_some()))),
     ("legacy","exists")=>assert!(black_box(db.get(k,|v|v.is_some()).unwrap())),
     ("new","exists")=>assert!(black_box(db.contains_key(k))),
     _=>unreachable!()
    }
 }
 ACTIVE.store(false,Relaxed);
 println!("{} {} 65536 {} {} {}",arm,cmd,ALLOCS.load(Relaxed),FREES.load(Relaxed),BYTES.load(Relaxed));
}
