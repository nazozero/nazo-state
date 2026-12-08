// File-level policy test via the public byte store. Every byte forgotten by
// the kernel hint is overwritten before ownership is handed back to the store.
use nazo_state::ByteStore;
use std::{env, fs, time::Instant};
unsafe extern "C" { fn getpagesize()->i32; fn madvise(p:*mut std::ffi::c_void, bytes:usize, advice:i32)->i32; }
fn evict(v:&mut [u8],lazy:bool){
    // SAFETY: exclusive allocated region, rounded inward to complete pages;
    // retained bytes have no reader and are logically discarded by the caller.
    let page=unsafe{getpagesize()}as usize;assert!(page.is_power_of_two());
    let addr=v.as_mut_ptr();let offset=addr.align_offset(page);
    let bytes=v.len().saturating_sub(offset)/page*page;
    if bytes>0 {assert_eq!(unsafe{madvise(addr.add(offset).cast(),bytes,if lazy{8}else{4})},0);}
}
fn memory()->(u64,u64){ let s=fs::read_to_string("/proc/self/smaps_rollup").unwrap();let get=|k:&str|s.lines().find(|l|l.starts_with(k)).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap();(get("Pss:"),get("LazyFree:")) }
fn minflt()->u64{fs::read_to_string("/proc/self/stat").unwrap().rsplit_once(')').unwrap().1.split_whitespace().nth(7).unwrap().parse().unwrap()}
fn main(){
    let a:Vec<_>=env::args().collect();let mode=&a[1];let width:usize=a[2].parse().unwrap();let burst:usize=a[3].parse().unwrap();let clients:usize=a[4].parse().unwrap();let cycles:usize=a[5].parse().unwrap();
    let db=ByteStore::new(64);let sources:[Vec<u8>;2]=std::array::from_fn(|i|(0..width).map(|n|(n+i*71)as u8).collect());
    let mut slots:Vec<Option<Vec<u8>>>=(0..clients).map(|_|None).collect();
    let mut samples=Vec::new();let (begin,_)=memory();let flt=minflt();let start=Instant::now();
    for r in 0..cycles{
        let t=Instant::now();
        for (client,slot) in slots.iter_mut().enumerate(){
            for j in 0..burst{let k=((client*burst+j) as u64).to_le_bytes();let src=&sources[(r+j)%2];
                if let Some(mut old)=slot.take(){old.copy_from_slice(src);assert!(db.insert_bytes(&k,old).is_none());}else{db.set(&k,src);}
            }
            for j in 0..burst {
                let k=((client*burst+j)as u64).to_le_bytes();
                let v=db.take(&k).unwrap();assert_eq!(v.len(),width);assert_eq!(&v[..16],&sources[(r+j)%2][..16]);assert_eq!(v[width-1],sources[(r+j)%2][width-1]);
                if slot.is_none() && mode!="drop" {let mut v=v;if mode=="lazy"||mode=="discard"{evict(&mut v,mode=="lazy");}*slot=Some(v);}
            }
        }
        samples.push(t.elapsed().as_nanos());
    }
    let elapsed=start.elapsed().as_nanos();let faults=minflt()-flt;let (idle,lazy)=memory();drop(slots);let (released,_)=memory();samples.sort_unstable();
    println!("{elapsed},{},{faults},{begin},{idle},{lazy},{released}",samples[(samples.len()*99).div_ceil(100)-1]);
}