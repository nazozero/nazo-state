//! Operating-system interfaces used by Nazo-State on Linux.
#![cfg(target_os = "linux")]

use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
};

/// Request writeback of a completed range in an unpublished checkpoint.
/// Returns false if the hint is unavailable. Callers still synchronize
/// the complete file before publishing it.
pub fn start_writeback(fd: BorrowedFd<'_>, range: std::ops::Range<u64>) -> io::Result<bool> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid writeback range");
    let offset = i64::try_from(range.start).map_err(|_| invalid())?;
    let end = i64::try_from(range.end).map_err(|_| invalid())?;
    if end <= offset {
        return Err(invalid());
    }
    let len = end - offset;
    loop {
        // SAFETY: The borrow keeps the descriptor open during the call. The
        // kernel validates both integer ranges and receives no userspace pointer.
        let status = unsafe {
            libc::sync_file_range(fd.as_raw_fd(), offset, len, libc::SYNC_FILE_RANGE_WRITE)
        };
        if status == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL | libc::EPERM) => return Ok(false),
            _ => return Err(error),
        }
    }
}
