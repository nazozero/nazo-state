use super::{Address, Master};
use crate::Transport as TcpStream;
use crate::resp_codec::{self, Frame, Limits, RespVersion};
use std::{
    io::{self, Read, Write},
    time::Duration,
};

#[derive(Debug)]
pub(super) enum Value {
    Text(Vec<u8>),
    Error(Vec<u8>),
    Int(i64),
    Array(Vec<Value>),
    Null,
}
impl Value {
    pub(super) fn text(&self) -> Option<&[u8]> {
        if let Self::Text(v) = self {
            Some(v)
        } else {
            None
        }
    }
    pub(super) fn integer(&self) -> Option<i64> {
        if let Self::Int(v) = self {
            Some(*v)
        } else {
            None
        }
    }
}
fn own(frame: Frame<'_>) -> io::Result<Value> {
    Ok(match frame {
        Frame::Simple(v) | Frame::Bulk(v) => Value::Text(v.to_vec()),
        Frame::Error(v) => Value::Error(v.to_vec()),
        Frame::Integer(v) => Value::Int(v),
        Frame::Array(v) => Value::Array(v.into_iter().map(own).collect::<io::Result<_>>()?),
        Frame::NullBulk | Frame::NullArray | Frame::Null => Value::Null,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected Sentinel peer reply",
            ));
        }
    })
}
fn encode(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(crate::resp::numeric_line(
        &mut [0; 24],
        b'*',
        args.len() as i64,
    ));
    for a in args {
        crate::resp::bulk(&mut out, Some(a));
    }
    out
}
pub(super) struct Link {
    socket: TcpStream,
    input: Vec<u8>,
    decoder: resp_codec::Decoder,
}
impl Link {
    pub(super) fn connect(
        address: &Address,
        user: &str,
        password: &str,
        timeout: Duration,
    ) -> io::Result<Self> {
        let socket = TcpStream::connect_timeout(&address.socket()?, timeout)?;
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        socket.set_nodelay(true)?;
        let mut link = Self {
            socket,
            input: Vec::new(),
            decoder: Default::default(),
        };
        if !password.is_empty() {
            let args = if user.is_empty() {
                vec![b"AUTH".as_slice(), password.as_bytes()]
            } else {
                vec![b"AUTH".as_slice(), user.as_bytes(), password.as_bytes()]
            };
            if !matches!(link.command(&args)?,Value::Text(v)if v==b"OK") {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Sentinel peer authentication failed",
                ));
            }
        }
        Ok(link)
    }
    fn next(&mut self) -> io::Result<Option<Value>> {
        let limits = Limits {
            max_frame: 64 * 1024 * 1024,
            max_bulk: 64 * 1024 * 1024,
            max_items: 65536,
        };
        match self
            .decoder
            .decode(&self.input, RespVersion::Resp2, limits)
            .map_err(io::Error::other)?
        {
            Some((frame, n)) => {
                let value = own(frame)?;
                self.input.drain(..n);
                Ok(Some(value))
            }
            None => Ok(None),
        }
    }
    pub(super) fn command(&mut self, args: &[&[u8]]) -> io::Result<Value> {
        self.socket.write_all(&encode(args))?;
        loop {
            if let Some(value) = self.next()? {
                return Ok(value);
            }
            let mut buf = [0; 8192];
            let n = self.socket.read(&mut buf)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.input.extend_from_slice(&buf[..n]);
        }
    }
    pub(super) fn subscribe(mut self) -> io::Result<Self> {
        if !matches!(
            self.command(&[b"SUBSCRIBE", b"__sentinel__:hello"])?,
            Value::Array(_)
        ) {
            return Err(io::Error::other("Sentinel hello subscription failed"));
        }
        self.socket.set_nonblocking(true)?;
        Ok(self)
    }
    pub(super) fn messages(&mut self) -> io::Result<Vec<Vec<u8>>> {
        let mut result = Vec::new();
        loop {
            while let Some(value) = self.next()? {
                if let Value::Array(v) = value
                    && v.len() == 3
                    && v[0].text() == Some(b"message")
                    && v[1].text() == Some(b"__sentinel__:hello")
                    && let Some(raw) = v[2].text()
                {
                    result.push(raw.to_vec());
                }
            }
            let mut buf = [0; 8192];
            match self.socket.read(&mut buf) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(result),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
    pub(super) fn data_command(&mut self, m: &Master, args: &[&[u8]]) -> io::Result<Value> {
        let name = String::from_utf8_lossy(args[0]).to_ascii_uppercase();
        if let Some(rename) = m.renamed.get(&name) {
            let mut words = args.to_vec();
            words[0] = rename.as_bytes();
            self.command(&words)
        } else {
            self.command(args)
        }
    }
}
