// Diagnostic only. Interpose the ELF symbol and count CLOCK_MONOTONIC calls.
// mmap gives the controller pre/post deltas without sampling the workload clock.
extern crate libc;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Relaxed};
static SLOTS: AtomicPtr<AtomicU64> = AtomicPtr::new(std::ptr::null_mut());
extern "C" fn install() {
    unsafe {
        let fd = libc::atoi(libc::getenv(c"H_PROFILE_FD".as_ptr()));
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            4096,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        );
        assert_ne!(ptr, libc::MAP_FAILED);
        SLOTS.store(ptr.cast(), Relaxed);
    }
}
#[used]
#[unsafe(link_section = ".init_array")]
static INIT: extern "C" fn() = install;
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(id: libc::clockid_t, ts: *mut libc::timespec) -> libc::c_int {
    unsafe {
        let result = libc::syscall(libc::SYS_clock_gettime, id, ts);
        let slots = SLOTS.load(Relaxed);
        if !slots.is_null() {
            let index = match id {
                libc::CLOCK_MONOTONIC => 0,
                libc::CLOCK_REALTIME => 1,
                _ => 2,
            };
            (*slots.add(index)).fetch_add(1, Relaxed);
        }
        result as libc::c_int
    }
}
