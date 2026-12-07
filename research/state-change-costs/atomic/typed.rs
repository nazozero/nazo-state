use nazo_state::{Change, PersistentStore};
use std::{io, sync::Arc, time::Instant};

#[cfg(count_alloc)]
mod alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    pub struct Count;
    pub static ON: AtomicBool = AtomicBool::new(false);
    pub static CALLS: AtomicUsize = AtomicUsize::new(0);
    pub static BYTES: AtomicUsize = AtomicUsize::new(0);
    pub static EIGHT: AtomicUsize = AtomicUsize::new(0);
    fn note(size: usize) {
        if ON.load(Relaxed) {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(size, Relaxed);
            if size == 8 { EIGHT.fetch_add(1, Relaxed); }
        }
    }
    unsafe impl GlobalAlloc for Count {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 { note(l.size()); unsafe { System.alloc(l) } }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) { unsafe { System.dealloc(p, l) } }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            note(n); unsafe { System.realloc(p, l, n) }
        }
    }
}
#[cfg(count_alloc)]
#[global_allocator]
static ALLOC: alloc::Count = alloc::Count;
fn run<const SYNC: bool>(path: &str, n: usize, width: usize, owned: bool) -> io::Result<()> {
    let keys: Vec<Vec<u8>> = (0..64).map(|i| {
        let mut key=vec![42; width]; key[0]=i; key
    }).collect();
    let db = Arc::new(PersistentStore::<SYNC>::open_with_shards(path, 8)?);
    let numbers = db.typed::<[u8],u64>();
    let strings = db.typed::<[u8],String>();
    for key in &keys {
        if owned { strings.set_owned(key, "0".repeat(32))?; } else { numbers.set_owned(key, 0)?; }
    }
    let start = Instant::now();
    #[cfg(count_alloc)] alloc::ON.store(true, std::sync::atomic::Ordering::Relaxed);
    for i in 0..n {
        let key=&keys[i%64];
        if owned {
            strings.update(key, |old| {
                let mut v = old.unwrap().value.to_owned();
                v.replace_range(0..1, if i/64%2==0 {"1"} else {"0"});
                Ok((Change::set(v), ()))
            })?;
        } else {
            numbers.update(key, |old| {
                let v=old.unwrap().value+1;
                assert_eq!(v, i as u64/64+1);
                Ok((Change::set(v), ()))
            })?;
        }
    }
    #[cfg(count_alloc)] alloc::ON.store(false, std::sync::atomic::Ordering::Relaxed);
    let nanos=start.elapsed().as_nanos();
    drop(numbers); drop(strings); drop(db);
    let recovered=Arc::new(PersistentStore::<SYNC>::open_with_shards(path,8)?);
    let numbers=recovered.typed::<[u8],u64>();
    let strings=recovered.typed::<[u8],String>();
    for (k, key) in keys.iter().enumerate() {
        let cnt=(n+63-k)/64;
        if owned {
            let mut expected="0".repeat(32);
            if cnt%2==1 { expected.replace_range(0..1, "1"); }
            assert!(strings.read(key, |s| s==Some(expected.as_str()))?);
        } else { assert_eq!(numbers.read(key, |v|v)?, Some(cnt as u64)); }
    }
    #[cfg(count_alloc)] {
        use std::sync::atomic::Ordering::Relaxed;
        println!("{nanos} {} {} {}", alloc::CALLS.load(Relaxed), alloc::BYTES.load(Relaxed), alloc::EIGHT.load(Relaxed));
    }
    #[cfg(not(count_alloc))] println!("{nanos}");
    Ok(())
}
fn main() -> io::Result<()> {
    let args:Vec<_>=std::env::args().collect();
    if args[1]=="sync" { run::<true>(&args[2], args[3].parse().unwrap(), args[4].parse().unwrap(), args[5]=="owned") }
    else { run::<false>(&args[2], args[3].parse().unwrap(), args[4].parse().unwrap(), args[5]=="owned") }
}
