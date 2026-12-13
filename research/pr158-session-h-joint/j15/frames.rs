// Diagnostic-only on Linux x86-64. Pass all times through and record a
// bounded set of return addresses, only around one verified command burst.
extern crate libc;
use libc::{c_int,c_void};
use std::sync::atomic::{AtomicU64,AtomicPtr,Ordering::{Relaxed,Acquire,Release}};
static PAGE:AtomicPtr<AtomicU64>=AtomicPtr::new(std::ptr::null_mut());
#[used]
#[unsafe(link_section=".init_array")]
static INIT:extern "C" fn()=init;
extern "C" fn init(){
    unsafe {
        let fd=libc::getenv(c"H_PROFILE_FD".as_ptr());
        if fd.is_null(){return}
        let ptr=libc::mmap(std::ptr::null_mut(),131072,libc::PROT_READ|libc::PROT_WRITE,
            libc::MAP_SHARED,libc::atoi(fd),0);
        assert_ne!(ptr,libc::MAP_FAILED);
        let mut warm=[std::ptr::null_mut();16];
        libc::backtrace(warm.as_mut_ptr(),16);
        PAGE.store(ptr.cast(),Release);
    }
}
#[inline(never)]
fn count(event:usize,_:usize){
    let p=PAGE.load(Acquire);
    if p.is_null(){return}
    unsafe{
        if (*p).load(Acquire)==0{return}
        let ix=(*p.add(1)).fetch_add(1,Relaxed) as usize;
        if ix>=500{return}
        let mut buf=[std::ptr::null_mut();30];
        let n=libc::backtrace(buf.as_mut_ptr(),30);
        let row=p.add(2+32*ix);
        (*row).store(event as u64,Relaxed);
        for i in 0..n as usize{(*row.add(i+2)).store(buf[i] as usize as u64,Relaxed);}
        (*row.add(1)).store(n as u64,Release);
    }
}
