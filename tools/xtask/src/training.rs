//! The child owns a fresh working directory and must exit normally to flush LLVM.
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use nazo_state_server::resp_codec::{Frame, Limits, RespVersion, decode, encode};

use crate::workloads;

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct Failed(&'static str);
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "training phase {} failed", self.0)
    }
}

/// Only lifecycle timeouts may disable an optional layout pass. Socket timeouts
/// and invalid or unexpected replies always fail the build.
#[derive(Debug)]
pub(crate) struct Timeout(&'static str);
impl fmt::Display for Timeout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "server {} timed out", self.0)
    }
}

pub fn fatal(error: &anyhow::Error) -> bool {
    error.is::<Failed>() && !error.is::<Timeout>()
}

pub struct Client<S = TcpStream> {
    pub stream: S,
    input: Vec<u8>,
    consumed: usize,
}

impl Client {
    pub fn connect(addr: SocketAddr) -> Result<Self> {
        let stream = TcpStream::connect_timeout(&addr, TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        Ok(Self::new(stream))
    }
}

pub fn command(line: &str, out: &mut Vec<u8>) -> Result<()> {
    encode_args(line.split_ascii_whitespace().map(str::as_bytes), out)
}

pub fn encode_args<'a>(args: impl Iterator<Item = &'a [u8]>, out: &mut Vec<u8>) -> Result<()> {
    encode(
        &Frame::Array(args.map(Frame::Bulk).collect()),
        RespVersion::Resp2,
        out,
    )?;
    Ok(())
}

impl<S: Read + Write> Client<S> {
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            input: Vec::new(),
            consumed: 0,
        }
    }

    pub fn reply<T>(&mut self, check: impl FnOnce(Frame<'_>) -> Result<T>) -> Result<T> {
        loop {
            if let Some((reply, size)) = decode(
                &self.input[self.consumed..],
                RespVersion::Resp2,
                Limits::default(),
            )? {
                self.consumed += size;
                return check(reply);
            }
            self.input.drain(..self.consumed);
            self.consumed = 0;
            let mut buf = [0; 8192];
            let n = self.stream.read(&mut buf)?;
            ensure!(n != 0, "unexpected EOF in RESP reply");
            self.input.extend_from_slice(&buf[..n]);
        }
    }

    pub fn request<T>(
        &mut self,
        line: &str,
        check: impl FnOnce(Frame<'_>) -> Result<T>,
    ) -> Result<T> {
        self.request_args(line.split_ascii_whitespace().map(str::as_bytes), check)
            .with_context(|| format!("command {line}"))
    }

    pub fn request_args<'a, T>(
        &mut self,
        args: impl Iterator<Item = &'a [u8]>,
        check: impl FnOnce(Frame<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut bytes = Vec::new();
        encode_args(args, &mut bytes)?;
        self.stream.write_all(&bytes)?;
        self.reply(check)
    }

    pub fn drain(&mut self, count: usize) -> Result<()> {
        for _ in 0..count {
            self.reply(success)?;
        }
        Ok(())
    }

    pub fn pipeline(&mut self, lines: impl IntoIterator<Item = impl AsRef<str>>) -> Result<()> {
        let mut bytes = Vec::new();
        let mut count = 0;
        for line in lines {
            command(line.as_ref(), &mut bytes)?;
            count += 1;
        }
        self.stream.write_all(&bytes)?;
        self.drain(count)
    }
}

pub fn success(reply: Frame<'_>) -> Result<()> {
    if let Frame::Error(message) | Frame::BulkError(message) = reply {
        bail!("command rejected: {}", String::from_utf8_lossy(message));
    }
    Ok(())
}

fn address(child: &mut Child) -> Result<SocketAddr> {
    let stdout = child.stdout.take().context("missing child stdout")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout.take(256)).read_line(&mut line);
        let _ = tx.send(result.map(|_| line));
    });
    let line = match rx.recv_timeout(TIMEOUT) {
        Ok(result) => result?,
        Err(mpsc::RecvTimeoutError::Timeout) => return Err(anyhow::Error::msg(Timeout("startup"))),
        Err(err) => return Err(err.into()),
    };
    ensure!(line.ends_with('\n'), "incomplete server address: {line:?}");
    let addr: SocketAddr = line.trim().parse()?;
    ensure!(addr.ip().is_loopback(), "unexpected server address {addr}");
    Ok(addr)
}

fn shutdown(child: &mut Child, mut client: Client) -> Result<()> {
    let mut bytes = Vec::new();
    command("SHUTDOWN NOSAVE", &mut bytes)?;
    client.stream.write_all(&bytes)?;
    drop(client);
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "server exited with {status}");
            return Ok(());
        }
        if start.elapsed() >= TIMEOUT {
            return Err(anyhow::Error::msg(Timeout("shutdown")));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

type Observer<'a> = &'a mut dyn FnMut(u32, bool) -> Result<()>;

pub fn run(
    binary: &Path,
    dir: &Path,
    phase: &'static str,
    mut observe: Option<Observer<'_>>,
) -> Result<()> {
    let mut cmd = Command::new(binary);
    cmd.args(["127.0.0.1:0", "64"]);
    match phase {
        "write" | "sync" => {
            cmd.arg(dir.join(phase)).args([
                "--appendfsync",
                if phase == "write" { "no" } else { "always" },
            ]);
        }
        "everysec" => {
            cmd.arg(dir.join(phase))
                .args(["--appendfsync", "everysec", "--ack-after-write", "no"]);
        }
        "disk" | "tiered" => {
            cmd.arg(dir.join(phase)).arg(phase);
            if phase == "tiered" {
                cmd.arg("1mb");
            }
        }
        _ => {}
    }
    let mut child = cmd
        .current_dir(dir)
        .env("LLVM_PROFILE_FILE", dir.join(format!("{phase}.profraw")))
        .stdout(Stdio::piped())
        .spawn()
        .context(Failed(phase))?;
    let result = (|| {
        let addr = address(&mut child)?;
        let mut client = Client::connect(addr)?;
        client.request("PING", |reply| {
            ensure!(
                reply == Frame::Simple(b"PONG"),
                "expected PONG, got {reply:?}"
            );
            Ok(())
        })?;
        if let Some(f) = &mut observe {
            f(child.id(), false)?;
        }
        workloads::execute(phase, &mut client)?;
        if let Some(f) = &mut observe {
            f(child.id(), true)?;
        }
        shutdown(&mut child, client)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result.context(Failed(phase))
}
#[cfg(test)]
#[path = "../tests/unit/training.rs"]
mod tests;
