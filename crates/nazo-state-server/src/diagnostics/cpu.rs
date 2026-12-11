//! CPU checkpoints for slow commands; ordinary commands read no OS counters.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub(super) micros: u64,
}

#[cfg(unix)]
pub(super) fn sample() -> Option<Sample> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let who = libc::RUSAGE_THREAD;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let who = libc::RUSAGE_SELF;
    // SAFETY: getrusage writes one complete rusage on success; the buffer has
    // the platform ABI's size and alignment and is read only after success.
    if unsafe { libc::getrusage(who, usage.as_mut_ptr()) } != 0 {
        return None;
    }
    let usage = unsafe { usage.assume_init() };
    let micros = |time: libc::timeval| {
        (time.tv_sec.max(0) as u64)
            .saturating_mul(1_000_000)
            .saturating_add(time.tv_usec.max(0) as u64)
    };
    Some(Sample {
        micros: micros(usage.ru_utime).saturating_add(micros(usage.ru_stime)),
    })
}

#[cfg(windows)]
pub(super) fn sample() -> Option<Sample> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn GetThreadTimes(
            thread: *mut std::ffi::c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut created, mut exited, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: the pseudo-handle represents the current thread, and every output
    // pointer addresses a writable FILETIME with the documented Windows ABI.
    if unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    let micros = |time: FileTime| ((u64::from(time.high) << 32) | u64::from(time.low)) / 10;
    Some(Sample {
        micros: micros(user).saturating_add(micros(kernel)),
    })
}

#[cfg(not(any(unix, windows)))]
pub(super) fn sample() -> Option<Sample> {
    None
}

#[cfg(all(test, any(target_os = "linux", target_os = "android")))]
mod contract_tests;
