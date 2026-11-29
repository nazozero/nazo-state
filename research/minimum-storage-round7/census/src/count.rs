//! Exact source-level calls and requested allocation bytes, never timings/PMU.
use serde::Serialize;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

static TRACK: AtomicBool = AtomicBool::new(false);
static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);
static ALLOC: AtomicU64 = AtomicU64::new(0);
static REALLOC: AtomicU64 = AtomicU64::new(0);
static DEALLOC: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static FREE_BYTES: AtomicU64 = AtomicU64::new(0);
static HASH: AtomicU64 = AtomicU64::new(0);
static FINISH: AtomicU64 = AtomicU64::new(0);
static WRITES: AtomicU64 = AtomicU64::new(0);
static HASH_BYTES: AtomicU64 = AtomicU64::new(0);
static EQ: AtomicU64 = AtomicU64::new(0);
static CREATED: AtomicU64 = AtomicU64::new(0);
static DESTROYED: AtomicU64 = AtomicU64::new(0);

pub struct CountingSystem;

fn allocated(bytes: usize) {
    let bytes = bytes as u64;
    ALLOC_BYTES.fetch_add(bytes, Relaxed);
    let live = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(live, Relaxed);
}
fn freed(bytes: usize) {
    FREE_BYTES.fetch_add(bytes as u64, Relaxed);
    LIVE.fetch_sub(bytes as u64, Relaxed);
}

// SAFETY: every operation forwards the exact allocator contract to System.
// Counters contain only atomics; they allocate no storage and never dereference
// user pointers. The census enables counting only around one complete owned
// map lifecycle, with inputs/output buffers outside that interval.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded caller-provided valid allocation layout.
        let result = unsafe { System.alloc(layout) };
        if !result.is_null() && TRACK.load(Relaxed) {
            ALLOC.fetch_add(1, Relaxed);
            allocated(layout.size());
        }
        result
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded caller-provided valid allocation layout.
        let result = unsafe { System.alloc_zeroed(layout) };
        if !result.is_null() && TRACK.load(Relaxed) {
            ALLOC.fetch_add(1, Relaxed);
            allocated(layout.size());
        }
        result
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if TRACK.load(Relaxed) {
            DEALLOC.fetch_add(1, Relaxed);
            freed(layout.size());
        }
        // SAFETY: forwarded original live allocation pointer and layout.
        unsafe { System.dealloc(pointer, layout) };
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded original live allocation and nonzero new size.
        let result = unsafe { System.realloc(pointer, layout, new_size) };
        if !result.is_null() && TRACK.load(Relaxed) {
            REALLOC.fetch_add(1, Relaxed);
            freed(layout.size());
            allocated(new_size);
        }
        result
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Counts {
    pub key_hash_calls: u64,
    pub hasher_finish_calls: u64,
    pub hasher_write_calls: u64,
    pub hash_input_bytes: u64,
    pub key_eq_calls: u64,
    pub allocations: u64,
    pub reallocations: u64,
    pub deallocations: u64,
    pub allocated_bytes: u64,
    pub freed_bytes: u64,
    pub requested_live_bytes: u64,
    pub requested_peak_bytes: u64,
    pub values_created: u64,
    pub values_destroyed: u64,
}

pub fn snapshot() -> Counts {
    Counts {
        key_hash_calls: HASH.load(Relaxed),
        hasher_finish_calls: FINISH.load(Relaxed),
        hasher_write_calls: WRITES.load(Relaxed),
        hash_input_bytes: HASH_BYTES.load(Relaxed),
        key_eq_calls: EQ.load(Relaxed),
        allocations: ALLOC.load(Relaxed),
        reallocations: REALLOC.load(Relaxed),
        deallocations: DEALLOC.load(Relaxed),
        allocated_bytes: ALLOC_BYTES.load(Relaxed),
        freed_bytes: FREE_BYTES.load(Relaxed),
        requested_live_bytes: LIVE.load(Relaxed),
        requested_peak_bytes: PEAK.load(Relaxed),
        values_created: CREATED.load(Relaxed),
        values_destroyed: DESTROYED.load(Relaxed),
    }
}

pub fn begin() {
    assert!(!TRACK.load(Relaxed));
    for counter in [
        &LIVE,
        &PEAK,
        &ALLOC,
        &REALLOC,
        &DEALLOC,
        &ALLOC_BYTES,
        &FREE_BYTES,
        &HASH,
        &FINISH,
        &WRITES,
        &HASH_BYTES,
        &EQ,
        &CREATED,
        &DESTROYED,
    ] {
        counter.store(0, Relaxed);
    }
    TRACK.store(true, Relaxed);
}
pub fn end() {
    TRACK.store(false, Relaxed);
}
pub fn created() {
    CREATED.fetch_add(1, Relaxed);
}
pub fn destroyed() {
    DESTROYED.fetch_add(1, Relaxed);
}

#[repr(transparent)]
pub struct Key<K>(pub K);
impl<K: Hash> Hash for Key<K> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        HASH.fetch_add(1, Relaxed);
        self.0.hash(state);
    }
}
impl<K: PartialEq> PartialEq for Key<K> {
    fn eq(&self, other: &Self) -> bool {
        EQ.fetch_add(1, Relaxed);
        self.0 == other.0
    }
}
impl<K: Eq> Eq for Key<K> {}

#[derive(Clone)]
pub struct Build {
    inner: foldhash::fast::FixedState,
    collision: bool,
}
impl Build {
    pub fn new(collision: bool) -> Self {
        Self {
            inner: foldhash::fast::FixedState::with_seed(7),
            collision,
        }
    }
}
impl BuildHasher for Build {
    type Hasher = CountingHasher;
    fn build_hasher(&self) -> Self::Hasher {
        CountingHasher {
            inner: self.inner.build_hasher(),
            collision: self.collision,
        }
    }
}
pub struct CountingHasher {
    inner: foldhash::fast::FoldHasher<'static>,
    collision: bool,
}
fn written(bytes: usize) {
    WRITES.fetch_add(1, Relaxed);
    HASH_BYTES.fetch_add(bytes as u64, Relaxed);
}
macro_rules! numeric_write {
    ($($method:ident : $ty:ty),* $(,)?) => {$(
        fn $method(&mut self, value: $ty) {
            written(size_of::<$ty>());
            self.inner.$method(value);
        }
    )*};
}
impl Hasher for CountingHasher {
    fn finish(&self) -> u64 {
        FINISH.fetch_add(1, Relaxed);
        if self.collision {
            0
        } else {
            self.inner.finish()
        }
    }
    fn write(&mut self, bytes: &[u8]) {
        written(bytes.len());
        self.inner.write(bytes);
    }
    numeric_write!(
        write_u8: u8, write_u16: u16, write_u32: u32, write_u64: u64,
        write_u128: u128, write_usize: usize, write_i8: i8, write_i16: i16,
        write_i32: i32, write_i64: i64, write_i128: i128, write_isize: isize,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn instrumentation_keeps_supported_hashes_identical() {
        let plain = foldhash::fast::FixedState::with_seed(7);
        let counted = Build::new(false);
        for id in [0, 1, 127, 4096, u64::MAX] {
            assert_eq!(plain.hash_one(id), counted.hash_one(Key(id)));
        }
        for bytes in [vec![3; 64], vec![9; 256]] {
            assert_eq!(plain.hash_one(&bytes), counted.hash_one(Key(&bytes)));
        }
        assert_eq!(Build::new(true).hash_one(Key(123u64)), 0);
    }
}
