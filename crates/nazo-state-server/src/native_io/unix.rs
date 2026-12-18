//! POSIX payload I/O shared by all Unix readiness backends.
use std::io;
use std::{mem::MaybeUninit, net::TcpStream, os::fd::AsRawFd};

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
