//! Exercise the same-key SyncGroup eligibility range through real TCP owners.
//! This checks ACK/reopen semantics, not whether a particular run coalesces puts.
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const WRITERS: usize = 4;
const WAVES: usize = 3;
const WIDTHS: [usize; 4] = [4096, 16_384, 65_536, 65_537];

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::var_os("NAZO_TEST_DATA_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        loop {
            let path = root.join(format!(
                "nazo-sync-group-recovery-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Server {
    child: Child,
    address: SocketAddr,
}

impl Server {
    fn start(directory: &Path, mode: &str, disable_group: bool) -> Self {
        let binary = std::env::var_os("NAZO_SERVER_UNDER_TEST")
            .or_else(|| option_env!("CARGO_BIN_EXE_nazo-state-server").map(Into::into))
            .expect("Cargo server binary or NAZO_SERVER_UNDER_TEST");
        let mut command = Command::new(binary);
        command
            .args(["127.0.0.1:0", "8"])
            .arg(directory)
            .arg(mode)
            .stdout(Stdio::piped())
            .env_remove("NAZO_TEST_DISABLE_GROUP");
        if disable_group {
            command.env("NAZO_TEST_DISABLE_GROUP", "1");
        }
        let mut server = Self {
            child: command.spawn().expect("start real server"),
            address: "127.0.0.1:0".parse().unwrap(),
        };
        let output = server.child.stdout.take().unwrap();
        let (send, receive) = mpsc::channel();
        let startup = thread::spawn(move || {
            let mut line = String::new();
            let result = BufReader::new(output).read_line(&mut line).map(|_| line);
            let _ = send.send(result);
        });
        let line = receive
            .recv_timeout(Duration::from_secs(20))
            .expect("bounded server startup")
            .expect("server startup line");
        startup.join().unwrap();
        server.address = line.trim().parse().expect("server startup address");
        server
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(10)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        stream
    }

    fn crash(mut self) -> i32 {
        use std::os::unix::process::ExitStatusExt;
        assert!(self.child.try_wait().unwrap().is_none());
        self.child.kill().expect("signal live service after ACKs");
        let status = self.child.wait().expect("reap signaled service");
        let signal = status.signal().expect("service exited without a signal");
        assert_eq!(signal, 9, "service did not cross the SIGKILL boundary");
        signal
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Deliberately skip graceful shutdown and store destructors before reopen.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(stream: &mut TcpStream, words: &[&[u8]]) {
    let mut packet = format!("*{}\r\n", words.len()).into_bytes();
    for word in words {
        write!(packet, "${}\r\n", word.len()).unwrap();
        packet.extend_from_slice(word);
        packet.extend_from_slice(b"\r\n");
    }
    stream.write_all(&packet).unwrap();
}

fn okay(stream: &mut TcpStream, words: &[&[u8]]) {
    request(stream, words);
    let mut bytes = [0; 5];
    stream.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"+OK\r\n");
}

fn get(stream: &mut TcpStream, key: &[u8]) -> Vec<u8> {
    request(stream, &[b"GET", key]);
    let mut reader = BufReader::new(stream);
    let mut header = String::new();
    reader.read_line(&mut header).unwrap();
    assert!(
        header.starts_with('$') && header.ends_with("\r\n"),
        "{header:?}"
    );
    let size: usize = header[1..header.len() - 2].parse().unwrap();
    assert!(
        size <= *WIDTHS.last().unwrap(),
        "unexpected value size {size}"
    );
    let mut value = vec![0; size];
    reader.read_exact(&mut value).unwrap();
    let mut suffix = [0; 2];
    reader.read_exact(&mut suffix).unwrap();
    assert_eq!(&suffix, b"\r\n");
    value
}

fn value(width: usize, writer: usize, wave: usize) -> Vec<u8> {
    // An ASCII first byte keeps the encoded value exactly `width` bytes long.
    let mut bytes = vec![b'a' + writer as u8; width];
    let label = format!("writer={writer};wave={wave};width={width};");
    bytes[..label.len()].copy_from_slice(label.as_bytes());
    bytes[width - 1] = wave as u8;
    bytes
}

fn concurrent_writes(server: &Server, width: usize, shared: bool) -> Vec<(Vec<u8>, Vec<u8>)> {
    let keys: Vec<Vec<u8>> = (0..WRITERS)
        .map(|writer| {
            format!(
                "{}:{width}:{}",
                if shared { "shared" } else { "private" },
                if shared { 0 } else { writer }
            )
            .into_bytes()
        })
        .collect();
    // A pre-existing live key exercises ordinary unconditional replacement.
    let mut observer = server.connect();
    for key in &keys {
        okay(&mut observer, &[b"SET", key, b"initial"]);
    }
    let sockets: Vec<_> = (0..WRITERS).map(|_| server.connect()).collect();
    thread::scope(|scope| {
        let mut workers = Vec::new();
        let mut starts = Vec::new();
        for (writer, (key, mut socket)) in keys.iter().zip(sockets).enumerate() {
            let (start, ready) = mpsc::channel();
            starts.push(start);
            workers.push(scope.spawn(move || {
                // If a later thread cannot spawn, unwinding drops all senders
                // and wakes existing workers instead of stranding a barrier.
                if ready.recv().is_err() {
                    return;
                }
                for wave in 0..WAVES {
                    let bytes = value(width, writer, wave);
                    okay(&mut socket, &[b"SET", key, &bytes]);
                }
            }));
        }
        for start in starts {
            start.send(()).unwrap();
        }
        for worker in workers {
            worker.join().unwrap();
        }
    });
    if shared {
        let actual = get(&mut observer, &keys[0]);
        assert!(
            (0..WRITERS).any(|writer| actual == value(width, writer, WAVES - 1)),
            "last shared value must be one of the fully ACKed final wave"
        );
        vec![(keys[0].clone(), actual)]
    } else {
        keys.into_iter()
            .enumerate()
            .map(|(writer, key)| {
                let actual = get(&mut observer, &key);
                assert_eq!(actual, value(width, writer, WAVES - 1));
                (key, actual)
            })
            .collect()
    }
}

#[test]
fn concurrent_sync_values_survive_ack_and_barrier_reopen() {
    for (mode, disable_group) in [("sync", false), ("sync", true), ("sync-group", false)] {
        for explicit_barrier in [false, true] {
            for width in WIDTHS {
                for shared in [true, false] {
                    let directory = Directory::new();
                    let server = Server::start(&directory.0, mode, disable_group);
                    let expected = concurrent_writes(&server, width, shared);
                    if explicit_barrier {
                        okay(&mut server.connect(), &[b"NZSYNC"]);
                    }
                    // No later SET or different width can synchronize this case
                    // before its ACK-only crash/reopen control.
                    let crash_signal = server.crash();
                    let reopened = Server::start(&directory.0, mode, disable_group);
                    let mut reader = reopened.connect();
                    for (key, bytes) in &expected {
                        assert_eq!(
                            get(&mut reader, key),
                            *bytes,
                            "mode={mode}, disabled={disable_group}, barrier={explicit_barrier}, key={key:?}"
                        );
                    }
                    println!(
                        "mode={mode} disable_group={disable_group} explicit_barrier={explicit_barrier} shared={shared} width={width} recovered_keys={} writers={WRITERS} waves={WAVES} crash_signal={crash_signal}",
                        expected.len()
                    );
                }
            }
        }
    }
}
