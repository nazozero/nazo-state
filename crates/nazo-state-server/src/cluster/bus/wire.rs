//! Cancellation at each underlying I/O operation, without a cloned socket or
//! transport registry. The existing per-operation timeouts remain unchanged.
use super::lifecycle::Owner;
use std::{
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    time::Duration,
};

pub(super) struct Wire<'a> {
    socket: TcpStream,
    owner: &'a Owner,
}

impl<'a> Wire<'a> {
    pub(super) fn new(socket: TcpStream, owner: &'a Owner) -> io::Result<Self> {
        let wire = Self { socket, owner };
        wire.check()?;
        Ok(wire)
    }

    pub(super) fn connect(
        owner: &'a Owner,
        address: &SocketAddr,
        timeout: Duration,
    ) -> io::Result<Self> {
        owner.check()?;
        Self::new(TcpStream::connect_timeout(address, timeout)?, owner)
    }

    pub(super) fn timeouts(&self, read: Duration, write: Duration) -> io::Result<()> {
        self.socket.set_read_timeout(Some(read))?;
        self.socket.set_write_timeout(Some(write))
    }

    pub(super) fn write_timeout(&self, timeout: Duration) -> io::Result<()> {
        self.socket.set_write_timeout(Some(timeout))
    }

    pub(super) fn check(&self) -> io::Result<()> {
        if let Err(error) = self.owner.check() {
            let _ = self.socket.shutdown(Shutdown::Both);
            return Err(error);
        }
        Ok(())
    }
}

impl Read for Wire<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.socket.read(bytes)
    }
}

impl Write for Wire<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.socket.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.check()?;
        self.socket.flush()
    }
}
