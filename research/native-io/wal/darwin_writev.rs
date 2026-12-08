// On a 64-bit macOS runner: rustc -O darwin_writev.rs -o /tmp/darwin-writev && /tmp/darwin-writev
use std::{env, fs::{self, File, OpenOptions}, io::{self, IoSlice, Seek, SeekFrom, Write}};
use std::ffi::{c_int, c_void};
use std::os::fd::AsRawFd;
use std::ptr::null_mut;
#[repr(C)] struct Iov { base: *const u8, len: usize }
#[repr(C)] struct Limit { soft: u64, hard: u64 }
unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> c_int;
    fn write(fd: c_int, ptr: *const c_void, len: usize) -> isize;
    fn writev(fd: c_int, vec: *const Iov, count: c_int) -> isize;
    fn getrlimit(resource: c_int, limit: *mut Limit) -> c_int;
    fn setrlimit(resource: c_int, limit: *const Limit) -> c_int;
    fn signal(signum: c_int, handler: usize) -> usize;
}
#[cfg(target_os="macos")] const ANON: c_int = 0x1000;
#[cfg(target_os="linux")] const ANON: c_int = 0x20;
fn sys(n: isize) -> io::Result<usize> { if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) } }
fn main() -> io::Result<()> {
    assert_eq!(usize::BITS,64);
    let first = i32::MAX as usize;
    let last = u32::MAX as usize + 20;
    let ptr = unsafe { mmap(null_mut(), last, 1, 2 | ANON, -1, 0) };
    if ptr as usize == usize::MAX { return Err(io::Error::last_os_error()); }
    // A private, read-only, kernel-zeroed anonymous mapping. We never fault in the full buffer.
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), last) };
    let mut limit = Limit {soft:0, hard:0};
    unsafe {
        if getrlimit(1, &mut limit) < 0 { return Err(io::Error::last_os_error()); }
        limit.soft = limit.soft.min(4096);
        if signal(25, 1) == usize::MAX || setrlimit(1, &limit) < 0 { return Err(io::Error::last_os_error()); }
    }
    let path = env::temp_dir().join(format!("nazo-writev-{}.tmp",std::process::id()));
    let limited = OpenOptions::new().create_new(true).read(true).write(true).open(&path)?;
    fs::remove_file(path)?;
    println!("target,api,total_bytes,returned,errno,offset,size");
    for (target, mut f) in [("null",File::options().write(true).open("/dev/null")?),("file",limited)] {
        for n in [21, first-1, first, first+1, u32::MAX as usize, u32::MAX as usize+1, last] {
            let (head,body) = bytes[..n].split_at(20);
            let vec = [Iov{base:head.as_ptr(),len:20},Iov{base:body.as_ptr(),len:body.len()}];
            for api in ["raw_write","std_write","raw_writev","std_writev"] {
                if target=="file" { f.set_len(0)?; f.seek(SeekFrom::Start(0))?; }
                let result = match api {
                    "raw_write"=>sys(unsafe {write(f.as_raw_fd(),bytes.as_ptr().cast(),n)}),
                    "std_write"=>f.write(&bytes[..n]),
                    "raw_writev"=>sys(unsafe {writev(f.as_raw_fd(),vec.as_ptr(),2)}),
                    _=>f.write_vectored(&[IoSlice::new(head),IoSlice::new(body)]),
                };
                let (returned,error) = match result {Ok(k)=>(k as isize,0),Err(e)=>(-1,e.raw_os_error().unwrap_or(-1))};
                let (offset,size) = if target=="file" {(f.stream_position()?,f.metadata()?.len())} else {(0,0)};
                println!("{target},{api},{n},{returned},{error},{offset},{size}");
            }
        }
    }
    if unsafe { munmap(ptr, last) } != 0 {return Err(io::Error::last_os_error());}
    Ok(())
}
