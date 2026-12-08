//! Native Windows loopback control: readiness with synchronous payload I/O
//! versus one outstanding OVERLAPPED payload operation. Both echo the same bytes.
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    windows::run()
}

#[cfg(windows)]
mod windows {
    use polling::{Event, Events, PollMode, Poller};
    use std::{
        io::{self, Read, Write},
        net::{TcpListener, TcpStream},
        os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle},
        ptr, thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, ERROR_OPERATION_ABORTED},
        Networking::WinSock::{WSA_IO_PENDING, WSABUF, WSAGetLastError, WSARecv, WSASend},
        System::IO::{CancelIoEx, CreateIoCompletionPort, GetQueuedCompletionStatus, OVERLAPPED},
    };

    fn sockets() -> io::Result<(TcpStream, TcpStream)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let client = TcpStream::connect(listener.local_addr()?)?;
        let (server, _) = listener.accept()?;
        client.set_nodelay(true)?;
        server.set_nodelay(true)?;
        Ok((client, server))
    }

    struct Port<'a> {
        port: OwnedHandle,
        socket: &'a TcpStream,
    }
    impl<'a> Port<'a> {
        fn new(socket: &'a TcpStream) -> io::Result<Self> {
            // SAFETY: atomically creates a port and associates the live socket.
            let handle = unsafe {
                CreateIoCompletionPort(socket.as_raw_socket() as _, ptr::null_mut(), 1, 1)
            };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: we own this newly created completion port handle.
            Ok(Self {
                port: unsafe { OwnedHandle::from_raw_handle(handle) },
                socket,
            })
        }

        fn transfer(&self, dst: &mut [u8], send: bool, cancel: bool) -> io::Result<usize> {
            let mut op = OVERLAPPED::default();
            let op_ptr: *mut OVERLAPPED = &mut op;
            let mut flags = 0;
            let socket = self.socket.as_raw_socket() as usize;
            let buffer = WSABUF {
                len: dst.len().try_into().unwrap(),
                buf: dst.as_mut_ptr(),
            };
            // SAFETY: exactly one submitted operation uses this socket. op and
            // dst retain their addresses up to the terminal packet below.
            let result = unsafe {
                if send {
                    WSASend(socket, &buffer, 1, ptr::null_mut(), 0, op_ptr, None)
                } else {
                    WSARecv(
                        socket,
                        &buffer,
                        1,
                        ptr::null_mut(),
                        &mut flags,
                        op_ptr,
                        None,
                    )
                }
            };
            if result != 0 {
                let error = unsafe { WSAGetLastError() };
                if error != WSA_IO_PENDING {
                    return Err(io::Error::from_raw_os_error(error));
                }
            }
            let mut cancel_error = None;
            if cancel && unsafe { CancelIoEx(socket as _, op_ptr) } == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
                    cancel_error = Some(error);
                    let _ = self.socket.shutdown(std::net::Shutdown::Both);
                }
            }
            let mut n = 0;
            let mut key = 0;
            let mut finished = ptr::null_mut();
            // SAFETY: successful immediate and pending submissions both post
            // a completion. Cancellation cannot end either borrow on its own.
            let ok = unsafe {
                GetQueuedCompletionStatus(
                    self.port.as_raw_handle(),
                    &mut n,
                    &mut key,
                    &mut finished,
                    u32::MAX,
                )
            };
            if finished != op_ptr || key != 1 {
                // The probe cannot release memory on an unaccounted packet.
                std::process::abort();
            }
            if let Some(e) = cancel_error {
                return Err(e);
            }
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(n as usize)
        }

        fn exact(&self, mut buf: &mut [u8], send: bool) -> io::Result<()> {
            while !buf.is_empty() {
                let n = self.transfer(buf, send, false)?;
                if n == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                buf = &mut buf[n..];
            }
            Ok(())
        }
    }

    struct Readiness<'a> {
        os: Poller,
        events: Events,
        socket: &'a TcpStream,
    }
    impl<'a> Readiness<'a> {
        fn new(socket: &'a TcpStream) -> io::Result<Self> {
            socket.set_nonblocking(true)?;
            let os = Poller::new()?;
            // SAFETY: this guard deregisters the socket before the borrow ends.
            unsafe {
                os.add_with_mode(socket, Event::readable(1), PollMode::Level)?;
            }
            Ok(Self {
                os,
                events: Events::new(),
                socket,
            })
        }

        fn wait(&mut self) -> io::Result<()> {
            self.events.clear();
            if self
                .os
                .wait(&mut self.events, Some(Duration::from_secs(10)))?
                == 0
            {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Ok(())
        }

        fn echo(&mut self, buf: &mut [u8]) -> io::Result<()> {
            let mut used = 0;
            while used < buf.len() {
                self.wait()?;
                match self.socket.read(&mut buf[used..]) {
                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => used += n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e),
                }
            }
            let mut sent = 0;
            let mut waiting = false;
            while sent < buf.len() {
                match self.socket.write(&buf[sent..]) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => sent += n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        if !waiting {
                            self.os.modify_with_mode(
                                self.socket,
                                Event::writable(1),
                                PollMode::Level,
                            )?;
                            waiting = true;
                        }
                        self.wait()?;
                    }
                    Err(e) => return Err(e),
                }
            }
            if waiting {
                self.os
                    .modify_with_mode(self.socket, Event::readable(1), PollMode::Level)?;
            }
            Ok(())
        }
    }
    impl Drop for Readiness<'_> {
        fn drop(&mut self) {
            let _ = self.os.delete(self.socket);
        }
    }

    pub(super) fn run() -> io::Result<()> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        if args.first().is_some_and(|mode| mode == "cancel") {
            let mut byte = [0];
            for i in 0..128 {
                let (mut client, server) = sockets()?;
                let port = Port::new(&server)?;
                client.write_all(&[i])?;
                port.exact(&mut byte, false)?;
                assert_eq!(byte, [i]);
                let err = port.transfer(&mut byte, false, true).unwrap_err();
                assert_eq!(err.raw_os_error(), Some(ERROR_OPERATION_ABORTED as i32));
                // Winsock requires retiring the socket after cancellation.
                // The next connection can now safely reuse the payload storage.
            }
            println!(r#"{{"payload_cancel_and_retire":128}}"#);
            return Ok(());
        }
        let (mut client, server) = sockets()?;
        assert_eq!(
            args.len(),
            3,
            "usage: afd|overlapped BYTES ROUNDS, or cancel"
        );
        let bytes: usize = args[1].parse().unwrap();
        let rounds: usize = args[2].parse().unwrap();
        assert!((1..=65536).contains(&bytes) && (1..=1000000).contains(&rounds));
        let mut receive = vec![0; bytes];
        let mode = args[0].as_str();
        let worker = thread::spawn(move || -> io::Result<(u128, u128)> {
            let mut request = vec![0x5a; bytes];
            let mut response = vec![0; bytes];
            let mut samples = Vec::with_capacity(rounds);
            let mut elapsed = 0;
            for n in 0..(rounds + 64) {
                request[0] = n as u8;
                let start = Instant::now();
                client.write_all(&request)?;
                client.read_exact(&mut response)?;
                let wall = start.elapsed().as_nanos();
                if response != request {
                    return Err(io::Error::other("echo mismatch"));
                }
                if n >= 64 {
                    elapsed += wall;
                    samples.push(wall);
                }
            }
            samples.sort_unstable();
            Ok((elapsed, samples[(rounds * 99).div_ceil(100) - 1]))
        });
        match mode {
            "afd" => {
                let mut os = Readiness::new(&server)?;
                for _ in 0..rounds + 64 {
                    os.echo(&mut receive)?;
                }
            }
            "overlapped" => {
                let port = Port::new(&server)?;
                for _ in 0..rounds + 64 {
                    port.exact(&mut receive, false)?;
                    port.exact(&mut receive, true)?;
                }
            }
            _ => panic!("unknown mode"),
        }
        let (elapsed, p99) = worker.join().unwrap()?;
        println!(
            r#"{{"payload":"{mode}","bytes":{bytes},"rounds":{rounds},"sum_rtt_ns":{elapsed},"p99_ns":{p99}}}"#
        );
        Ok(())
    }
}
