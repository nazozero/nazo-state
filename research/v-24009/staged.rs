use nazo_state::{FixedClock, WriteStore};
use std::alloc::{GlobalAlloc,Layout,System};
use std::{env,fs::File,io,path::Path,sync::atomic::{AtomicUsize,Ordering::Relaxed}};
struct Count;
static LIVE:AtomicUsize=AtomicUsize::new(0);
static HIGH:AtomicUsize=AtomicUsize::new(0);
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self,l:Layout)->*mut u8{
        let p=unsafe{System.alloc(l)};
        if !p.is_null(){let n=LIVE.fetch_add(l.size(),Relaxed)+l.size();HIGH.fetch_max(n,Relaxed);}
        p
    }
    unsafe fn dealloc(&self,p:*mut u8,l:Layout){LIVE.fetch_sub(l.size(),Relaxed);unsafe{System.dealloc(p,l)}}
}
#[global_allocator]static ALLOC:Count=Count;
fn main()->io::Result<()>{
    let d=env::args().nth(1).unwrap();let d=Path::new(&d);
    for i in 0..3{
        let start=LIVE.load(Relaxed);HIGH.store(start,Relaxed);
        let r=WriteStore::<Vec<u8>,Vec<u8>>::open_bytes_with_shards_and_clock(d,64,FixedClock::new());
        assert_eq!(r.err().unwrap().kind(),io::ErrorKind::InvalidData);
        let end=LIVE.load(Relaxed);let peak=HIGH.load(Relaxed);
        if i>0{assert_eq!(start,end);assert!(peak-start>65536);}
        File::open(d.join(".lock"))?.try_lock().map_err(io::Error::other)?;
        println!("attempt={i} delta={} peak_above_start={} directory_reacquired",end as isize-start as isize,peak-start);
    }
    Ok(())
}

