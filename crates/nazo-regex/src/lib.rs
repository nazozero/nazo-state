//! The reference distribution's byte-oriented POSIX expression semantics.
//! C allocations remain exclusively owned by one Rust value and are released on drop.
#![deny(unsafe_op_in_unsafe_fn)]
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    io,
    ptr::NonNull,
};

unsafe extern "C" {
    fn nazo_regex_compile(
        pattern: *const u8,
        length: usize,
        nocase: c_int,
        error: *mut c_int,
    ) -> *mut c_void;
    fn nazo_regex_matches(expression: *const c_void, value: *const u8, length: usize) -> c_int;
    fn nazo_regex_free(expression: *mut c_void);
    fn nazo_regex_error(error: c_int, buffer: *mut c_char, length: usize) -> usize;
}

#[derive(Debug)]
pub struct Expression(NonNull<c_void>);

impl Expression {
    pub fn compile(pattern: &[u8], nocase: bool) -> io::Result<Self> {
        if pattern.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR regular expression is empty",
            ));
        }
        let mut error = 0;
        // The compiler reads exactly the live slice and writes only the error slot.
        // On success it returns a uniquely owned allocation. On failure it frees it.
        let expression = unsafe {
            nazo_regex_compile(
                pattern.as_ptr(),
                pattern.len(),
                c_int::from(nocase),
                &mut error,
            )
        };
        NonNull::new(expression).map(Self).ok_or_else(|| {
            if error == -1 {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR regular expression backreferences are not supported",
                )
            } else {
                error_message(error, "ERR invalid regular expression: ")
            }
        })
    }

    pub fn is_match(&self, value: &[u8]) -> io::Result<bool> {
        // The expression remains owned and immutable for the duration of the call.
        // TRE reads the provided byte length, including embedded zero bytes.
        let status = unsafe { nazo_regex_matches(self.0.as_ptr(), value.as_ptr(), value.len()) };
        match status {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(error_message(
                status,
                "ERR regular expression match failed: ",
            )),
        }
    }
}

impl Drop for Expression {
    fn drop(&mut self) {
        // The only pointer owner releases the compiled expression exactly once.
        unsafe { nazo_regex_free(self.0.as_ptr()) };
    }
}

fn error_message(error: c_int, prefix: &str) -> io::Error {
    let mut buffer = [0 as c_char; 256];
    // TRE writes at most this buffer length and always includes a terminating zero.
    unsafe { nazo_regex_error(error, buffer.as_mut_ptr(), buffer.len()) };
    // The initialized buffer and TRE's terminating zero bound the C string.
    let text = unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy();
    io::Error::new(io::ErrorKind::InvalidInput, format!("{prefix}{text}"))
}

#[cfg(test)]
mod tests {
    use super::Expression;

    #[test]
    fn byte_patterns_and_reference_repetition() {
        assert!(
            Expression::compile(b"*", false)
                .unwrap()
                .is_match(b"anything")
                .unwrap()
        );
        assert!(
            Expression::compile(b"\x00.", false)
                .unwrap()
                .is_match(b"a\x00\xff")
                .unwrap()
        );
        assert!(
            Expression::compile(b"[[:alpha:]]+", true)
                .unwrap()
                .is_match(b"HELLO")
                .unwrap()
        );
        assert!(Expression::compile(br"(a)\1", false).is_err());
        assert!(
            Expression::compile(br"\1", false)
                .unwrap_err()
                .to_string()
                .contains("Invalid back reference")
        );
    }
}
