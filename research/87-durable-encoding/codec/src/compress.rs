use std::ffi::c_void;
#[link(name = "liblz4.so.1", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn LZ4_versionNumber() -> i32;
    fn LZ4_compressBound(n: i32) -> i32;
    fn LZ4_compress_default(src: *const u8, dst: *mut u8, size: i32, cap: i32) -> i32;
    fn LZ4_decompress_safe(src: *const u8, dst: *mut u8, size: i32, cap: i32) -> i32;
}
#[link(name = "zstd")]
unsafe extern "C" {
    fn ZSTD_versionNumber() -> u32;
    fn ZSTD_compressBound(n: usize) -> usize;
    fn ZSTD_createCCtx() -> *mut c_void;
    fn ZSTD_createDCtx() -> *mut c_void;
    fn ZSTD_freeCCtx(c: *mut c_void) -> usize;
    fn ZSTD_freeDCtx(d: *mut c_void) -> usize;
    fn ZSTD_compressCCtx(
        c: *mut c_void,
        dst: *mut u8,
        cap: usize,
        src: *const u8,
        n: usize,
        level: i32,
    ) -> usize;
    fn ZSTD_decompressDCtx(
        d: *mut c_void,
        dst: *mut u8,
        cap: usize,
        src: *const u8,
        n: usize,
    ) -> usize;
    fn ZSTD_isError(r: usize) -> u32;
}
pub struct Context {
    c: *mut c_void,
    d: *mut c_void,
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            ZSTD_freeCCtx(self.c);
            ZSTD_freeDCtx(self.d);
        }
    }
}
pub fn versions() -> (i32, u32) {
    unsafe { (LZ4_versionNumber(), ZSTD_versionNumber()) }
}
impl Context {
    pub fn new() -> Self {
        let (c, d) = unsafe { (ZSTD_createCCtx(), ZSTD_createDCtx()) };
        assert!(!c.is_null() && !d.is_null());
        Self { c, d }
    }
    // Output mode lives in the last byte. Keep raw if length prefix + compressed
    // bytes cannot win. A failed compression is a lab failure, not a silent win.
    pub fn pack(&mut self, mut raw: Vec<u8>, zstd: bool) -> Vec<u8> {
        let n = raw.len();
        assert!(n <= 64 * 1024 * 1024);
        let cap = unsafe {
            if zstd {
                ZSTD_compressBound(n)
            } else {
                LZ4_compressBound(n as i32) as usize
            }
        };
        let mut compressed: Vec<u8> = Vec::with_capacity(cap + 5);
        compressed.extend_from_slice(&(n as u32).to_le_bytes());
        let written = unsafe {
            let dst = compressed.as_mut_ptr().add(4);
            if zstd {
                let r = ZSTD_compressCCtx(self.c, dst, cap, raw.as_ptr(), n, 1);
                assert_eq!(ZSTD_isError(r), 0);
                r
            } else {
                let r = LZ4_compress_default(raw.as_ptr(), dst, n as i32, cap as i32);
                assert!(r > 0);
                r as usize
            }
        };
        if written + 4 < n {
            assert!(written <= cap);
            // C initialized precisely this many bytes after the four-byte prefix.
            unsafe {
                compressed.set_len(4 + written);
            }
            compressed.push(1);
            compressed
        } else {
            raw.push(0);
            raw
        }
    }
    pub fn unpack<'a>(
        &mut self,
        bytes: &'a [u8],
        zstd: bool,
    ) -> Result<std::borrow::Cow<'a, [u8]>, &'static str> {
        use std::borrow::Cow;
        let (&tag, data) = bytes.split_last().ok_or("missing tag")?;
        if tag == 0 {
            return Ok(Cow::Borrowed(data));
        }
        if tag != 1 || data.len() < 4 {
            return Err("bad compressor metadata");
        }
        let n = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        let src = &data[4..];
        if n > 64 * 1024 * 1024 || src.len() > i32::MAX as usize {
            return Err("length limit");
        }
        let mut out = Vec::with_capacity(n);
        let result = unsafe {
            if zstd {
                let r = ZSTD_decompressDCtx(self.d, out.as_mut_ptr(), n, src.as_ptr(), src.len());
                if ZSTD_isError(r) != 0 {
                    return Err("invalid zstd");
                }
                r
            } else {
                let r =
                    LZ4_decompress_safe(src.as_ptr(), out.as_mut_ptr(), src.len() as i32, n as i32);
                if r < 0 {
                    return Err("invalid lz4");
                }
                r as usize
            }
        };
        if result != n {
            return Err("decoded length mismatch");
        }
        // The bounded library call produced exactly n initialized bytes.
        unsafe {
            out.set_len(n);
        }
        Ok(Cow::Owned(out))
    }
}
