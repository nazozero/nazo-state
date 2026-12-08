
#[test]
fn darwin_file_size_edges() -> io::Result<()> {
    use std::{ffi::{c_int, c_void}, ptr};
    #[repr(C)]
    struct Limit { soft: u64, hard: u64 }
    unsafe extern "C" {
        fn mmap(p: *mut c_void, n: usize, prot: c_int, flags: c_int, fd: c_int, pos: i64) -> *mut c_void;
        fn munmap(p: *mut c_void, n: usize) -> c_int;
        fn getrlimit(kind: c_int, r: *mut Limit) -> c_int;
        fn setrlimit(kind: c_int, r: *const Limit) -> c_int;
        fn signal(n: c_int, action: usize) -> usize;
    }
    let len = i32::MAX as usize + 21;
    let p = unsafe { mmap(ptr::null_mut(), len, 1, 2 | 0x1000, -1, 0) };
    if p as usize == usize::MAX { return Err(io::Error::last_os_error()); }
    let zeros = unsafe { std::slice::from_raw_parts(p.cast::<u8>(),len) };
    let path = std::env::temp_dir().join(format!("nazo-bound-{}",std::process::id()));
    let mut file = File::options().write(true).read(true).create_new(true).open(&path)?;
    std::fs::remove_file(path)?;
    let mut limit = Limit {soft: 0, hard: 0};
    unsafe {
        assert_eq!(getrlimit(1,&mut limit),0);
        limit.soft = 4096;
        assert_ne!(signal(25,1), usize::MAX);
        assert_eq!(setrlimit(1,&limit),0);
    }
    let segment = &zeros[..1 << 27];
    for grouped in [false,true] {
        file.set_len(0)?;
        file.rewind()?;
        let header = if grouped { frame_header(segment) } else { [0x51;FRAME_HEADER_LEN] };
        let result = if grouped {
            write_group(&mut file, std::iter::repeat_n(segment,16))
        } else {
            write_pair(&mut file, &header, zeros)
        };
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(file.stream_position()?,4096);
        file.rewind()?;
        let mut got = Vec::new();
        file.read_to_end(&mut got)?;
        assert_eq!(got.len(),4096);
        assert_eq!(got[..FRAME_HEADER_LEN],header);
        assert!(got[FRAME_HEADER_LEN..].iter().all(|v|*v==0));
    }
    assert_eq!(unsafe { munmap(p,len) },0);
    Ok(())
}
