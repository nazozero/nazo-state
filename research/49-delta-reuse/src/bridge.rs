// Private, in-process test ABI for store.py. The caller owns handles and buffer lifetimes.
use super::*;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::os::unix::ffi::OsStrExt;
use std::{ptr, slice};
thread_local! { static ERROR: RefCell<CString> = RefCell::new(CString::default()); }
fn error(e: io::Error) {
    let tag = if e.kind() == io::ErrorKind::InvalidData {
        "corrupt"
    } else {
        "io"
    };
    let text = format!("{tag}: {e}").replace('\0', "?");
    ERROR.with(|s| *s.borrow_mut() = CString::new(text).unwrap());
}
#[unsafe(no_mangle)]
extern "C" fn ns_error() -> *const c_char {
    ERROR.with(|s| s.borrow().as_ptr())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ns_open(path: *const c_char, create: bool) -> *mut Store {
    let path = unsafe { CStr::from_ptr(path) };
    let path = Path::new(std::ffi::OsStr::from_bytes(path.to_bytes()));
    match Store::open(path, create) {
        Ok(s) => Box::into_raw(Box::new(s)),
        Err(e) => {
            error(e);
            ptr::null_mut()
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ns_close(store: *mut Store) {
    drop(unsafe { Box::from_raw(store) });
}
fn number(r: io::Result<isize>) -> isize {
    match r {
        Ok(n) => n,
        Err(e) => {
            error(e);
            -1
        }
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ns_commit(store: &Store, lane: usize, data: *const u8, size: usize) -> isize {
    let input = unsafe { slice::from_raw_parts(data, size) };
    if size > format::MAX_BODY - 8 {
        return number(Err(bad("frame too large")));
    }
    number(
        format::parse_members(input)
            .and_then(|ops| store.commit(lane, ops))
            .map(|_| 0),
    )
}
#[unsafe(no_mangle)]
extern "C" fn ns_reclaim(store: &Store, lane: usize) -> isize {
    number(store.reclaim(lane).map(|ok| ok as isize))
}
#[unsafe(no_mangle)]
extern "C" fn ns_copy(store: &Store, lane: usize, src: u64, dst: u64) -> isize {
    number(store.copy_value(lane, src, dst).map(|_| 0))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ns_get(store: &Store, key: u64, dest: *mut u8, cap: usize) -> isize {
    number(store.get(key).map(|value| match value {
        None => -2,
        Some(v) => {
            if v.len() <= cap && !v.is_empty() {
                unsafe { ptr::copy_nonoverlapping(v.as_ptr(), dest, v.len()) };
            }
            v.len() as isize
        }
    }))
}

#[unsafe(no_mangle)]
extern "C" fn ns_mark(store: &Store, lane: usize) -> isize {
    number(store.mark(lane).map(|_| 0))
}
#[unsafe(no_mangle)]
extern "C" fn ns_trim(store: &Store, lane: usize) -> isize {
    number(store.trim(lane).map(|b| b as isize))
}
