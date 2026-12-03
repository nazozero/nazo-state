// Linux isolated probe: preloaded global allocator for small Rust layouts, public glibc symbols for large layouts.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::OnceLock;
type Allocate=unsafe extern "C" fn(usize)->*mut libc::c_void;
type Aligned=unsafe extern "C" fn(usize,usize)->*mut libc::c_void;
type Release=unsafe extern "C" fn(*mut libc::c_void);
struct Small { alloc:Allocate, aligned:Aligned, free:Release }
static SMALL:OnceLock<Small>=OnceLock::new();
fn small()->&'static Small {
    SMALL.get_or_init(||unsafe{
        let lib=libc::dlopen(c"libc.so.6".as_ptr(),libc::RTLD_NOW|libc::RTLD_LOCAL);
        if lib.is_null(){libc::abort()}
        let a=libc::dlsym(lib,c"malloc".as_ptr());
        let m=libc::dlsym(lib,c"memalign".as_ptr());
        let f=libc::dlsym(lib,c"free".as_ptr());
        if a.is_null()||m.is_null()||f.is_null(){libc::abort()}
        Small { alloc:std::mem::transmute::<*mut libc::c_void,Allocate>(a),aligned:std::mem::transmute::<*mut libc::c_void,Aligned>(m),free:std::mem::transmute::<*mut libc::c_void,Release>(f) }
    })
}
struct Tier;
unsafe impl GlobalAlloc for Tier {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {
        if l.size()<=1032 {return unsafe {System.alloc(l)}}
        if l.align()<=std::mem::align_of::<usize>() { unsafe {(small().alloc)(l.size()).cast()} }
        else {unsafe {(small().aligned)(l.align(),l.size()).cast()}}
    }
    unsafe fn dealloc(&self,p:*mut u8,l:Layout) {
        if l.size()<=1032 { unsafe {System.dealloc(p,l)} }
        else { unsafe {(small().free)(p.cast())} }
    }
    // The standard GlobalAlloc defaults allocate/copy/free with both layouts,
    // so realloc may cross the threshold without attributing a pointer wrongly.
}
#[global_allocator] static ALLOC:Tier=Tier;
