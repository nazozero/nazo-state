//! Per-owner socket registration and nonblocking receive. No engine, WAL or runtime dependencies.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_socket;
#[cfg(target_os = "linux")]
pub(super) use linux::Poller;
#[cfg(target_os = "linux")]
pub(super) use linux_socket::{accept_retry, resource_pressure};

#[cfg(not(target_os = "linux"))]
mod portable;
#[cfg(not(target_os = "linux"))]
pub(super) use portable::{Poller, accept_retry, resource_pressure};
#[cfg(windows)]
pub(super) use portable::{bytes_available, recv};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub(super) use unix::{bytes_available, recv};

pub(super) const READ: i16 = 1;
pub(super) const WRITE: i16 = 4;
pub(super) const ERROR: i16 = 8;
pub(super) const HUP: i16 = 16;
// Asynchronous registration ran out of kernel resources.
#[cfg(all(target_os = "linux", feature = "research-uring"))]
pub(super) const REGISTER_PRESSURE: i16 = i16::MIN;

#[cfg(unix)]
pub(super) type RawSocket = std::os::fd::RawFd;
#[cfg(windows)]
pub(super) type RawSocket = std::os::windows::io::RawSocket;

#[cfg(unix)]
pub(super) fn raw_socket(s: &impl std::os::fd::AsRawFd) -> RawSocket {
    s.as_raw_fd()
}
#[cfg(windows)]
pub(super) fn raw_socket(s: &impl std::os::windows::io::AsRawSocket) -> RawSocket {
    s.as_raw_socket()
}
