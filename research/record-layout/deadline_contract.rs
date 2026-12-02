//! Allocator and full-range public API diagnostic, outside production source.
use nazo_state::{Change, Store};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

struct Counted;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counted = Counted;

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, SeqCst);
        BYTES.fetch_add(layout.size(), SeqCst);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        FREES.fetch_add(1, SeqCst);
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn counts() -> [usize; 3] {
    [ALLOCS.load(SeqCst), BYTES.load(SeqCst), FREES.load(SeqCst)]
}

#[inline(never)]
fn measure<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let before = counts();
    let result = std::hint::black_box(f());
    let after = counts();
    println!("{name},{},{},{}", after[0]-before[0], after[1]-before[1], after[2]-before[2]);
    result
}

#[inline(never)]
fn expire(store: &Store<u64, u64>, key: u64, deadline: Option<Instant>) -> bool {
    std::hint::black_box(store).set_expiration(&key, std::hint::black_box(deadline))
}


fn main() {
    drop(measure("positive_control", || std::hint::black_box(Vec::<u8>::with_capacity(73))));
    let store = Store::with_shards(8, 1);
    let now = Instant::now();
    let future = now.checked_add(Duration::from_secs(1 << 55)).unwrap();
    let past = now.checked_sub(Duration::from_secs(1 << 55)).unwrap();
    store.insert(10u64, 11u64);
    assert!(measure("first_ttl_far", || expire(&store,10,Some(future))));
    let still_far=future.checked_add(Duration::from_nanos(123)).unwrap();
    assert!(measure("renew_ttl_far", || expire(&store,10,Some(still_far))));
    assert_eq!(store.update(10, |v| (Change::Keep, v.unwrap().expires_at)), Some(still_far));
    let read = store.read_many_dyn(&[&10,&20,&10], |v| v.iter().map(|n| n.copied()).collect::<Vec<_>>()).unwrap();
    assert_eq!(read, [Some(11), None, Some(11)]);
    assert!(measure("clear_ttl",|| expire(&store,10,None)));
    assert_eq!(store.update(10, |v| (Change::Keep, v.unwrap().expires_at)), None);
    assert_eq!(measure("insert_ttl_far", || store.insert_until(20,22,future)),None);
    assert_eq!(store.transaction([10,20], |v| ([Change::Keep,Change::Keep],v[1].unwrap().expires_at)).unwrap(), Some(future));
    assert_eq!(measure("remove_ttl", || store.remove(&20)),Some(22));
    store.insert_until(20,22,past);
    assert_eq!(store.read(&20, |v| v.copied()),None);
    assert_eq!(store.resident_len(),2);
    assert_eq!(store.remove_many_owned(vec![10,20]),Ok(1));
    assert_eq!(store.resident_len(),0);
    println!("verified_exact_far_deadline_and_nonrevival,1");
}
