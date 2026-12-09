//! Runtime selection is compiled only into the Linux research binary.
use super::{Epoll, RawSocket, ring::Ring};
use std::io;

pub(crate) struct Poller(Backend);

enum Backend {
    Epoll(Epoll),
    Ring(Box<Ring>),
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
        Epoll::open(capacity).map(|ep| Self(Backend::Epoll(ep)))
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

    pub(crate) fn modify(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.modify(fd, index, mask),
            Backend::Ring(ring) => {
                ring.change(index, Some((fd, mask)));
                Ok(())
            }
        }
    }

    pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        match &mut self.0 {
            Backend::Epoll(ep) => ep.delete(fd, index),
            Backend::Ring(ring) => {
                ring.change(index, None);
                Ok(())
            }
        }
    }

    pub(crate) fn closing(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        // Duplicate socket descriptors may remain live after this owner closes.
        match &mut self.0 {
            Backend::Epoll(ep) => ep.delete(fd, index),
            Backend::Ring(ring) => {
                ring.change(index, None);
                Ok(())
            }
        }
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
