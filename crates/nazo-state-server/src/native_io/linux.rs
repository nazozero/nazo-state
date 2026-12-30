//! Level-triggered epoll. One owner controls registration, waiting and socket lifetime.
use super::RawSocket;
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

#[cfg(feature = "io-uring")]
mod buffers;
#[cfg(feature = "io-uring")]
mod ring;
#[cfg(feature = "io-uring")]
mod selection;
#[cfg(not(feature = "io-uring"))]
pub(crate) use Epoll as Poller;
#[cfg(feature = "io-uring")]
pub(crate) use selection::Poller;

pub(crate) struct Epoll {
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

    #[cfg(not(feature = "io-uring"))]
    pub(crate) fn new(capacity: usize) -> io::Result<Self> {
        if std::env::var_os("NAZO_NETWORK_IO").is_some_and(|name| name != "epoll" && name != "auto")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "this Linux build supports epoll",
            ));
        }
        Self::open(capacity)
    }

    fn open(capacity: usize) -> io::Result<Self> {
        // SAFETY: successful creation transfers a new file descriptor to this owner.
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        Ok(Self {
            fd,
            events: vec![libc::epoll_event { events: 0, u64: 0 }; capacity],
        })
    }

    pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_ADD, fd, index, mask)
    }

    pub(crate) fn modify(
        &mut self,
        fd: RawSocket,
        index: usize,
        _before: i16,
        mask: i16,
    ) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_MOD, fd, index, mask)
    }

    pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        self.control(libc::EPOLL_CTL_DEL, fd, index, 0)
    }

    #[cfg(not(feature = "io-uring"))]
    pub(crate) fn closing(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        // Connection management and replication retain duplicate descriptors.
        // Retire the token before closing this owner or reusing its slot.
        self.delete(fd, index)
    }

    pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        // SAFETY: events covers the entire kernel output range.
        let count = unsafe {
            libc::epoll_wait(
                self.fd.as_raw_fd(),
                self.events.as_mut_ptr(),
                self.events.len() as i32,
                ms,
            )
        };
        if count < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(count as usize)
        }
    }

    #[cfg(not(feature = "io-uring"))]
    pub(crate) fn events(&self) -> impl Iterator<Item = (usize, i16)> + '_ {
        self.events
            .iter()
            .map(|e| (e.u64 as usize, e.events as i16))
    }
}
