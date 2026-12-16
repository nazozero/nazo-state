//! CPU checkpoints for slow-command estimates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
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

#[test]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cpu_sample_has_one_connection_thread_and_fixed_origin() {
    use std::time::{Duration, Instant};
    let t = Instant::now();
    let mut a = Window::default();
    let mut b = Window::default();
    let sample = |micros| Some(Sample { micros });
    assert_eq!(a.at(t, || sample(1)).unwrap().micros, 1);
    assert_eq!(b.at(t, || sample(4)).unwrap().micros, 4);
    assert_eq!(
        a.at(t + Duration::from_nanos(7_999), || panic!())
            .unwrap()
            .micros,
        1
    );
    let t2 = t + Duration::from_micros(8);
    assert_eq!(a.at(t2, || sample(2)).unwrap().micros, 2);
    assert_eq!(a.at(t, || sample(3)).unwrap().micros, 3);
    std::thread::scope(|s| {
        s.spawn(|| assert_eq!(a.at(t, || sample(6)).unwrap().micros, 6))
            .join()
            .unwrap();
    });
    assert_eq!(a.at(t, || sample(7)).unwrap().micros, 7);
    assert!(a.start(false, t).is_none());
    assert_eq!(a.at(t, || sample(8)).unwrap().micros, 8);
    assert!(a.at(t2, || None).is_none());
    assert_eq!(a.at(t2, || sample(9)).unwrap().micros, 9);
    a.clear();
    assert_eq!(a.at(t2, || sample(10)).unwrap().micros, 10);
}
