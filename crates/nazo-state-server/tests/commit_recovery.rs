//! Exercise the same-key and independent Sync writes through real TCP owners.
//! This checks ACK/reopen semantics, not whether a particular run coalesces puts.
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const WRITERS: usize = 4;
const WAVES: usize = 3;
const WIDTHS: [usize; 4] = [4096, 16_384, 65_536, 65_537];

#[path = "support/directory.rs"]
mod directory;
use directory::Directory;

fn data_directory() -> Directory {
    std::env::var_os("NAZO_TEST_DATA_ROOT")
        .map(PathBuf::from)
        .map_or_else(Directory::new, Directory::in_root)
}

struct Server {
    child: Child,
    address: SocketAddr,
}

impl Server {
    fn start(directory: &Path, mode: &str) -> Self {
        Self::configured(directory, mode, "yes")
    }
    fn configured(directory: &Path, mode: &str, ack: &str) -> Self {
        Self::with_env(directory, mode, ack, &[])
    }

    fn with_env(directory: &Path, mode: &str, ack: &str, env: &[(&str, &str)]) -> Self {
        let binary = std::env::var_os("NAZO_SERVER_UNDER_TEST")
            .or_else(|| option_env!("CARGO_BIN_EXE_nazo-state-server").map(Into::into))
            .expect("Cargo server binary or NAZO_SERVER_UNDER_TEST");
        let mut command = Command::new(binary);
        command
            .envs(env.iter().copied())
            .args(["127.0.0.1:0", "8"])
            .arg(directory)
            .args([
                "--appendonly",
                "yes",
                "--appendfsync",
                mode,
                "--ack-after-write",
                ack,
            ])
            .stdout(Stdio::piped());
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
}

impl Drop for Server {
    fn drop(&mut self) {
        // Deliberately skip graceful shutdown and store destructors before reopen.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(stream: &mut impl Write, words: &[&[u8]]) {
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

#[test]
fn online_writeback_preserves_snapshot_and_suffix() {
    let payload = vec![b'x'; 64 << 10];
    for range in ["0", "4"] {
        let dir = data_directory();
        {
            let server = Server::with_env(
                &dir.0,
                "everysec",
                "yes",
                &[("NAZO_CHECKPOINT_SYNC_RANGE_MIB", range)],
            );
            let mut client = server.connect();
            for key in 0..144u16 {
                okay(&mut client, &[b"SET", &key.to_be_bytes(), &payload]);
            }
            for _ in 0..2 {
                okay(&mut client, &[b"NZCHECKPOINT"]);
                assert!(
                    fs::read(dir.0.join("state.wal"))
                        .unwrap()
                        .starts_with(b"NZSTFIX1")
                );
            }
            okay(&mut client, &[b"SET", b"tail", b"after"]);
            okay(&mut client, &[b"NZSYNC"]);
        }
        let server = Server::start(&dir.0, "everysec");
        let mut client = server.connect();
        for key in 0..144u16 {
            assert_eq!(get(&mut client, &key.to_be_bytes()), payload);
        }
        assert_eq!(get(&mut client, b"tail"), b"after");
        assert!(
            fs::read(dir.0.join("state.wal"))
                .unwrap()
                .starts_with(b"NZSTFIX1")
        );
    }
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
    let mode = "always";
    for explicit_barrier in [false, true] {
        for width in WIDTHS {
            for shared in [true, false] {
                let directory = data_directory();
                let mut server = Server::start(&directory.0, mode);
                let expected = concurrent_writes(&server, width, shared);
                if explicit_barrier {
                    okay(&mut server.connect(), &[b"NZSYNC"]);
                }
                // No later SET or different width can synchronize this case
                // before its ACK-only crash/reopen control.
                assert!(server.child.try_wait().unwrap().is_none());
                drop(server);
                let reopened = Server::start(&directory.0, mode);
                let mut reader = reopened.connect();
                for (key, bytes) in &expected {
                    assert_eq!(
                        get(&mut reader, key),
                        *bytes,
                        "mode={mode}, barrier={explicit_barrier}, key={key:?}"
                    );
                }
                println!(
                    "mode={mode} explicit_barrier={explicit_barrier} shared={shared} width={width} recovered_keys={} writers={WRITERS} waves={WAVES}",
                    expected.len()
                );
            }
        }
    }
}

#[test]
fn pipelined_writes_resume_after_an_input_gap_and_recover_in_order() {
    for mode in ["always", "everysec"] {
        let dir = data_directory();
        let server = Server::start(&dir.0, mode);
        let mut other = server.connect();
        let mut writer = server.connect();
        writer.set_nodelay(true).unwrap();
        okay(&mut other, &[b"SET", b"seq", b"0"]);

        // Leave a write outstanding while sending the next one. At the end
        // only a partial request is readable when the last reply is due.
        let mut increment = Vec::new();
        request(&mut increment, &[b"INCR", b"seq"]);
        let (prefix, suffix) = increment.split_at(increment.len() - 1);
        writer.write_all(&increment).unwrap();
        for i in 1..=64 {
            writer
                .write_all(if i == 64 { prefix } else { &increment })
                .unwrap();
            let expected = format!(":{i}\r\n");
            let mut reply = vec![0; expected.len()];
            writer.read_exact(&mut reply).unwrap();
            assert_eq!(reply, expected.as_bytes());
        }
        // No new WAL completion can rescue a missing read registration.
        writer.write_all(suffix).unwrap();
        let mut reply = [0; 5];
        writer.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b":65\r\n");
        assert_eq!(get(&mut writer, b"seq"), b"65");
        okay(&mut other, &[b"NZSYNC"]);
        drop(server);

        let reopened = Server::start(&dir.0, mode);
        assert_eq!(get(&mut reopened.connect(), b"seq"), b"65");
    }
}

#[test]
fn dependent_increments_and_mixed_pipeline_survive_the_ack_cut() {
    for mode in ["always", "no"] {
        let directory = data_directory();
        let server = Server::start(&directory.0, mode);
        let mut writer = server.connect();
        okay(&mut writer, &[b"SET", b"seq", b"0"]);
        let clients: Vec<_> = (0..4).map(|_| server.connect()).collect();
        let mut values = thread::scope(|scope| {
            let jobs: Vec<_> = clients
                .into_iter()
                .map(|mut stream| {
                    scope.spawn(move || {
                        stream
                            .write_all(&b"*2\r\n$4\r\nINCR\r\n$3\r\nseq\r\n".repeat(64))
                            .unwrap();
                        let mut reader = BufReader::new(stream);
                        (0..64)
                            .map(|_| {
                                let mut line = String::new();
                                reader.read_line(&mut line).unwrap();
                                line.trim()
                                    .strip_prefix(':')
                                    .unwrap()
                                    .parse::<usize>()
                                    .unwrap()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter()
                .flat_map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        values.sort_unstable();
        assert_eq!(values, (1..=256).collect::<Vec<_>>());
        request(&mut writer, &[b"HSET", b"doc", b"f", b"v"]);
        request(&mut writer, &[b"SET", b"last", b"ok"]);
        let mut replies = [0; 9];
        writer.read_exact(&mut replies).unwrap();
        assert_eq!(&replies, b":1\r\n+OK\r\n");
        if mode == "no" {
            okay(&mut writer, &[b"NZSYNC"]);
        }
        drop(server);
        let reopened = Server::start(&directory.0, mode);
        let mut client = reopened.connect();
        assert_eq!(get(&mut client, b"seq"), b"256");
        assert_eq!(get(&mut client, b"last"), b"ok");
        request(&mut client, &[b"HGET", b"doc", b"f"]);
        let mut field = [0; 7];
        client.read_exact(&mut field).unwrap();
        assert_eq!(&field, b"$1\r\nv\r\n");
    }
}

#[test]
fn retired_policies_are_rejected_before_opening_storage() {
    let directory = data_directory();
    for mode in [
        "write",
        "sync-group",
        "write-group",
        "sync-published",
        "write-published",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"))
            .args(["127.0.0.1:0", "8"])
            .arg(&directory.0)
            .arg(mode)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("unknown persistence mode"));
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 0);
    }
}

#[test]
fn a_half_close_drains_complete_commands_across_turns() {
    let mut packet = Vec::new();
    let value = [b'x'; 225];
    for i in 0..128 {
        request(
            &mut packet,
            &[b"SET", format!("k{i:03}").as_bytes(), &value],
        );
    }
    // Two full receive quanta let the durable reader see EOF before it runs
    // the first 64 commands. Neither the budget nor EOF may drop the rest.
    assert_eq!(packet.len(), 32 * 1024);
    for policy in ["everysec", "always"] {
        let dir = data_directory();
        {
            let server = Server::start(&dir.0, policy);
            let roundtrip = |bytes: &[u8]| {
                let mut client = server.connect();
                client.write_all(bytes).unwrap();
                client.shutdown(std::net::Shutdown::Write).unwrap();
                let mut replies = Vec::new();
                client.read_to_end(&mut replies).unwrap();
                replies
            };
            assert!(roundtrip(b"").is_empty());
            assert_eq!(roundtrip(&packet), b"+OK\r\n".repeat(128));
            let mut tail = packet.clone();
            tail.extend_from_slice(b"*3\r\n$3\r\nSET\r\n$4\r\nk127\r\n$3\r\nab");
            let mut expected = b"+OK\r\n".repeat(128);
            expected.extend_from_slice(b"-ERR Protocol error: truncated request\r\n");
            assert_eq!(roundtrip(&tail), expected);
            let mut quit = Vec::new();
            request(&mut quit, &[b"QUIT"]);
            request(&mut quit, &[b"DEL", b"k127"]);
            assert_eq!(roundtrip(&quit), b"+OK\r\n");
        }
        let server = Server::start(&dir.0, policy);
        assert_eq!(get(&mut server.connect(), b"k127"), value);
    }
}

#[test]
fn a_silent_final_write_reaches_the_wal_after_quit() {
    let mut packet = Vec::new();
    request(&mut packet, &[b"CLIENT", b"REPLY", b"OFF"]);
    request(&mut packet, &[b"SET", b"last", b"value"]);
    request(&mut packet, &[b"QUIT"]);
    for policy in ["everysec", "no"] {
        let dir = data_directory();
        let wal = dir.0.join("state.wal");
        {
            let server = Server::start(&dir.0, policy);
            let mut witness = server.connect();
            okay(&mut witness, &[b"SET", b"warm", b"1"]);
            let before = fs::metadata(&wal).unwrap().len();
            let mut silent = server.connect();
            silent.write_all(&packet).unwrap();
            assert_eq!(silent.read(&mut [0]).unwrap(), 0);
            assert_eq!(get(&mut witness, b"last"), b"value");
            // No other write, barrier or checkpoint may flush the missing turn.
            let until = Instant::now() + Duration::from_secs(5);
            while fs::metadata(&wal).unwrap().len() == before {
                assert!(Instant::now() < until, "{policy}: silent write stalled");
                thread::sleep(Duration::from_millis(5));
            }
        }
        let server = Server::start(&dir.0, policy);
        assert_eq!(get(&mut server.connect(), b"last"), b"value");
    }
}

#[test]
fn wal_policy_reports_effective_ack_and_barriers_survive_process_kill() {
    for policy in ["no", "everysec", "always"] {
        for ack in ["yes", "no"] {
            let dir = data_directory();
            let server = Server::configured(&dir.0, policy, ack);
            let mut socket = server.connect();
            for (key, val) in [
                ("appendonly", "yes"),
                ("appendfsync", policy),
                (
                    "ack-after-write",
                    if policy == "always" { "yes" } else { ack },
                ),
            ] {
                request(&mut socket, &[b"CONFIG", b"GET", key.as_bytes()]);
                let expected = format!(
                    "*2\r\n${}\r\n{key}\r\n${}\r\n{val}\r\n",
                    key.len(),
                    val.len()
                );
                let mut bytes = vec![0; expected.len()];
                socket.read_exact(&mut bytes).unwrap();
                assert_eq!(bytes, expected.as_bytes());
            }
            okay(&mut socket, &[b"SET", b"a", b"one"]);
            okay(&mut socket, &[b"NZCHECKPOINT"]);
            let mut other = server.connect();
            okay(&mut other, &[b"SET", b"b", b"two"]);
            okay(&mut socket, &[b"NZSYNC"]);
            drop(server);
            let reopened = Server::start(&dir.0, "always");
            let mut socket = reopened.connect();
            assert_eq!(get(&mut socket, b"a"), b"one");
            assert_eq!(get(&mut socket, b"b"), b"two");
        }
    }
}

#[test]
fn pipelined_set_batch_preserves_watch_ttl_stats_and_recovers_after_kill() {
    let dir = data_directory();
    {
        let server = Server::configured(&dir.0, "everysec", "yes");
        let mut writer = server.connect();
        let mut watcher = server.connect();

        // Seed a key with TTL and watch another key on a second connection.
        okay(&mut writer, &[b"SET", b"ttl_k", b"old", b"EX", b"3600"]);
        okay(&mut writer, &[b"SET", b"watch_k", b"init"]);
        okay(&mut watcher, &[b"WATCH", b"watch_k"]);
        okay(&mut watcher, &[b"MULTI"]);
        request(&mut watcher, &[b"SET", b"watch_k", b"tx_val"]);
        let mut queued = [0; 9];
        watcher.read_exact(&mut queued).unwrap();
        assert_eq!(&queued, b"+QUEUED\r\n");

        // Send a single pipelined burst of 18 plain SET commands (including same-key
        // overwrite, TTL overwrite, watched key overwrite, and distinct keys).
        let mut burst = Vec::new();
        let mut cmds: Vec<(Vec<u8>, Vec<u8>)> = vec![
            (b"dup_k".to_vec(), b"v1".to_vec()),
            (b"dup_k".to_vec(), b"v2".to_vec()),
            (b"ttl_k".to_vec(), b"cleared".to_vec()),
            (b"watch_k".to_vec(), b"batch_val".to_vec()),
        ];
        for i in 0..14u32 {
            cmds.push((
                format!("bk:{i}").into_bytes(),
                format!("bv:{i}").into_bytes(),
            ));
        }
        for (k, v) in &cmds {
            write!(burst, "*3\r\n$3\r\nSET\r\n${}\r\n", k.len()).unwrap();
            burst.extend_from_slice(k);
            write!(burst, "\r\n${}\r\n", v.len()).unwrap();
            burst.extend_from_slice(v);
            burst.extend_from_slice(b"\r\n");
        }
        writer.write_all(&burst).unwrap();
        let mut replies = vec![0; cmds.len() * 5];
        writer.read_exact(&mut replies).unwrap();
        assert!(replies.as_chunks::<5>().0.iter().all(|c| c == b"+OK\r\n"));

        // WATCH must abort EXEC (nil array *-1\r\n).
        request(&mut watcher, &[b"EXEC"]);
        let mut exec_reply = [0; 5];
        watcher.read_exact(&mut exec_reply).unwrap();
        assert_eq!(&exec_reply, b"*-1\r\n");

        // TTL must be cleared to -1.
        request(&mut writer, &[b"TTL", b"ttl_k"]);
        let mut ttl_reply = [0; 5];
        writer.read_exact(&mut ttl_reply).unwrap();
        assert_eq!(&ttl_reply, b":-1\r\n");

        // INFO commandstats must reflect all 20 SET calls (2 seed + 18 pipelined).
        request(&mut writer, &[b"INFO", b"commandstats"]);
        let mut reader = BufReader::new(&mut writer);
        let mut hdr = String::new();
        reader.read_line(&mut hdr).unwrap();
        let blen: usize = hdr[1..hdr.len() - 2].parse().unwrap();
        let mut body = vec![0; blen];
        reader.read_exact(&mut body).unwrap();
        let mut crlf = [0; 2];
        reader.read_exact(&mut crlf).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(
            text.contains("cmdstat_set:calls=20,"),
            "unexpected commandstats: {text}"
        );

        // Concurrent checkpoint + post-checkpoint pipelined batch before SIGKILL.
        okay(&mut watcher, &[b"NZCHECKPOINT"]);
        let mut tail_burst = Vec::new();
        for i in 0..8u32 {
            let k = format!("post:{i}");
            let v = format!("pv:{i}");
            write!(
                tail_burst,
                "*3\r\n$3\r\nSET\r\n${}\r\n{k}\r\n${}\r\n{v}\r\n",
                k.len(),
                v.len()
            )
            .unwrap();
        }
        writer.write_all(&tail_burst).unwrap();
        let mut tail_replies = vec![0; 8 * 5];
        writer.read_exact(&mut tail_replies).unwrap();
        assert!(
            tail_replies
                .as_chunks::<5>()
                .0
                .iter()
                .all(|c| c == b"+OK\r\n")
        );
        // Drop triggers immediate SIGKILL.
    }

    let reopened = Server::start(&dir.0, "everysec");
    let mut client = reopened.connect();
    assert_eq!(get(&mut client, b"dup_k"), b"v2");
    assert_eq!(get(&mut client, b"ttl_k"), b"cleared");
    assert_eq!(get(&mut client, b"watch_k"), b"batch_val");
    request(&mut client, &[b"TTL", b"ttl_k"]);
    let mut ttl_reply = [0; 5];
    client.read_exact(&mut ttl_reply).unwrap();
    assert_eq!(&ttl_reply, b":-1\r\n");
    for i in 0..14u32 {
        assert_eq!(
            get(&mut client, format!("bk:{i}").as_bytes()),
            format!("bv:{i}").into_bytes()
        );
    }
    for i in 0..8u32 {
        assert_eq!(
            get(&mut client, format!("post:{i}").as_bytes()),
            format!("pv:{i}").into_bytes()
        );
    }
}

#[test]
fn sync_turns_survive_peer_reuse_and_control_barriers() {
    let dir = data_directory();
    let server = Server::start(&dir.0, "always");
    let mut control = server.connect();
    for round in 0..3 {
        let mut clients = Vec::new();
        for i in 0..4 {
            let mut socket = server.connect();
            let key = format!("sync-{round}-{i}");
            let sibling = format!("{key}-sibling");
            request(
                &mut socket,
                &[b"MSET", key.as_bytes(), b"v", sibling.as_bytes(), b"kept"],
            );
            if i % 3 != 0 {
                request(&mut socket, &[b"GET", key.as_bytes()]);
                clients.push((socket, key));
            }
        }
        okay(&mut control, &[b"NZSYNC"]);
        for (mut socket, key) in clients {
            let mut response = [0; 12];
            socket.read_exact(&mut response).unwrap();
            assert_eq!(&response, b"+OK\r\n$1\r\nv\r\n");
            okay(&mut socket, &[b"SET", key.as_bytes(), b"done"]);
        }
    }
    drop(server);
    let reopened = Server::start(&dir.0, "always");
    let mut reader = reopened.connect();
    for round in 0..3 {
        for i in 0..4 {
            if i % 3 != 0 {
                let key = format!("sync-{round}-{i}");
                assert_eq!(get(&mut reader, key.as_bytes()), b"done");
                assert_eq!(
                    get(&mut reader, format!("{key}-sibling").as_bytes()),
                    b"kept"
                );
            }
        }
    }
}

#[test]
fn sync_batch_wake_slot_reuse_and_no_early_ack() {
    let dir = data_directory();
    let server = Server::start(&dir.0, "always");
    // Server::start configures CONNECTION_LIMIT = 8.
    let mut conns: Vec<_> = (0..8).map(|_| server.connect()).collect();
    // Wave 1: all 8 connections issue writes together to exercise batched wakeups.
    for (i, sock) in conns.iter_mut().enumerate() {
        let key = format!("bw-w1-{i}");
        request(sock, &[b"SET", key.as_bytes(), b"v1"]);
    }
    for sock in &mut conns {
        let mut resp = [0u8; 5];
        sock.read_exact(&mut resp).unwrap();
        assert_eq!(&resp, b"+OK\r\n");
    }
    // Wave 2: send writes on half the connections, drop them mid-flight, then
    // connect replacements that reuse the freed reactor slots.
    for i in (0..8).step_by(2) {
        let key = format!("bw-drop-{i}");
        request(&mut conns[i], &[b"SET", key.as_bytes(), b"dropped"]);
    }
    let mut kept: Vec<_> = conns
        .into_iter()
        .enumerate()
        .filter_map(|(i, sock)| (i % 2 == 1).then_some(sock))
        .collect();
    // Wait deterministically for the server to observe EOF and release permits
    // before reusing the freed reactor slots (Windows FlushFileBuffers can exceed 20ms).
    let deadline = Instant::now() + Duration::from_secs(10);
    for _ in 0..4 {
        let sock = loop {
            let mut candidate = server.connect();
            let mut pong = [0u8; 7];
            if candidate.write_all(b"*1\r\n$4\r\nPING\r\n").is_ok()
                && candidate.read_exact(&mut pong).is_ok()
                && &pong == b"+PONG\r\n"
            {
                break candidate;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for server to release dropped connection permits"
            );
            thread::sleep(Duration::from_millis(5));
        };
        kept.push(sock);
    }
    for (i, sock) in kept.iter_mut().enumerate() {
        let key = format!("bw-w2-{i}");
        request(sock, &[b"SET", key.as_bytes(), b"v2"]);
    }
    for sock in &mut kept {
        let mut resp = [0u8; 5];
        sock.read_exact(&mut resp).unwrap();
        assert_eq!(&resp, b"+OK\r\n");
    }
    drop(kept);
    drop(server);

    // Every acknowledged write across both waves must survive reopen.
    let reopened = Server::start(&dir.0, "always");
    let mut reader = reopened.connect();
    for i in 0..8 {
        assert_eq!(get(&mut reader, format!("bw-w1-{i}").as_bytes()), b"v1");
        assert_eq!(get(&mut reader, format!("bw-w2-{i}").as_bytes()), b"v2");
    }
}
