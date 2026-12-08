use std::io;
/// Linux may return a pending connection's network error from accept.
pub(crate) fn accept_retry(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(
            libc::EINTR
                | libc::ECONNABORTED
                | libc::ECONNRESET
                | libc::ETIMEDOUT
                | libc::EPERM
                | libc::ESOCKTNOSUPPORT
                | libc::EPROTONOSUPPORT
                | libc::ENETDOWN
                | libc::EPROTO
                | libc::ENOPROTOOPT
                | libc::EHOSTDOWN
                | libc::ENONET
                | libc::EHOSTUNREACH
                | libc::EOPNOTSUPP
                | libc::ENETUNREACH
        )
    )
}

pub(crate) fn resource_pressure(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(
            libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM | libc::ENOSPC | libc::ENOSR
        )
    )
}

use std::{mem::MaybeUninit, net::TcpStream, os::fd::AsRawFd};

pub(crate) fn bytes_available(socket: &TcpStream) -> io::Result<usize> {
    let mut bytes = 0i32;
    // The exclusively owned socket stays open throughout this hint.
    if unsafe { libc::ioctl(socket.as_raw_fd(), libc::FIONREAD, &mut bytes) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(bytes.max(0) as usize)
}

pub(crate) fn recv(socket: &TcpStream, buffer: &mut [MaybeUninit<u8>]) -> io::Result<usize> {
    // recv initializes exactly the returned prefix within the exclusive slice.
    let n = unsafe {
        libc::recv(
            socket.as_raw_fd(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            0,
        )
    };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}
