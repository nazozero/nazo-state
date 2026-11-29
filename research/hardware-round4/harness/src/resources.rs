//! Per-thread OS observations around the measurement bracket, not CPU cycles.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Timeval {
    seconds: std::ffi::c_long,
    micros: std::ffi::c_long,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Usage {
    user: Timeval,
    system: Timeval,
    max_rss: std::ffi::c_long,
    ix_rss: std::ffi::c_long,
    id_rss: std::ffi::c_long,
    is_rss: std::ffi::c_long,
    minor_faults: std::ffi::c_long,
    major_faults: std::ffi::c_long,
    swaps: std::ffi::c_long,
    in_blocks: std::ffi::c_long,
    out_blocks: std::ffi::c_long,
    messages_sent: std::ffi::c_long,
    messages_received: std::ffi::c_long,
    signals: std::ffi::c_long,
    voluntary_switches: std::ffi::c_long,
    involuntary_switches: std::ffi::c_long,
}
#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Usage) -> i32;
}
impl Usage {
    pub fn current() -> Option<Self> {
        let mut usage = Self::default();
        #[cfg(target_os = "linux")]
        // SAFETY: `usage` is an initialized, correctly sized Linux libc rusage
        // buffer. RUSAGE_THREAD=1 observes only this calling thread.
        unsafe {
            if getrusage(1, &mut usage) == 0 {
                return Some(usage);
            }
        }
        None
    }
    pub fn delta(before: Option<Self>, after: Option<Self>) -> Vec<(&'static str, u64)> {
        let (Some(a), Some(b)) = (before, after) else {
            return Vec::new();
        };
        let ns = |v: Timeval| v.seconds as u64 * 1_000_000_000 + v.micros as u64 * 1000;
        vec![
            (
                "os_thread_user_ns_bracket",
                ns(b.user).saturating_sub(ns(a.user)),
            ),
            (
                "os_thread_system_ns_bracket",
                ns(b.system).saturating_sub(ns(a.system)),
            ),
            (
                "os_thread_minor_faults_bracket",
                (b.minor_faults - a.minor_faults) as u64,
            ),
            (
                "os_thread_major_faults_bracket",
                (b.major_faults - a.major_faults) as u64,
            ),
            (
                "os_thread_voluntary_switches_bracket",
                (b.voluntary_switches - a.voluntary_switches) as u64,
            ),
            (
                "os_thread_involuntary_switches_bracket",
                (b.involuntary_switches - a.involuntary_switches) as u64,
            ),
        ]
    }
}
