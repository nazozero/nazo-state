use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

type Nazo = Store<[u8; 16], Vec<u8>>;

trait Engine: Send + Sync + 'static {
    fn get(&self, key: &[u8; 16], out: &mut Vec<u8>) -> io::Result<()>;
    fn set(&self, key: &[u8; 16], value: &[u8]) -> io::Result<()>;
}

fn bulk(out: &mut Vec<u8>, value: Option<&[u8]>) {
    if let Some(value) = value {
        out.push(b'$');
        write!(out, "{}\r\n", value.len()).unwrap();
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    } else {
        out.extend_from_slice(b"$-1\r\n");
    }
}

impl Engine for Nazo {
    fn get(&self, key: &[u8; 16], out: &mut Vec<u8>) -> io::Result<()> {
        self.read(key, |value| bulk(out, value.map(Vec::as_slice)));
        Ok(())
    }

    fn set(&self, key: &[u8; 16], value: &[u8]) -> io::Result<()> {
        drop(self.insert(*key, value.to_vec()));
        Ok(())
    }
}

impl Engine for Kevy {
    fn get(&self, key: &[u8; 16], out: &mut Vec<u8>) -> io::Result<()> {
        self.get_with(key, |value| bulk(out, value)).map_err(io::Error::other)
    }

    fn set(&self, key: &[u8; 16], value: &[u8]) -> io::Result<()> {
        if Kevy::set(self, key, value).map_err(io::Error::other)? {
            Ok(())
        } else {
            Err(io::Error::other("SET rejected"))
        }
    }
}

// This endpoint runs only a fixed binary-key workload, on loopback.
fn number(reader: &mut impl BufRead, line: &mut Vec<u8>, prefix: u8) -> io::Result<Option<usize>> {
    line.clear();
    if reader.take(24).read_until(b'\n', line)? == 0 {
        return Ok(None);
    }
    let n = line.strip_prefix(&[prefix]).and_then(|x| x.strip_suffix(b"\r\n"))
        .and_then(|x| std::str::from_utf8(x).ok()).and_then(|x| x.parse().ok())
        .ok_or_else(|| io::Error::other("invalid RESP frame length"))?;
    Ok(Some(n))
}

fn connection(stream: TcpStream, engine: &impl Engine) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut reader = BufReader::with_capacity(16 * 1024, stream);
    let mut args = [Vec::with_capacity(4), Vec::with_capacity(16), Vec::with_capacity(4096)];
    let mut line = Vec::with_capacity(24);
    let mut reply = Vec::with_capacity(8192);
    while let Some(n) = number(&mut reader, &mut line, b'*')? {
        if !(1..=args.len()).contains(&n) {
            return Err(io::Error::other("argument count outside benchmark grammar"));
        }
        for arg in &mut args[..n] {
            let size = number(&mut reader, &mut line, b'$')?
                .filter(|n| *n <= 65536).ok_or_else(|| io::Error::other("invalid bulk length"))?;
            arg.resize(size, 0);
            reader.read_exact(arg)?;
            let mut end = [0; 2];
            reader.read_exact(&mut end)?;
            if &end != b"\r\n" {
                return Err(io::Error::other("invalid bulk terminator"));
            }
        }

        reply.clear();
        match (n, args[0].as_slice()) {
            (1, b"PING") => reply.extend_from_slice(b"+PONG\r\n"),
            (2, b"GET") => {
                let key = args[1].as_slice().try_into().map_err(io::Error::other)?;
                engine.get(key, &mut reply)?;
            }
            (3, b"SET") => {
                let key = args[1].as_slice().try_into().map_err(io::Error::other)?;
                engine.set(key, &args[2])?;
                reply.extend_from_slice(b"+OK\r\n");
            }
            _ => reply.extend_from_slice(b"-ERR unsupported benchmark command\r\n"),
        }
        reader.get_mut().write_all(&reply)?;
    }
    Ok(())
}

fn serve(port: u16, engine: impl Engine) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let engine = Arc::new(engine);
    for stream in listener.incoming() {
        let stream = stream?;
        let engine = Arc::clone(&engine);
        thread::spawn(move || {
            if let Err(error) = connection(stream, engine.as_ref()) {
                eprintln!("{error}");
            }
        });
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let engine = args.next().ok_or("engine")?;
    let port = args.next().ok_or("port")?.parse()?;
    match engine.as_str() {
        "nazo" => serve(port, Nazo::with_shards(0, 256))?,
        "kevy" => serve(
            port,
            Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual())?,
        )?,
        _ => return Err("unknown engine".into()),
    }
    Ok(())
}

