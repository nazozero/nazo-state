//! Level-triggered fallback for event-port targets. The service bounds this
//! table at admission; idle workers sleep in poll with no background scanning.
use super::*;

pub(crate) struct Poller(Vec<libc::pollfd>);

impl Poller {
    pub(crate) fn new(capacity: usize) -> io::Result<Self> {
        Ok(Self(vec![
            libc::pollfd {
                fd: -1,
                events: 0,
                revents: 0
            };
            capacity
        ]))
    }

    pub(crate) fn add(&mut self, fd: RawSocket, index: usize, mask: i16) -> io::Result<()> {
        self.modify(fd, index, 0, mask)
    }

    pub(crate) fn modify(
        &mut self,
        fd: RawSocket,
        index: usize,
        _before: i16,
        mask: i16,
    ) -> io::Result<()> {
        if index >= self.0.len() {
            self.0.resize(
                index + 1,
                libc::pollfd {
                    fd: -1,
                    events: 0,
                    revents: 0,
                },
            );
        }
        let events = match mask {
            READ => libc::POLLIN,
            WRITE => libc::POLLOUT,
            0 => 0,
            _ => unreachable!(),
        };
        self.0[index] = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        Ok(())
    }

    pub(crate) fn delete(&mut self, _fd: RawSocket, index: usize) -> io::Result<()> {
        self.0[index].fd = -1;
        self.0[index].revents = 0;
        Ok(())
    }

    pub(crate) fn closing(&mut self, fd: RawSocket, index: usize) -> io::Result<()> {
        self.delete(fd, index)
    }

    pub(crate) fn wait(&mut self, ms: i32) -> io::Result<usize> {
        // SAFETY: this owner holds exclusive access to this bounded pollfd array.
        let count = unsafe { libc::poll(self.0.as_mut_ptr(), self.0.len() as _, ms) };
        if count < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(count as usize)
        }
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = (usize, i16)> + '_ {
        self.0.iter().enumerate().filter_map(|(index, item)| {
            let flags = item.revents;
            if flags == 0 {
                return None;
            }
            let mut mask = 0;
            if flags & libc::POLLIN != 0 {
                mask |= READ;
            }
            if flags & libc::POLLOUT != 0 {
                mask |= WRITE;
            }
            if flags & libc::POLLHUP != 0 {
                mask |= HUP;
            }
            if flags & (libc::POLLERR | libc::POLLNVAL) != 0 {
                mask |= ERROR;
            }
            Some((index, mask))
        })
    }
}
