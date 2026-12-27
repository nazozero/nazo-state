//! CPU checkpoints for slow-command estimates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
    pub(super) micros: u64,
}

#[cfg(unix)]
fn usage_cpu(who: libc::c_int) -> Option<(u64, u64)> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage writes one complete rusage on success.
    if unsafe { libc::getrusage(who, usage.as_mut_ptr()) } != 0 {
        return None;
    }
    let usage = unsafe { usage.assume_init() };
    let micros = |time: libc::timeval| {
        (time.tv_sec.max(0) as u64)
            .saturating_mul(1_000_000)
            .saturating_add(time.tv_usec.max(0) as u64)
    };
    Some((micros(usage.ru_utime), micros(usage.ru_stime)))
}

#[cfg(unix)]
pub(super) fn sample() -> Option<Sample> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let who = libc::RUSAGE_THREAD;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let who = libc::RUSAGE_SELF;
    let (user, kernel) = usage_cpu(who)?;
    Some(Sample {
        micros: user.saturating_add(kernel),
    })
}

#[cfg(unix)]
pub(crate) fn process_cpu_micros() -> Option<(u64, u64)> {
    usage_cpu(libc::RUSAGE_SELF)
}

#[cfg(windows)]
fn cpu_times(process: bool) -> Option<(u64, u64)> {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn GetThreadTimes(
            thread: *mut std::ffi::c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetProcessTimes(
            process: *mut std::ffi::c_void,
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
    // SAFETY: the pseudo-handles are valid and all pointers are writable FILETIMEs.
    let ok = unsafe {
        if process {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        } else {
            GetThreadTimes(
                GetCurrentThread(),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        }
    };
    if ok == 0 {
        return None;
    }
    let micros = |time: FileTime| ((u64::from(time.high) << 32) | u64::from(time.low)) / 10;
    Some((micros(user), micros(kernel)))
}

#[cfg(windows)]
pub(super) fn sample() -> Option<Sample> {
    let (user, kernel) = cpu_times(false)?;
    Some(Sample {
        micros: user.saturating_add(kernel),
    })
}

#[cfg(windows)]
pub(crate) fn process_cpu_micros() -> Option<(u64, u64)> {
    cpu_times(true)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn sample() -> Option<Sample> {
    None
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn process_cpu_micros() -> Option<(u64, u64)> {
    None
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn thread_token() -> u64 {
    use std::{
        cell::Cell,
        sync::atomic::{AtomicU64, Ordering::Relaxed},
    };
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static TOKEN: Cell<u64> = const { Cell::new(0) };
    }
    let id = TOKEN.get();
    if id != 0 {
        return id;
    }
    #[cold]
    fn assign() -> u64 {
        let next = NEXT.fetch_add(1, Relaxed);
        TOKEN.set(next);
        next
    }
    assign()
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[derive(Default)]
enum Last {
    #[default]
    None,
    Instant(u64, std::time::Instant, Sample),
    Tsc(u64, u64, Sample),
}

// Only an embedded connection has this window. The server already shares a
// start across a reactor turn. Elapsed latency is always measured per command.
#[derive(Default)]
pub(crate) struct Window {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    last: Last,
}

impl Window {
    #[inline(always)]
    pub(crate) fn clear(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            if !matches!(self.last, Last::None) {
                self.last = Last::None;
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[inline(always)]
    pub(crate) fn start_ticks(
        &mut self,
        enabled: bool,
        now_tsc: &mut u64,
        ticks_8us: u64,
    ) -> Option<Sample> {
        if !enabled {
            if !matches!(self.last, Last::None) {
                self.last = Last::None;
            }
            return None;
        }
        let owner = thread_token();
        if let Last::Tsc(id, at, sample) = self.last
            && owner == id
            && super::clock::elapsed_ticks(at, *now_tsc) < ticks_8us
        {
            return Some(sample);
        }
        self.refresh_ticks(owner, now_tsc)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[cold]
    fn refresh_ticks(&mut self, owner: u64, now_tsc: &mut u64) -> Option<Sample> {
        let sample = sample();
        let after = super::clock::read_tsc();
        *now_tsc = after;
        self.last = match sample {
            Some(s) => Last::Tsc(owner, after, s),
            None => Last::None,
        };
        sample
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    #[inline(always)]
    pub(crate) fn start_ticks(
        &mut self,
        enabled: bool,
        _now_tsc: &mut u64,
        _ticks_8us: u64,
    ) -> Option<Sample> {
        enabled.then(sample).flatten()
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(crate) fn start(&mut self, enabled: bool, now: std::time::Instant) -> Option<Sample> {
        if !enabled {
            self.last = Last::None;
            return None;
        }
        self.at(now, sample)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn at(
        &mut self,
        now: std::time::Instant,
        read: impl FnOnce() -> Option<Sample>,
    ) -> Option<Sample> {
        let owner = thread_token();
        if let Last::Instant(id, at, sample) = self.last
            && owner == id
            && now
                .checked_duration_since(at)
                .is_some_and(|age| age < std::time::Duration::from_micros(8))
        {
            return Some(sample);
        }
        let sample = read();
        self.last = match sample {
            Some(s) => Last::Instant(owner, now, s),
            None => Last::None,
        };
        sample
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub(crate) fn start(&mut self, enabled: bool, _now: std::time::Instant) -> Option<Sample> {
        enabled.then(sample).flatten()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/diagnostics/cpu.rs"]
mod tests;
