//! Cold attribution only. The original zero-live resource gate stays failed.
//! Run core/deps/control in separate processes. No warm-up or cost subtraction.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::{Cell, UnsafeCell},
    hint::{black_box, spin_loop},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

const CAP: usize = 512;
#[derive(Clone, Copy)]
struct Entry {
    ptr: usize,
    size: usize,
    align: usize,
    phase: usize,
    live: bool,
}
const EMPTY: Entry = Entry { ptr: 0, size: 0, align: 0, phase: 0, live: false };
#[derive(Clone, Copy)]
struct Data {
    entries: [Entry; CAP],
    len: usize,
    bad: bool,
}
impl Data {
    fn add(&mut self, ptr: *mut u8, layout: Layout, phase: usize) {
        if phase == 0 || ptr.is_null() { return; }
        if self.len == CAP || self.entries[..self.len].iter().any(|e| e.live && e.ptr == ptr as usize) {
            self.bad = true;
            return;
        }
        self.entries[self.len] = Entry { ptr: ptr as usize, size: layout.size(), align: layout.align(), phase, live: true };
        self.len += 1;
    }
    fn retire(&mut self, ptr: *mut u8) -> Option<Entry> {
        let entry = self.entries[..self.len].iter_mut().rev().find(|e| e.live && e.ptr == ptr as usize)?;
        let previous = *entry;
        entry.live = false;
        Some(previous)
    }
}
struct Ledger(UnsafeCell<Data>);
// All accesses, including snapshots, hold LOCK; references never escape it.
// Hooks only scan fixed storage and call System; they cannot format or allocate
// through this allocator recursively. System does not reenter GlobalAlloc.
unsafe impl Sync for Ledger {}
static LEDGER: Ledger = Ledger(UnsafeCell::new(Data { entries: [EMPTY; CAP], len: 0, bad: false }));
static LOCK: AtomicBool = AtomicBool::new(false);
fn locked<R>(f: impl FnOnce(&mut Data) -> R) -> R {
    while LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() { spin_loop(); }
    struct Unlock;
    impl Drop for Unlock { fn drop(&mut self) { LOCK.store(false, Ordering::Release); } }
    let _unlock = Unlock;
    // SAFETY: acquire/release exclusion above protects the entire Data object.
    f(unsafe { &mut *LEDGER.0.get() })
}
thread_local! { static PHASE: Cell<usize> = const { Cell::new(0) }; }
fn current_phase() -> usize { PHASE.try_with(Cell::get).unwrap_or(0) }
fn phase<R>(id: usize, f: impl FnOnce() -> R) -> R {
    PHASE.set(id);
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { PHASE.set(0); } }
    let _reset = Reset;
    f()
}
struct Observer;
#[global_allocator]
static ALLOCATOR: Observer = Observer;
// SAFETY: forwards every original allocation contract to System. Observations
// never dereference user pointers. Tagged addresses remain observed on every
// thread after PHASE ends, including TLS destruction; failures keep old reallocs.
unsafe impl GlobalAlloc for Observer {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        let id = current_phase();
        if id != 0 { locked(|d| d.add(ptr, layout, id)); }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        let id = current_phase();
        if id != 0 { locked(|d| d.add(ptr, layout, id)); }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        locked(|d| {
            d.retire(ptr);
            unsafe { System.dealloc(ptr, layout) };
        });
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let id = current_phase();
        locked(|d| {
            // Keep address retirement/publication atomic if System reuses old
            // storage for another thread while moving this allocation.
            let replacement = unsafe { System.realloc(ptr, layout, size) };
            if !replacement.is_null() {
                let origin = d.retire(ptr).map_or(id, |e| e.phase);
                // SAFETY: GlobalAlloc::realloc requires a valid nonzero size.
                let next = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
                d.add(replacement, next, origin);
            }
            replacement
        })
    }
}
fn report(mode: &str, label: &str, round: usize) -> Data {
    let data = locked(|d| *d);
    let live = data.entries[..data.len].iter().filter(|e| e.live);
    let count = live.clone().count();
    let bytes: usize = live.map(|e| e.size).sum();
    // Formatting is outside both the measured phase and the ledger lock.
    let records = data.entries[..data.len].iter().enumerate()
        .filter(|(_, e)| e.live || e.phase == 91)
        .map(|(id, e)| format!("{{\"id\":{},\"address\":\"0x{:x}\",\"size\":{},\"align\":{},\"phase\":{},\"alive\":{}}}", id + 1, e.ptr, e.size, e.align, e.phase, e.live))
        .collect::<Vec<_>>().join(",");
    println!("{{\"schema\":\"f-ownership-probe-v1\",\"pid\":{},\"mode\":\"{}\",\"label\":\"{}\",\"round\":{},\"tracked_segments\":{},\"live_allocations\":{},\"live_bytes\":{},\"ledger_error\":{},\"records\":[{}]}}", std::process::id(), mode, label, round, data.len, count, bytes, data.bad, records);
    assert!(!data.bad, "pointer ledger overflow or duplicate live address");
    data
}
fn main() {
    let mode = std::env::args().nth(1).expect("core | deps | control");
    match mode.as_str() {
        "core" | "deps" => {
            let core = mode == "core";
            for round in 1..=3 {
                thread::spawn(move || {
                    if core {
                        let store = phase(round * 10 + 1, || black_box(nazo_state::ByteStore::new(1)));
                        phase(round * 10 + 2, || drop(store));
                    } else {
                        let hash = phase(round * 10 + 1, || black_box(ahash::RandomState::new()));
                        phase(round * 10 + 2, || drop(hash));
                        let swap = phase(round * 10 + 3, || black_box(arc_swap::ArcSwapOption::<Vec<u8>>::empty()));
                        phase(round * 10 + 4, || drop(swap));
                    }
                }).join().expect("cold worker failed");
                report(&mode, "worker_joined", round);
            }
        }
        "control" => {
            let value = thread::spawn(|| phase(91, || black_box(Box::new([7_u8; 4096]))))
                .join().expect("allocation worker failed");
            let pointer = value.as_ptr() as usize;
            let before = report(&mode, "owner_joined_box_retained", 1);
            assert_eq!(before.len, 1);
            assert!(before.entries[0].live && before.entries[0].ptr == pointer);
            assert_eq!(before.entries[0].size, 4096);
            thread::spawn(move || drop(value)).join().expect("free worker failed");
            let after = report(&mode, "different_thread_joined_box_freed", 2);
            assert_eq!(after.len, 1);
            assert!(!after.entries[0].live && after.entries[0].ptr == pointer);
        }
        _ => panic!("unknown mode: {mode}"),
    }
}
