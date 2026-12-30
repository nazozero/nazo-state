//! Select once per owner before registering any descriptor.
use super::{Epoll, RawSocket, ring::Ring};
use std::io;

pub(crate) struct Poller(Backend);

enum Backend {
    Epoll(Epoll),
    Ring(Box<Ring>),
}

impl Poller {
    pub(crate) fn new(capacity: usize) -> io::Result<Self> {
        let backend = std::env::var_os("NAZO_NETWORK_IO");
        match backend.as_deref().and_then(|s| s.to_str()) {
            Some("uring") => return Self::uring(capacity),
            Some("auto") => match Self::uring(capacity) {
                Ok(poller) => return Ok(poller),
                Err(error) => eprintln!("io_uring unavailable ({error}), using epoll"),
            },
            Some("epoll") => {}
            None if backend.is_none() => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected auto, epoll or uring",
                ));
            }
        }
        Epoll::open(capacity).map(|ep| Self(Backend::Epoll(ep)))
    }

    fn uring(capacity: usize) -> io::Result<Self> {
        Ring::new(capacity).map(|ring| Self(Backend::Ring(Box::new(ring))))
    }

    pub(crate) fn ring(&mut self) -> Option<&mut Ring> {
        match &mut self.0 {
            Backend::Ring(ring) => Some(ring),
            Backend::Epoll(_) => None,
        }
    }

    pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.add(fd, index, mask),
            Backend::Ring(ring) => {
                ring.change(index, Some((fd, mask)));
                Ok(())
            }
        }
    }

    pub(crate) fn modify(
        &mut self,
        fd: RawSocket,
        index: usize,
        before: i16,
        mask: i16,
    ) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.modify(fd, index, before, mask),
            Backend::Ring(ring) => {
                ring.change(index, Some((fd, mask)));
                Ok(())
            }
        }
    }

    pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.delete(fd, index),
            Backend::Ring(ring) => ring.delete(index),
        }
    }

    #[cfg(feature = "replication")]
    pub(crate) fn handoff(&self, index: usize) -> io::Result<()> {
        if let Backend::Ring(ring) = &self.0 {
            ring.handoff(index)?;
        }
        Ok(())
    }

    pub(crate) fn closing(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        // Duplicate socket descriptors may remain live after this owner closes.
        self.delete(fd, index)
    }

    pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.wait(ms),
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
