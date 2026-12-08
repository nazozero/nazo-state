//! Native socket notifications outside Linux. Operation buffers are borrowed
//! only for synchronous nonblocking recv/send, including on the IOCP path.
use super::{ERROR, HUP, READ, RawSocket, WRITE};
use std::{io, mem::MaybeUninit, net::TcpStream};

#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(windows)]
use std::os::windows::io::AsRawSocket;
#[cfg(windows)]
use windows_sys::Win32::Networking::WinSock as wsa;

// Event ports on illumos/Solaris only support oneshot. poll(2) preserves the
// service's level contract there without repeatedly resubmitting interests.
#[cfg(any(target_os = "illumos", target_os = "solaris"))]
#[path = "poll.rs"]
mod notifications;
#[cfg(not(any(target_os = "illumos", target_os = "solaris")))]
mod notifications {
    use super::*;
    use polling::{Event, Events, PollMode};
    use std::{num::NonZeroUsize, time::Duration};

    #[cfg(unix)]
    use std::os::fd::BorrowedFd as Borrowed;
    #[cfg(windows)]
    use std::os::windows::io::BorrowedSocket as Borrowed;

    pub(crate) struct Poller {
        os: polling::Poller,
        events: Events,
        // polling requires explicit deletion before a source closes. On a
        // reactor error or unwind, its source and peer table outlive this guard.
        registered: Vec<Option<RawSocket>>,
    }

    fn interest(index: usize, mask: i16) -> Event {
        Event::new(index, mask & READ != 0, mask & WRITE != 0).with_interrupt()
    }

    impl Poller {
        pub(crate) fn new(capacity: usize) -> io::Result<Self> {
            let capacity = NonZeroUsize::new(capacity)
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            Ok(Self {
                os: polling::Poller::new()?,
                events: Events::with_capacity(capacity),
                registered: vec![None; capacity.get()],
            })
        }

        pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
            debug_assert!(self.registered[index].is_none());
            // SAFETY: the single reactor owns the source until closing()/delete()
            // or Poller::drop; the submitted operation borrows no payload bytes.
            let result = unsafe {
                self.os
                    .add_with_mode(fd, interest(index, mask), PollMode::Level)
            };
            if let Err(e) = result {
                // A backend may have inserted its source before a kernel
                // registration failed. The caller still owns the descriptor.
                let _ = self.os.delete(unsafe { Borrowed::borrow_raw(fd) });
                return Err(e);
            }
            self.registered[index] = Some(fd);
            Ok(())
        }

        pub(crate) fn modify(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
            debug_assert_eq!(self.registered[index], Some(fd));
            // SAFETY: modify is called with the live source from this slot.
            let source = unsafe { Borrowed::borrow_raw(fd) };
            self.os
                .modify_with_mode(source, interest(index, mask), PollMode::Level)
        }

        pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
            debug_assert_eq!(self.registered[index], Some(fd));
            // SAFETY: the caller keeps this source open until deletion succeeds.
            self.os.delete(unsafe { Borrowed::borrow_raw(fd) })?;
            self.registered[index] = None;
            Ok(())
        }

        pub(crate) fn closing(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
            self.delete(fd, index)
        }

        pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
            let timeout = u64::try_from(ms).ok().map(Duration::from_millis);
            self.events.clear();
            self.os.wait(&mut self.events, timeout)
        }

        pub(crate) fn events(&self) -> impl Iterator<Item = (usize, i16)> + '_ {
            self.events.iter().map(|ev| {
                let mut mask = 0;
                if ev.readable {
                    mask |= READ;
                }
                if ev.writable {
                    mask |= WRITE;
                }
                if ev.is_interrupt() {
                    mask |= HUP;
                }
                if ev.is_err() == Some(true) {
                    mask |= ERROR;
                }
                (ev.key, mask)
            })
        }
    }

    impl Drop for Poller {
        fn drop(&mut self) {
            for &fd in self.registered.iter().flatten() {
                // SAFETY: peers and admission source outlive the poller,
                // including on early returns and unwinding.
                let _ = self.os.delete(unsafe { Borrowed::borrow_raw(fd) });
            }
        }
    }
}
pub(crate) use notifications::Poller;

#[cfg(unix)]
pub(crate) fn bytes_available(socket: &TcpStream) -> io::Result<usize> {
    let mut queued: libc::c_int = 0;
    // SAFETY: FIONREAD fills a single integer and takes no lasting borrow.
    if unsafe { libc::ioctl(socket.as_raw_fd(), libc::FIONREAD, &mut queued) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(queued.max(0) as usize)
    }
}

#[cfg(windows)]
pub(crate) fn bytes_available(socket: &TcpStream) -> io::Result<usize> {
    let mut queued = 0;
    // SAFETY: FIONREAD fills a single ULONG on this live socket.
    if unsafe { wsa::ioctlsocket(socket.as_raw_socket() as _, wsa::FIONREAD, &mut queued) } < 0 {
        Err(wsa_error())
    } else {
        Ok(queued as usize)
    }
}

pub(crate) fn recv(socket: &TcpStream, dst: &mut [MaybeUninit<u8>]) -> io::Result<usize> {
    // SAFETY: dst is writable for the nonblocking call. Only the returned
    // prefix is initialized; neither backend retains a reference.
    #[cfg(unix)]
    let n = unsafe { libc::recv(socket.as_raw_fd(), dst.as_mut_ptr().cast(), dst.len(), 0) };
    #[cfg(windows)]
    let n = unsafe {
        wsa::recv(
            socket.as_raw_socket() as _,
            dst.as_mut_ptr().cast(),
            dst.len().min(i32::MAX as usize) as i32,
            0,
        )
    };
    #[cfg(unix)]
    let error = io::Error::last_os_error;
    #[cfg(windows)]
    let error = wsa_error;
    if n < 0 { Err(error()) } else { Ok(n as usize) }
}

#[cfg(windows)]
fn wsa_error() -> io::Error {
    // SAFETY: queries only this thread's last Winsock error.
    io::Error::from_raw_os_error(unsafe { wsa::WSAGetLastError() })
}

pub(crate) fn accept_retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::TimedOut
    )
}

pub(crate) fn resource_pressure(error: &io::Error) -> bool {
    #[cfg(unix)]
    let pressure = matches!(
        error.raw_os_error(),
        Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM | libc::ENOSPC)
    );
    #[cfg(windows)]
    let pressure = matches!(error.raw_os_error(), Some(wsa::WSAEMFILE | wsa::WSAENOBUFS));
    pressure || error.kind() == io::ErrorKind::OutOfMemory
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn level_read_and_retired_registration() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut first, _) = listener.accept().unwrap();
        let mut second_writer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (second, _) = listener.accept().unwrap();
        let mut poller = Poller::new(1).unwrap();
        let raw = super::super::raw_socket;
        poller.add(raw(&first), 0, READ).unwrap();
        writer.write_all(b"ab").unwrap();
        assert_eq!(poller.wait(3000).unwrap(), 1);
        let mut byte = [0];
        first.read_exact(&mut byte).unwrap();
        // Leaving the second byte in the socket must deliver READ again
        // without re-registering, even when driven by an IOCP completion.
        assert_eq!(poller.wait(3000).unwrap(), 1);
        assert!(
            poller
                .events()
                .any(|(id, mask)| id == 0 && mask & READ != 0)
        );
        poller.closing(raw(&first), 0).unwrap();
        drop(first);
        drop(writer);
        poller.add(raw(&second), 0, READ).unwrap();
        // The old registration is still readable at retirement. A late
        // completion cannot report it as the new socket's readiness.
        assert_eq!(poller.wait(20).unwrap(), 0);
        second_writer.write_all(b"x").unwrap();
        assert_eq!(poller.wait(3000).unwrap(), 1);
        assert!(
            poller
                .events()
                .any(|(id, mask)| id == 0 && mask & READ != 0)
        );
        poller.closing(raw(&second), 0).unwrap();
    }
}
