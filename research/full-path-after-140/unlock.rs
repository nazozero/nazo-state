//! On deallocation of the watched row, ask an independent reader to read the
//! just-installed value. A watchdog releases the allocator after 100 ms.
use nazo_state::ByteStore;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};
struct Watch;
#[global_allocator]
static ALLOC: Watch = Watch;
static ADDRESS: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicBool = AtomicBool::new(false);
static READ: AtomicBool = AtomicBool::new(false);
static BEFORE_TIMEOUT: AtomicBool = AtomicBool::new(false);
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if p as usize == ADDRESS.load(SeqCst) {
            ADDRESS.store(0, SeqCst);
            FREED.store(true, SeqCst);
            let start = Instant::now();
            while !READ.load(SeqCst) && start.elapsed() < Duration::from_millis(100) {
                std::thread::yield_now();
            }
            BEFORE_TIMEOUT.store(READ.load(SeqCst), SeqCst);
        }
        unsafe { System.dealloc(p, l) }
    }
}
fn main() {
    let k = vec![0x86; std::env::args().nth(1).unwrap().parse().unwrap()];
    let db = Arc::new(ByteStore::new(1));
    db.set(&k, &vec![0xac; 524288]);
    let ptr = db.read(&k, |v| v.unwrap().as_ptr() as usize);
    db.expire(&k, Some(Instant::now())).unwrap();
    let reader = db.clone();
    let key = k.clone();
    let t = std::thread::spawn(move || {
        while !FREED.load(SeqCst) {
            std::thread::yield_now();
        }
        assert_eq!(reader.read(&key, |v| v.map(|x| x[0])), Some(0x76));
        READ.store(true, SeqCst);
    });
    ADDRESS.store(ptr, SeqCst);
    assert!(db.insert(&k, &[0x76]).is_none());
    t.join().unwrap();
    println!("{}", BEFORE_TIMEOUT.load(SeqCst));
}
