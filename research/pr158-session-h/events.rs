// Linux glibc-only count control in a throwaway subprocess, never a throughput build.
extern crate libc;
use libc::{c_int, c_void, epoll_event, iovec, size_t, ssize_t};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Relaxed};
static SLOTS: AtomicPtr<AtomicU64> = AtomicPtr::new(std::ptr::null_mut());
extern "C" fn init() {
    unsafe {
        let value = libc::getenv(c"H_PROFILE_FD".as_ptr());
        if value.is_null() {
            return;
        }
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            4096,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            libc::atoi(value),
            0,
        );
        assert_ne!(ptr, libc::MAP_FAILED);
        SLOTS.store(ptr.cast(), Relaxed);
    }
}
#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = init;
fn count(i: usize, n: usize) {
    let p = SLOTS.load(Relaxed);
    if !p.is_null() {
        unsafe {
            (*p.add(i)).fetch_add(n as u64, Relaxed);
        }
    }
}
unsafe extern "C" {
    fn __libc_malloc(n: size_t) -> *mut c_void;
    fn __libc_calloc(n: size_t, m: size_t) -> *mut c_void;
    fn __libc_realloc(p: *mut c_void, n: size_t) -> *mut c_void;
    fn __libc_free(p: *mut c_void);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn malloc(n: size_t) -> *mut c_void {
    count(0, 1);
    count(4, n);
    unsafe { __libc_malloc(n) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn calloc(n: size_t, m: size_t) -> *mut c_void {
    count(1, 1);
    count(4, n.saturating_mul(m));
    unsafe { __libc_calloc(n, m) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn realloc(p: *mut c_void, n: size_t) -> *mut c_void {
    count(2, 1);
    count(4, n);
    unsafe { __libc_realloc(p, n) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn free(p: *mut c_void) {
    if !p.is_null() {
        count(3, 1);
    }
    unsafe { __libc_free(p) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn send(fd: c_int, buf: *const c_void, n: size_t, flags: c_int) -> ssize_t {
    count(5, 1);
    unsafe { libc::syscall(libc::SYS_sendto, fd, buf, n, flags, 0usize, 0usize) as ssize_t }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn recv(fd: c_int, buf: *mut c_void, n: size_t, flags: c_int) -> ssize_t {
    count(6, 1);
    unsafe { libc::syscall(libc::SYS_recvfrom, fd, buf, n, flags, 0usize, 0usize) as ssize_t }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn writev(fd: c_int, io: *const iovec, n: c_int) -> ssize_t {
    count(7, 1);
    unsafe { libc::syscall(libc::SYS_writev, fd, io, n) as ssize_t }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn epoll_wait(fd: c_int, e: *mut epoll_event, n: c_int, t: c_int) -> c_int {
    count(8, 1);
    unsafe { libc::syscall(libc::SYS_epoll_wait, fd, e, n, t) as c_int }
}
