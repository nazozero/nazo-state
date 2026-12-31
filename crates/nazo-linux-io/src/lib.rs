//! Operating-system interfaces used by NazoState on Linux.
#![cfg(target_os = "linux")]

use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
};

/// Lower only the calling retirement thread's priority. A restricted host
/// may deny both requests. Neither is required for correct reclamation.
pub fn background_retirement() {
    // SAFETY: Linux sched_param contains only integers and timespecs.
    // SCHED_IDLE requires priority zero, including on libc variants with extra fields.
    let param: libc::sched_param = unsafe { std::mem::zeroed() };
    // SAFETY: pid 0 selects the calling thread on Linux. The parameter
    // stays live for the call and setpriority takes only scalar arguments.
    unsafe {
        if libc::sched_setscheduler(0, libc::SCHED_IDLE, &param) != 0 {
            libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        }
    }
}

/// Best-effort eviction of one clean range. False stops advice for this file.
pub fn discard_pages(fd: BorrowedFd<'_>, offset: u64, len: u64) -> bool {
    // SAFETY: fd remains borrowed throughout. The kernel validates the range.
    unsafe {
        libc::posix_fadvise64(
            fd.as_raw_fd(),
            offset as i64,
            len as i64,
            libc::POSIX_FADV_DONTNEED,
        ) == 0
    }
}

/// Request writeback of a completed range in an unpublished checkpoint.
/// Returns false if the hint is unavailable. Callers still synchronize
/// the complete file before publishing it.
///
/// # Errors
/// Returns an error for an empty, reversed, or unrepresentable range, or if
/// the kernel reports a writeback error other than an unavailable hint.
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
            Some(libc::EINTR) => {}
            Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL | libc::EPERM) => return Ok(false),
            _ => return Err(error),
        }
    }
}

/// Amortize the residency query across large writes. This is also the
/// initial mmap/trim threshold on glibc. Actual residency is sampled.
pub const PREFAULT_MIN_BYTES: usize = 128 * 1024;

/// Probe one complete interior page. A stale sample only changes whether a
/// best-effort hint runs. Populate only pages wholly owned by this new buffer.
#[inline]
pub fn prefault_cold(bytes: &mut [std::mem::MaybeUninit<u8>]) {
    if bytes.len() >= PREFAULT_MIN_BYTES {
        prefault_interior(bytes);
    }
}

fn page_size() -> usize {
    static PAGE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *PAGE.get_or_init(|| {
        // SAFETY: sysconf reads a process configuration value and takes no pointer.
        let n = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        usize::try_from(n)
            .ok()
            .filter(|p| p.is_power_of_two())
            .unwrap_or(0)
    })
}

/// Release physical pages backing an exclusively-owned, cleared `Vec<T>` before
/// dropping it. Covers only complete pages wholly inside the allocation; the
/// allocator still owns the virtual extent and handles normal deallocation.
#[cold]
pub fn discard_vec_pages<T: Copy>(mut buffer: Vec<T>) {
    buffer.clear();
    let cap_bytes = buffer.capacity().saturating_mul(std::mem::size_of::<T>());
    // SAFETY: `buffer` is cleared and exclusively owned by value, so
    // `0..cap_bytes` is uninitialized spare capacity with no live elements.
    unsafe {
        discard_anon_range(buffer.as_mut_ptr().cast::<u8>(), cap_bytes);
    }
}

fn interior(ptr: *mut u8, bytes: usize) -> Option<(usize, usize, usize)> {
    let page = page_size();
    if page == 0 || bytes < page {
        return None;
    }
    let skip = ptr.align_offset(page);
    let len = bytes.saturating_sub(skip) / page * page;
    (len != 0).then_some((skip, len, page))
}

/// Release physical pages backing an exclusively-owned, uninitialized byte range.
/// Covers only complete pages wholly inside `[ptr, ptr + cap_bytes)`; the
/// allocator still owns the virtual extent and handles normal deallocation.
///
/// # Safety
/// `ptr` must be valid for exclusive writes across `cap_bytes` uninitialized
/// bytes (for example, the spare capacity of a cleared `Vec<T>`).
#[cold]
pub unsafe fn discard_anon_range(ptr: *mut u8, cap_bytes: usize) {
    if let Some((skip, len, _)) = interior(ptr, cap_bytes) {
        // SAFETY: `ptr.add(skip)..ptr.add(skip + len)` is page-aligned and lies
        // wholly inside the caller-guaranteed exclusively-owned uninitialized range.
        unsafe {
            libc::madvise(ptr.add(skip).cast(), len, libc::MADV_DONTNEED);
        }
    }
}

/// Release physical pages backing an exclusively-owned, discarded large buffer.
/// Covers only complete pages wholly inside the slice; the allocator still owns
/// the virtual extent and handles normal deallocation.
#[cold]
pub fn discard_anon(bytes: &mut [std::mem::MaybeUninit<u8>]) {
    if bytes.len() < PREFAULT_MIN_BYTES {
        return;
    }
    // SAFETY: `bytes` is an exclusively borrowed uninitialized slice.
    unsafe {
        discard_anon_range(bytes.as_mut_ptr().cast(), bytes.len());
    }
}

fn prefault_interior(bytes: &mut [std::mem::MaybeUninit<u8>]) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static UNSUPPORTED: AtomicBool = AtomicBool::new(false);
    if UNSUPPORTED.load(Ordering::Relaxed) {
        return;
    }
    let ptr = bytes.as_mut_ptr();
    let Some((offset, len, page)) = interior(ptr.cast(), bytes.len()) else {
        return;
    };
    let mut resident = 0;
    // SAFETY: start and middle are aligned and inside the exclusively borrowed
    // slice. The single-page query writes one status byte. The write hint
    // covers only complete pages inside the slice and never changes its length.
    unsafe {
        let start = ptr.add(offset);
        let middle = start.add((len / page / 2) * page);
        if libc::mincore(middle.cast(), page, &raw mut resident) == 0
            && resident & 1 == 0
            && libc::madvise(start.cast(), len, libc::MADV_POPULATE_WRITE) != 0
            && matches!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EINVAL | libc::ENOSYS)
            )
        {
            // This is an optional hint. Do not cache transient memory pressure.
            UNSUPPORTED.store(true, Ordering::Relaxed);
        }
    }
}

/// A memory-only filesystem has no device flush to share between callers.
#[must_use]
pub fn is_memory_filesystem(fd: BorrowedFd<'_>) -> bool {
    // linux/magic.h. libc does not expose RAMFS_MAGIC on every target.
    const RAMFS_MAGIC: u32 = 0x8584_58f6;
    const TMPFS_MAGIC: u32 = libc::TMPFS_MAGIC as u32;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: fd remains borrowed and the kernel initializes stat on success.
    unsafe {
        libc::fstatfs(fd.as_raw_fd(), stat.as_mut_ptr()) == 0
            && matches!(stat.assume_init().f_type as u32, TMPFS_MAGIC | RAMFS_MAGIC)
    }
}

/// Monotonic ticks for whole-second access ages, never command deadlines.
///
/// # Panics
/// Panics if the selected clock and the monotonic fallback both fail.
#[must_use]
#[inline]
pub fn monotonic_tick() -> std::time::Duration {
    use std::sync::atomic::{AtomicI32, Ordering};

    // Both clocks use the same origin. After a fallback, switching back
    // to a lagging tick could appear to wrap the 24-bit access second.
    static CLOCK: AtomicI32 = AtomicI32::new(libc::CLOCK_MONOTONIC_COARSE);
    let clock = CLOCK.load(Ordering::Acquire);
    let mut t = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: both calls use the ABI's timespec. Only read a successful output.
    let t = unsafe {
        if libc::clock_gettime(clock, t.as_mut_ptr()) != 0 {
            CLOCK.store(libc::CLOCK_MONOTONIC, Ordering::Release);
            assert_eq!(
                libc::clock_gettime(libc::CLOCK_MONOTONIC, t.as_mut_ptr()),
                0
            );
        }
        t.assume_init()
    };
    std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// Bytes still available to the caller on the checkpoint filesystem.
pub fn available_bytes(fd: BorrowedFd<'_>) -> io::Result<u64> {
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: fd stays borrowed. Only read the output after a successful call.
    unsafe {
        if libc::fstatvfs(fd.as_raw_fd(), stat.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        let stat = stat.assume_init();
        Ok((stat.f_bavail as u128 * stat.f_frsize as u128).min(u64::MAX as u128) as u64)
    }
}
