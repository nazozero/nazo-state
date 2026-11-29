//! Counters at the Rust GlobalAlloc interface. No allocation occurs in tracking.
//! Realloc's internal temporary allocations are not observable at this interface.
use serde::Serialize;
#[cfg(feature = "counted")]
use std::alloc::{GlobalAlloc, Layout, System};
#[cfg(feature = "counted")]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(all(
    feature = "glibc-usable",
    not(all(target_os = "linux", target_env = "gnu"))
))]
compile_error!("glibc-usable is supported only for Linux GNU System allocations");

#[derive(Clone, Copy, Default, Serialize)]
pub struct Snapshot {
    pub alloc_calls: usize,
    pub zeroed_calls: usize,
    pub dealloc_calls: usize,
    pub realloc_calls: usize,
    pub failed_calls: usize,
    pub requested_acquired_bytes: usize,
    pub requested_released_bytes: usize,
    pub requested_live_bytes: usize,
    pub requested_peak_bytes: usize,
    pub usable_live_bytes: Option<usize>,
    pub usable_peak_bytes: Option<usize>,
}

#[cfg(feature = "counted")]
mod tracked {
    use super::*;
    static ALLOC: AtomicUsize = AtomicUsize::new(0);
    static ZEROED: AtomicUsize = AtomicUsize::new(0);
    static DEALLOC: AtomicUsize = AtomicUsize::new(0);
    static REALLOC: AtomicUsize = AtomicUsize::new(0);
    static FAILED: AtomicUsize = AtomicUsize::new(0);
    static ACQUIRED: AtomicUsize = AtomicUsize::new(0);
    static RELEASED: AtomicUsize = AtomicUsize::new(0);
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    #[cfg(feature = "glibc-usable")]
    static USABLE_LIVE: AtomicUsize = AtomicUsize::new(0);
    #[cfg(feature = "glibc-usable")]
    static USABLE_PEAK: AtomicUsize = AtomicUsize::new(0);

    pub struct Counted;

    #[inline]
    fn acquire(size: usize) {
        ACQUIRED.fetch_add(size, Ordering::Relaxed);
        let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
        PEAK.fetch_max(live, Ordering::Relaxed);
    }
    #[inline]
    fn release(size: usize) {
        RELEASED.fetch_add(size, Ordering::Relaxed);
        LIVE.fetch_sub(size, Ordering::Relaxed);
    }
    #[cfg(feature = "glibc-usable")]
    #[inline]
    unsafe fn usable(pointer: *mut u8) -> usize {
        // Linux GNU System delegates to malloc/calloc/posix_memalign/realloc.
        // The pointer is a live allocation base returned by that allocator,
        // never an interior pointer. This diagnostic never accesses spare bytes.
        unsafe { libc::malloc_usable_size(pointer.cast()) }
    }
    #[cfg(feature = "glibc-usable")]
    fn acquire_usable(size: usize) {
        let live = USABLE_LIVE.fetch_add(size, Ordering::Relaxed) + size;
        USABLE_PEAK.fetch_max(live, Ordering::Relaxed);
    }

    // Every method delegates the original layout and pointer to System. Tracking
    // touches only atomics; it cannot recurse into the allocator or unwind.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc(layout) };
            ALLOC.fetch_add(1, Ordering::Relaxed);
            if pointer.is_null() {
                FAILED.fetch_add(1, Ordering::Relaxed);
            } else {
                acquire(layout.size());
                #[cfg(feature = "glibc-usable")]
                acquire_usable(unsafe { usable(pointer) });
            }
            pointer
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc_zeroed(layout) };
            ZEROED.fetch_add(1, Ordering::Relaxed);
            if pointer.is_null() {
                FAILED.fetch_add(1, Ordering::Relaxed);
            } else {
                acquire(layout.size());
                #[cfg(feature = "glibc-usable")]
                acquire_usable(unsafe { usable(pointer) });
            }
            pointer
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            #[cfg(feature = "glibc-usable")]
            USABLE_LIVE.fetch_sub(unsafe { usable(pointer) }, Ordering::Relaxed);
            release(layout.size());
            DEALLOC.fetch_add(1, Ordering::Relaxed);
            unsafe { System.dealloc(pointer, layout) };
        }
        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            #[cfg(feature = "glibc-usable")]
            let old_usable = unsafe { usable(pointer) };
            let replacement = unsafe { System.realloc(pointer, layout, size) };
            REALLOC.fetch_add(1, Ordering::Relaxed);
            if replacement.is_null() {
                FAILED.fetch_add(1, Ordering::Relaxed);
            } else {
                // The old block ceased being live at successful realloc. This
                // counts the global-allocator API state, not internal overlap.
                release(layout.size());
                acquire(size);
                #[cfg(feature = "glibc-usable")]
                {
                    USABLE_LIVE.fetch_sub(old_usable, Ordering::Relaxed);
                    acquire_usable(unsafe { usable(replacement) });
                }
            }
            replacement
        }
    }

    pub fn snapshot() -> Snapshot {
        Snapshot {
            alloc_calls: ALLOC.load(Ordering::Relaxed),
            zeroed_calls: ZEROED.load(Ordering::Relaxed),
            dealloc_calls: DEALLOC.load(Ordering::Relaxed),
            realloc_calls: REALLOC.load(Ordering::Relaxed),
            failed_calls: FAILED.load(Ordering::Relaxed),
            requested_acquired_bytes: ACQUIRED.load(Ordering::Relaxed),
            requested_released_bytes: RELEASED.load(Ordering::Relaxed),
            requested_live_bytes: LIVE.load(Ordering::Relaxed),
            requested_peak_bytes: PEAK.load(Ordering::Relaxed),
            usable_live_bytes: {
                #[cfg(feature = "glibc-usable")]
                {
                    Some(USABLE_LIVE.load(Ordering::Relaxed))
                }
                #[cfg(not(feature = "glibc-usable"))]
                {
                    None
                }
            },
            usable_peak_bytes: {
                #[cfg(feature = "glibc-usable")]
                {
                    Some(USABLE_PEAK.load(Ordering::Relaxed))
                }
                #[cfg(not(feature = "glibc-usable"))]
                {
                    None
                }
            },
        }
    }
    pub fn reset_peaks() {
        PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
        #[cfg(feature = "glibc-usable")]
        USABLE_PEAK.store(USABLE_LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}

#[cfg(feature = "counted")]
pub use tracked::Counted;

pub fn snapshot() -> Option<Snapshot> {
    #[cfg(feature = "counted")]
    {
        Some(tracked::snapshot())
    }
    #[cfg(not(feature = "counted"))]
    {
        None
    }
}
pub fn reset_peaks() {
    #[cfg(feature = "counted")]
    tracked::reset_peaks();
}

pub fn mode() -> &'static str {
    if cfg!(feature = "glibc-usable") {
        "counted-system-glibc-usable"
    } else if cfg!(feature = "counted") {
        "counted-system-requested"
    } else {
        "plain-system"
    }
}

pub fn runtime_glibc() -> Option<&'static str> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // GNU libc provides an immutable process-lifetime NUL-terminated string.
        Some(
            unsafe { std::ffi::CStr::from_ptr(libc::gnu_get_libc_version()) }
                .to_str()
                .unwrap(),
        )
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        None
    }
}

/// Check the configured diagnostic premise before constructing a store.
/// The feature explicitly assumes un-interposed Linux GNU System allocations.
pub fn validate_runtime() {
    #[cfg(feature = "glibc-usable")]
    {
        assert!(runtime_glibc().is_some());
        assert!(
            std::env::var_os("LD_PRELOAD").is_none_or(|s| s.is_empty()),
            "usable census requires no allocator interposer"
        );
        for (size, align) in [(73, 8), (256, 128)] {
            let layout = Layout::from_size_align(size, align).unwrap();
            // Calls bypass the counted wrapper and balance before the baseline.
            // Safety: valid nonzero layouts and matching deallocation; GNU
            // System yields actual malloc-family allocation base pointers.
            unsafe {
                let pointer = System.alloc(layout);
                assert!(!pointer.is_null());
                assert!(libc::malloc_usable_size(pointer.cast()) >= size);
                System.dealloc(pointer, layout);
            }
        }
    }
}
