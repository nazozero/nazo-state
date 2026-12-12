// Linux x86-64 diagnostic build only. SIGPROF, raw instruction addresses to inherited FD.
extern crate libc;
use std::sync::atomic::{AtomicI32, Ordering};
static FD: AtomicI32 = AtomicI32::new(-1);
extern "C" fn sample(_: i32, _: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    unsafe {
        let saved = *libc::__errno_location();
        let pc = (*(ctx as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize];
        libc::write(FD.load(Ordering::Relaxed), (&pc as *const i64).cast(), 8);
        *libc::__errno_location() = saved;
    }
}
extern "C" fn init() {
    unsafe {
        let f = libc::getenv(c"H_PROFILE_FD".as_ptr());
        if f.is_null() {
            return;
        }
        FD.store(libc::atoi(f), Ordering::Relaxed);
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        a.sa_sigaction = sample as *const () as usize;
        assert_eq!(libc::sigaction(libc::SIGPROF, &a, std::ptr::null_mut()), 0);
        let d = libc::timeval {
            tv_sec: 0,
            tv_usec: 997,
        };
        let it = libc::itimerval {
            it_interval: d,
            it_value: d,
        };
        assert_eq!(
            libc::setitimer(libc::ITIMER_PROF, &it, std::ptr::null_mut()),
            0
        );
    }
}
#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = init;
