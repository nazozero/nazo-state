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

/// Probe one complete interior page. A stale sample only changes whether a
/// best-effort hint runs. Populate only pages wholly owned by this new buffer.
pub fn prefault_cold(bytes: &mut [std::mem::MaybeUninit<u8>]) {
    // Amortize the residency query across large writes. glibc's initial
    // mmap and trim thresholds are 128 KiB; actual residency is sampled below.
    if bytes.len() < 128 * 1024 {
        return;
    }
    static PAGE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let page = *PAGE.get_or_init(|| {
        // SAFETY: sysconf reads a process configuration value and takes no pointer.
        let n = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        usize::try_from(n)
            .ok()
            .filter(|p| p.is_power_of_two())
            .unwrap_or(0)
    });
    if page == 0 {
        return;
    }
    let ptr = bytes.as_mut_ptr();
    let offset = ptr.align_offset(page);
    let len = bytes.len().saturating_sub(offset) / page * page;
    if len < page {
        return;
    }
    let mut resident = 0;
    // SAFETY: start and middle are aligned and inside the exclusively borrowed
    // slice. The single-page query writes one status byte. The write hint
    // covers only complete pages inside the slice and never changes its length.
    unsafe {
        let start = ptr.add(offset);
        let middle = start.add((len / page / 2) * page);
        if libc::mincore(middle.cast(), page, &mut resident) == 0 && resident & 1 == 0 {
            libc::madvise(start.cast(), len, libc::MADV_POPULATE_WRITE);
        }
    }
}
