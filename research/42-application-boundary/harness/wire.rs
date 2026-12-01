use crate::adapter::{Key, Res};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub struct Wire {
    stream: BufReader<TcpStream>,
    request: Vec<u8>,
    line: Vec<u8>,
    value: Vec<u8>,
}
impl Wire {
    pub fn connect(addr: &str) -> Res<Self> {
        let s = TcpStream::connect(addr)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        s.set_write_timeout(Some(Duration::from_secs(20)))?;
        Ok(Self {
            stream: BufReader::with_capacity(65536, s),
            request: Vec::with_capacity(16384),
            line: Vec::with_capacity(128),
            value: Vec::with_capacity(4096),
        })
    }
    fn encode(out: &mut Vec<u8>, args: &[&[u8]]) -> io::Result<()> {
        write!(out, "*{}\r\n", args.len())?;
        for arg in args {
            write!(out, "${}\r\n", arg.len())?;
            out.extend_from_slice(arg);
            out.extend_from_slice(b"\r\n");
        }
        Ok(())
    }
    fn request(&mut self, args: &[&[u8]]) -> io::Result<()> {
        self.request.clear();
        Self::encode(&mut self.request, args)?;
        self.stream.get_mut().write_all(&self.request)
    }
    fn header(&mut self) -> Res<(u8, &[u8])> {
        self.line.clear();
        self.stream.read_until(b'\n', &mut self.line)?;
        let l = &self.line;
        if l.len() < 3 || !l.ends_with(b"\r\n") {
            return Err(io::Error::other("invalid reply").into());
        }
        let b = &l[1..l.len() - 2];
        if l[0] == b'-' {
            return Err(io::Error::other(String::from_utf8_lossy(b).into_owned()).into());
        }
        Ok((l[0], b))
    }
    fn number(b: &[u8]) -> Res<i64> {
        Ok(std::str::from_utf8(b)?.parse()?)
    }
    fn read_bulk(&mut self) -> Res<Option<&[u8]>> {
        let (t, b) = self.header()?;
        assert_eq!(t, b'$');
        let n = Self::number(b)?;
        if n == -1 {
            return Ok(None);
        }
        self.value.resize(n.try_into()?, 0);
        self.stream.read_exact(&mut self.value)?;
        let mut end = [0; 2];
        self.stream.read_exact(&mut end)?;
        assert_eq!(&end, b"\r\n");
        Ok(Some(&self.value))
    }
    pub fn bulk(&mut self, args: &[&[u8]]) -> Res<Option<&[u8]>> {
        self.request(args)?;
        self.read_bulk()
    }
    pub fn simple(&mut self, args: &[&[u8]], expected: &[u8]) -> Res<()> {
        self.request(args)?;
        let (t, b) = self.header()?;
        assert_eq!(t, b'+');
        assert_eq!(b, expected);
        Ok(())
    }
    pub fn integer(&mut self, args: &[&[u8]]) -> Res<i64> {
        self.request(args)?;
        let (t, b) = self.header()?;
        assert_eq!(t, b':');
        Self::number(b)
    }
    pub fn nil_or_ok(&mut self, args: &[&[u8]]) -> Res<bool> {
        self.request(args)?;
        let (t, b) = self.header()?;
        assert!((t == b'+' && b == b"OK") || (t == b'$' && b == b"-1"));
        Ok(t == b'+')
    }
    pub fn mget4(&mut self, k: &[Key; 4], c: impl Fn(usize, &[u8]) -> bool) -> Res<bool> {
        self.request(&[b"MGET", &k[0], &k[1], &k[2], &k[3]])?;
        let (t, b) = self.header()?;
        assert_eq!((t, b), (b'*', b"4".as_slice()));
        let mut pass = true;
        for i in 0..4 {
            pass &= self.read_bulk()?.is_some_and(|b| c(i, b));
        }
        Ok(pass)
    }
    pub fn pipe4(&mut self, k: &[Key; 4], c: impl Fn(usize, &[u8]) -> bool) -> Res<bool> {
        self.request.clear();
        for k in k {
            Self::encode(&mut self.request, &[b"GET", k])?;
        }
        self.stream.get_mut().write_all(&self.request)?;
        let mut pass = true;
        for i in 0..4 {
            pass &= self.read_bulk()?.is_some_and(|b| c(i, b));
        }
        Ok(pass)
    }
}
