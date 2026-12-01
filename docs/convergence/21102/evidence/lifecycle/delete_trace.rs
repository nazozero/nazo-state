//! Single-threaded allocation ledger. Reporting starts after tracing has stopped.
use nazo_state::{Change, Store};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
struct Watch;
#[global_allocator]
static ALLOCATOR: Watch = Watch;
static PHASE: AtomicUsize = AtomicUsize::new(0);
static N: AtomicUsize = AtomicUsize::new(0);
static DATA: [[AtomicUsize; 4]; 96] = [const { [const { AtomicUsize::new(0) }; 4] }; 96];
static OWNED: [AtomicUsize; 6] = [const { AtomicUsize::new(0) }; 6];
fn record(action: usize, size: usize, ptr: *mut u8) {
    let phase = PHASE.load(Relaxed);
    if phase == 0 {
        return;
    }
    let i = N.fetch_add(1, Relaxed);
    if i >= DATA.len() {
        std::process::abort()
    }
    let id = if action == 2 {
        OWNED
            .iter()
            .position(|slot| {
                slot.compare_exchange(ptr as usize, 0, Relaxed, Relaxed)
                    .is_ok()
            })
            .map_or(0, |i| i + 1)
    } else {
        0
    };
    for (slot, v) in DATA[i].iter().zip([phase, action, size, id]) {
        slot.store(v, Relaxed);
    }
}
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        record(1, l.size(), p);
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        record(2, l.size(), p);
        unsafe { System.dealloc(p, l) };
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let new = unsafe { System.realloc(p, l, n) };
        if !new.is_null() {
            record(3, n, new);
        }
        new
    }
}
fn main() {
    let api = std::env::args().nth(1).unwrap();
    let db = Store::with_shards(64, 1);
    for (i, byte) in [1, 2].into_iter().enumerate() {
        let k = vec![byte; 16];
        let v = vec![byte; 64];
        OWNED[i].store(k.as_ptr() as usize, Relaxed);
        OWNED[2 + i].store(v.as_ptr() as usize, Relaxed);
        db.insert(k, v);
    }
    let keys = || {
        std::array::from_fn::<_, 2, _>(|i| {
            let k = vec![(i + 1) as u8; 16];
            OWNED[4 + i].store(k.as_ptr() as usize, Relaxed);
            k
        })
    };
    PHASE.store(1, Relaxed);
    let removed = match api.as_str() {
        "static" => {
            let keys = keys();
            PHASE.store(2, Relaxed);
            db.transaction(keys, |entries| {
                (
                    [Change::Delete, Change::Delete],
                    entries.iter().filter(|v| v.is_some()).count(),
                )
            })
            .unwrap()
        }
        "dynamic" => {
            let keys = Vec::from(keys());
            PHASE.store(2, Relaxed);
            db.remove_many_owned(keys).unwrap()
        }
        _ => panic!("unknown API"),
    };
    PHASE.store(0, Relaxed);
    assert_eq!(removed, 2);
    assert_eq!(db.resident_len(), 0);
    assert!(OWNED.iter().all(|v| v.load(Relaxed) == 0));
    let names = [
        "untagged",
        "resident-key-1",
        "resident-key-2",
        "resident-value-1",
        "resident-value-2",
        "request-key-1",
        "request-key-2",
    ];
    println!("phase,action,bytes,owner");
    for row in &DATA[..N.load(Relaxed)] {
        let [phase, action, size, id] = row.each_ref().map(|v| v.load(Relaxed));
        println!(
            "{},{},{},{}",
            ["", "caller", "call"][phase],
            ["", "alloc", "free", "realloc"][action],
            size,
            names[id]
        );
    }
}
