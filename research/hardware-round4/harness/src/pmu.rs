//! Linux perf_event_open, per calling thread, user-space only. No escalation.
//! Raw counts and enabled/running times are returned without silent scaling.
use std::io;

#[derive(Debug, Default)]
pub struct Observation {
    pub values: Option<Vec<(&'static str, u64)>>,
    pub enabled_ns: Option<u64>,
    pub running_ns: Option<u64>,
    pub error: Option<String>,
}

pub struct Group {
    fds: Vec<i32>,
    error: Option<String>,
}

const EVENTS: [(&str, u64); 6] = [
    ("cycles", 0),
    ("instructions", 1),
    ("cache_references", 2),
    ("cache_misses", 3),
    ("branches", 4),
    ("branch_misses", 5),
];

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn syscall(number: std::ffi::c_long, ...) -> std::ffi::c_long;
    fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
    fn read(fd: i32, buffer: *mut std::ffi::c_void, count: usize) -> isize;
    fn close(fd: i32) -> i32;
}

#[cfg(target_arch = "x86_64")]
const SYS_PERF_EVENT_OPEN: std::ffi::c_long = 298;
#[cfg(target_arch = "aarch64")]
const SYS_PERF_EVENT_OPEN: std::ffi::c_long = 241;

#[repr(C)]
#[derive(Default)]
struct Attr {
    kind: u32,
    size: u32,
    config: u64,
    sample_period: u64,
    sample_type: u64,
    read_format: u64,
    flags: u64,
    wakeup_events: u32,
    bp_type: u32,
    config1: u64,
}

impl Group {
    pub fn open() -> Self {
        let mut group = Self {
            fds: Vec::new(),
            error: None,
        };
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        for &(name, config) in &EVENTS {
            let attr = Attr {
                kind: 0,
                size: std::mem::size_of::<Attr>() as u32,
                config,
                read_format: (1 << 3) | 1 | 2,
                flags: 1 | (1 << 5) | (1 << 6),
                ..Attr::default()
            };
            let leader = group.fds.first().copied().unwrap_or(-1);
            // SAFETY: initialized kernel ABI struct, valid pointer throughout syscall;
            // pid=0 and cpu=-1 attach only to the current calling thread.
            let fd = unsafe {
                syscall(
                    SYS_PERF_EVENT_OPEN,
                    &attr as *const Attr,
                    0_i32,
                    -1_i32,
                    leader,
                    8_u64,
                )
            } as i32;
            if fd < 0 {
                group.error = Some(format!("{name}: {}", io::Error::last_os_error()));
                break;
            }
            group.fds.push(fd);
        }
        #[cfg(not(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )))]
        {
            group.error = Some("perf_event_open unsupported on this target".to_owned());
        }
        group
    }

    pub fn start(&mut self) {
        if self.error.is_some() || self.fds.is_empty() {
            return;
        }
        #[cfg(target_os = "linux")]
        // SAFETY: fds are owned open perf group descriptors. GROUP is the documented flag.
        unsafe {
            if ioctl(self.fds[0], 0x2403, 1_u64) != 0 || ioctl(self.fds[0], 0x2400, 1_u64) != 0 {
                self.error = Some(format!("enable: {}", io::Error::last_os_error()));
            }
        }
    }

    pub fn stop(&mut self) -> Observation {
        let mut result = Observation {
            error: self.error.clone(),
            ..Observation::default()
        };
        if result.error.is_some() || self.fds.is_empty() {
            return result;
        }
        #[cfg(target_os = "linux")]
        // SAFETY: kernel writes at most the supplied buffer length; read layout is
        // nr, enabled, running, then one value for each group member (no IDs).
        unsafe {
            if ioctl(self.fds[0], 0x2401, 1_u64) != 0 {
                result.error = Some(format!("disable: {}", io::Error::last_os_error()));
                return result;
            }
            let mut data = [0_u64; 3 + EVENTS.len()];
            let bytes = std::mem::size_of_val(&data);
            let got = read(self.fds[0], data.as_mut_ptr().cast(), bytes);
            if got != bytes as isize || data[0] != EVENTS.len() as u64 {
                result.error = Some(format!(
                    "short/invalid PMU group read: {got}, nr={}",
                    data[0]
                ));
                return result;
            }
            result.enabled_ns = Some(data[1]);
            result.running_ns = Some(data[2]);
            if data[2] == 0 {
                result.error = Some("PMU group never scheduled".to_owned());
                return result;
            }
            result.values = Some(
                EVENTS
                    .iter()
                    .enumerate()
                    .map(|(i, &(name, _))| (name, data[3 + i]))
                    .collect(),
            );
        }
        result
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        for &fd in &self.fds {
            // SAFETY: every fd was opened here and is closed exactly once.
            unsafe {
                close(fd);
            }
        }
    }
}
