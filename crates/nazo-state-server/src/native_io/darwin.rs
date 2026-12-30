//! Single-owner level-triggered kqueue. The reactor owns every registered socket.
use super::{ERROR, HUP, READ, RawSocket, WRITE};
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    ptr,
};

pub(crate) struct Poller {
    queue: OwnedFd,
    events: Vec<libc::kevent>,
}

fn change(fd: RawSocket, index: usize, filter: i16, flags: u16) -> libc::kevent {
    libc::kevent {
        ident: fd as usize,
        filter,
        flags,
        fflags: 0,
        data: 0,
        udata: index as *mut libc::c_void,
    }
}

fn filter(mask: i16) -> i16 {
    match mask {
        READ => libc::EVFILT_READ,
        WRITE => libc::EVFILT_WRITE,
        _ => unreachable!(),
    }
}

impl Poller {
    pub(crate) fn new(capacity: usize) -> io::Result<Self> {
        // SAFETY: successful creation transfers ownership of a new descriptor.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            queue,
            events: vec![change(0, 0, 0, 0); capacity],
        })
    }

    fn apply(&self, changes: &[libc::kevent]) -> io::Result<()> {
        // No output slots: return registration errors directly without consuming
        // other peers' pending notifications. The reactor closes a failed peer.
        let n = unsafe {
            libc::kevent(
                self.queue.as_raw_fd(),
                changes.as_ptr(),
                changes.len() as _,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        self.apply(&[change(fd, index, filter(mask), libc::EV_ADD)])
    }

    pub(crate) fn modify(
        &mut self,
        fd: RawSocket,
        index: usize,
        before: i16,
        mask: i16,
    ) -> io::Result<()> {
        // A WAL wait can suspend both directions. Resume from the actual
        // registration, without deleting a filter that no longer exists.
        if before == 0 {
            return self.add(fd, index, mask);
        }
        let remove = change(fd, index, filter(before), libc::EV_DELETE);
        if mask == 0 {
            return self.apply(&[remove]);
        }
        self.apply(&[remove, change(fd, index, filter(mask), libc::EV_ADD)])
    }

    pub(crate) fn delete(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        // Only the admission source is suspended while its socket stays open.
        self.apply(&[change(fd, index, libc::EVFILT_READ, libc::EV_DELETE)])
    }

    pub(crate) fn closing(&mut self, _: RawSocket, _: usize) -> io::Result<()> {
        // Closing the last descriptor automatically removes its filters.
        Ok(())
    }

    pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        let ts = libc::timespec {
            tv_sec: (ms / 1000) as _,
            tv_nsec: ((ms % 1000) * 1_000_000) as _,
        };
        let timeout = if ms < 0 { ptr::null() } else { &ts };
        // SAFETY: the exclusive slice covers all requested output slots.
        let n = unsafe {
            libc::kevent(
                self.queue.as_raw_fd(),
                ptr::null(),
                0,
                self.events.as_mut_ptr(),
                self.events.len() as _,
                timeout,
            )
        };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = (usize, i16)> + '_ {
        self.events.iter().map(|event| {
            let mut mask = if event.filter == libc::EVFILT_READ {
                READ
            } else {
                WRITE
            };
            if event.flags & libc::EV_EOF != 0 {
                mask |= HUP;
            }
            if event.flags & libc::EV_ERROR != 0 {
                mask |= ERROR;
            }
            (event.udata as usize, mask)
        })
    }
}
