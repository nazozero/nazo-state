//! TLS record I/O for both reactor sockets and blocking peer connections.
//! Each socket has one I/O owner. PSYNC transfers ownership to a replication
//! thread and the follower alternates between a buffered reader and ACK writer.
mod config;
use config::POLICY;
pub(crate) use config::{configure, enabled};
use rustls::{ClientConnection, Connection, ServerConnection};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    ops::Deref,
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) struct Stream {
    tcp: TcpStream,
    reactor: bool,
    session: Option<Arc<Mutex<Connection>>>,
}

impl Deref for Stream {
    type Target = TcpStream;
    fn deref(&self) -> &TcpStream {
        &self.tcp
    }
}

impl Stream {
    fn new(tcp: TcpStream, session: Option<Connection>) -> Self {
        Self {
            tcp,
            reactor: false,
            session: session.map(|s| Arc::new(Mutex::new(s))),
        }
    }

    pub(crate) fn accept(tcp: TcpStream) -> io::Result<Self> {
        let mut stream = Self::server(tcp, POLICY.get().map(|p| &p.server))?;
        stream.reactor = true;
        Ok(stream)
    }

    #[cfg(feature = "cluster")]
    pub(crate) fn bus(tcp: TcpStream) -> io::Result<Self> {
        Self::server(tcp, POLICY.get().map(|p| &p.bus))
    }

    fn server(tcp: TcpStream, config: Option<&Arc<rustls::ServerConfig>>) -> io::Result<Self> {
        let session = config
            .map(|c| ServerConnection::new(c.clone()))
            .transpose()
            .map_err(io::Error::other)?;
        Ok(Self::new(tcp, session.map(Connection::Server)))
    }

    pub(crate) fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<Self> {
        let tcp = TcpStream::connect_timeout(addr, timeout)?;
        let Some(policy) = POLICY.get() else {
            return Ok(Self::new(tcp, None));
        };
        tcp.set_read_timeout(Some(timeout))?;
        tcp.set_write_timeout(Some(timeout))?;
        let mut conn = ClientConnection::new(policy.client.clone(), addr.ip().into())
            .map_err(io::Error::other)?;
        conn.complete_io(&mut &tcp)?;
        Ok(Self::new(tcp, Some(Connection::Client(conn))))
    }

    #[cfg(feature = "replication")]
    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            tcp: self.tcp.try_clone()?,
            reactor: false,
            session: self.session.clone(),
        })
    }

    #[cfg(feature = "replication")]
    pub(crate) fn plain(socket: TcpStream) -> Self {
        Self::new(socket, None)
    }

    // No other reactor I/O intervenes between draining and inspecting
    // plaintext. A clean TLS EOF also counts as readable.
    pub(crate) fn begin_turn(&self) -> io::Result<bool> {
        let Some(s) = &self.session else {
            return Ok(false);
        };
        let mut conn = s.lock().unwrap();
        self.drain(&mut conn)?;
        Ok(conn.reader().into_first_chunk().is_ok())
    }

    pub(crate) fn finish_turn(&self, closing: bool) -> io::Result<(bool, bool)> {
        let Some(s) = &self.session else {
            return Ok((false, false));
        };
        let mut conn = s.lock().unwrap();
        if closing {
            conn.send_close_notify();
            if let Err(e) = self.drain(&mut conn)
                && e.kind() != io::ErrorKind::WouldBlock
            {
                return Err(e);
            }
        }
        Ok((conn.wants_write(), conn.is_handshaking()))
    }

    pub(crate) fn readiness(&self, check_read: bool) -> (bool, bool) {
        let Some(s) = &self.session else {
            return (false, false);
        };
        let mut conn = s.lock().unwrap();
        let pending = conn.wants_write();
        (
            pending,
            !pending && check_read && conn.reader().into_first_chunk().is_ok(),
        )
    }

    fn drain(&self, conn: &mut Connection) -> io::Result<()> {
        while conn.wants_write() {
            if conn.write_tls(&mut &self.tcp)? == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        Ok(())
    }

    fn receive(&self, buf: &mut [u8], peek: bool) -> io::Result<usize> {
        let Some(session) = &self.session else {
            return if peek {
                self.tcp.peek(buf)
            } else {
                (&self.tcp).read(buf)
            };
        };
        if buf.is_empty() {
            return Ok(0);
        }
        let mut conn = session.lock().unwrap();
        loop {
            self.drain(&mut conn)?;
            match conn.reader().into_first_chunk() {
                Ok(bytes) => {
                    let n = bytes.len().min(buf.len());
                    if peek {
                        buf[..n].copy_from_slice(&bytes[..n]);
                        return Ok(n);
                    }
                    return conn.reader().read(buf);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            let n = conn.read_tls(&mut &self.tcp)?;
            conn.process_new_packets()
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }

    #[cfg(feature = "cluster")]
    pub(crate) fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.receive(buf, true)
    }
}

impl Read for &Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.receive(buf, false)
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.receive(buf, false)
    }
}
impl Write for &Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_vectored(&[io::IoSlice::new(buf)])
    }
    fn write_vectored(&mut self, bufs: &[io::IoSlice<'_>]) -> io::Result<usize> {
        let Some(session) = &self.session else {
            return (&self.tcp).write_vectored(bufs);
        };
        let mut conn = session.lock().unwrap();
        self.drain(&mut conn)?;
        let n = conn.writer().write_vectored(bufs)?;
        // Only the reactor can resume a partial TLS record on write readiness.
        // WouldBlock on a blocking peer socket can mean a write timeout.
        if let Err(e) = self.drain(&mut conn)
            && !(self.reactor && e.kind() == io::ErrorKind::WouldBlock)
        {
            return Err(e);
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(s) = &self.session {
            self.drain(&mut s.lock().unwrap())?
        }
        Ok(())
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        (&*self).flush()
    }
}

impl crate::connection::Channel for Stream {
    fn accept_socket(socket: TcpStream) -> io::Result<Self> {
        Self::accept(socket)
    }
    fn tcp(&self) -> &TcpStream {
        &self.tcp
    }
    fn tls(&self) -> Option<&Self> {
        Some(self)
    }
    #[cfg(feature = "replication")]
    fn replica_socket(&self) -> io::Result<Self> {
        self.try_clone()
    }
}
