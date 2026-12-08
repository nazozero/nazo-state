//! The default owner uses epoll. An explicit ring selection exercises batched,
//! one-shot readiness submissions with the same socket ownership and turn budgets.
mod ring;

use super::RawSocket;
use ring::Ring;
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

pub(crate) struct Poller(Backend);

enum Backend {
    Epoll(Epoll),
    Ring(Box<Ring>),
}

struct Epoll {
    fd: OwnedFd,
    events: Vec<libc::epoll_event>,
}

impl Epoll {
    fn control(&self, op: i32, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        let mut event = libc::epoll_event {
            events: mask as u32,
            u64: index as u64,
        };
        // SAFETY: event is initialized and live for this call.
        if unsafe { libc::epoll_ctl(self.fd.as_raw_fd(), op, fd, &mut event) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Poller {
    pub(crate) fn new(capacity: usize) -> io::Result<Self> {
        match std::env::var_os("NAZO_NETWORK_IO").as_deref() {
            Some(name) if name == "uring" => {
                return Ring::new(capacity).map(|ring| Self(Backend::Ring(Box::new(ring))));
            }
            None => {}
            Some(name) if name == "epoll" => {}
            Some(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected epoll or uring",
                ));
            }
        }
        // SAFETY: successful creation transfers a new file descriptor to this owner.
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(Self(Backend::Epoll(Epoll {
            fd,
            events: vec![libc::epoll_event { events: 0, u64: 0 }; capacity],
        })))
    }

    pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.control(libc::EPOLL_CTL_ADD, fd, index, mask),
            Backend::Ring(ring) => {
                ring.change(index, Some((fd, mask)));
                Ok(())
            }
        }
    }

    pub(crate) fn modify(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.control(libc::EPOLL_CTL_MOD, fd, index, mask),
            Backend::Ring(ring) => {
                ring.change(index, Some((fd, mask)));
                Ok(())
            }
        }
    }

    pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.control(libc::EPOLL_CTL_DEL, fd, index, 0),
            Backend::Ring(ring) => {
                ring.change(index, None);
                Ok(())
            }
        }
    }

    pub(crate) fn closing(&mut self, _fd: RawSocket, index: usize) -> io::Result<()> {
        // Last socket close removes the epoll watch. A submitted ring poll may
        // keep its own kernel reference and has to be cancelled explicitly.
        if let Backend::Ring(ring) = &mut self.0 {
            ring.change(index, None);
        }
        Ok(())
    }

    pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        match &mut self.0 {
            Backend::Epoll(ep) => {
                // SAFETY: ep.events covers the entire kernel output range.
                let count = unsafe {
                    libc::epoll_wait(
                        ep.fd.as_raw_fd(),
                        ep.events.as_mut_ptr(),
                        ep.events.len() as i32,
                        ms,
                    )
                };
                if count < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(count as usize)
                }
            }
            Backend::Ring(ring) => ring.wait(ms),
        }
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = (usize, i16)> + '_ {
        let (ep, ring) = match &self.0 {
            Backend::Epoll(ep) => (ep.events.as_slice(), &[][..]),
            Backend::Ring(ring) => (&[][..], ring.events.as_slice()),
        };
        ep.iter()
            .map(|e| (e.u64 as usize, e.events as i16))
            .chain(ring.iter().copied())
    }
}
