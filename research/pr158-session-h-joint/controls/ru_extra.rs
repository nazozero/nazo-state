// Linux x86_64 only: count and pass through, no omitted samples or caching.
#[unsafe(no_mangle)]
unsafe extern "C" fn getrusage(who: c_int, out: *mut libc::rusage) -> c_int {
    if who == libc::RUSAGE_THREAD {count(9, 1);}
    unsafe { libc::syscall(libc::SYS_getrusage, who, out) as c_int }
}
