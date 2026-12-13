// Separate counting process only, never attached to a timed panel. Measure
// the clock that the actual release asks for; do not count observer queries
// in a separate process. All calls are passed through, no changed time source.
static REAL_CLOCK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(id: libc::clockid_t, ts: *mut libc::timespec) -> c_int {
    match id {
        libc::CLOCK_THREAD_CPUTIME_ID => count(10,1),
        libc::CLOCK_MONOTONIC => count(11,1),
        libc::CLOCK_REALTIME => count(12,1),
        _=>{}
    }
    let mut p=REAL_CLOCK.load(std::sync::atomic::Ordering::Acquire);
    if p.is_null() {
        p=unsafe {libc::dlsym(libc::RTLD_NEXT,c"clock_gettime".as_ptr())};
        if p.is_null() {
            return unsafe {libc::syscall(libc::SYS_clock_gettime,id,ts) as c_int}
        }
        REAL_CLOCK.store(p,std::sync::atomic::Ordering::Release);
    }
    let f:unsafe extern "C" fn(libc::clockid_t,*mut libc::timespec)->c_int=unsafe {std::mem::transmute(p)};
    unsafe{f(id,ts)}
}
