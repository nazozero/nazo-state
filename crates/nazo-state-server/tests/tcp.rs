mod protocol;

#[path = "../src/limits.rs"]
mod limits;

use nazo_state::{Change, DurableStore, FixedClock};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[path = "support/directory.rs"]
mod directory;
use directory::Directory;

struct Server {
    child: Child,
    address: SocketAddr,
}

impl Server {
    fn start(directory: Option<&Path>) -> Self {
        Self::start_mode(directory, None)
    }

    fn start_mode(directory: Option<&Path>, mode: Option<&str>) -> Self {
        Self::with_databases(directory, mode, None)
    }

    fn with_databases(directory: Option<&Path>, mode: Option<&str>, count: Option<&str>) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"));
        cmd.args(["127.0.0.1:0", "8"]);
        if let Some(path) = directory {
            cmd.arg(path);
            if let Some(mode) = mode {
                match mode {
                    "write" => cmd.args(["--appendfsync", "no"]),
                    "everysec" => cmd.args(["--appendfsync", "everysec"]),
                    "everysec-ack" => {
                        cmd.args(["--appendfsync", "everysec", "--ack-after-write", "yes"])
                    }
                    _ => cmd.args(["--appendfsync", "always"]),
                };
            }
        }
        if let Some(count) = count {
            cmd.args(["--databases", count]);
        }
        Self::spawn(cmd)
    }

    fn spawn(mut cmd: Command) -> Self {
        let mut child = cmd.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        Self {
            child,
            address: line.trim().parse().expect("server startup address"),
        }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect_timeout(&self.address, Duration::from_secs(3)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn frame(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    write!(out, "*{}\r\n", args.len()).unwrap();
    for &arg in args {
        write!(out, "${}\r\n", arg.len()).unwrap();
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn expect(stream: &mut TcpStream, commands: &[&[&[u8]]], expected: &[u8]) {
    let packet: Vec<_> = commands.iter().flat_map(|args| frame(args)).collect();
    stream.write_all(&packet).unwrap();
    let mut reply = vec![0; expected.len()];
    stream.read_exact(&mut reply).unwrap();
    assert_eq!(reply, expected);
}

fn future_ms() -> u64 {
    (SystemTime::now() + Duration::from_secs(3600))
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn atomic_writes_keep_pipeline_order_and_the_last_duplicate_value() {
    let directory = Directory::new();
    for storage in [None, Some(directory.0.as_path())] {
        let server = Server::start(storage);
        let mut client = server.connect();
        expect(
            &mut client,
            &[
                &[b"SET", b"k", b"ttl", b"PX", b"60000"],
                &[b"MSET", b"k", b"first", b"", b"\0", b"k", b"last", b"kept", b"v"],
                &[b"MSET", b"k", b"uncommitted", b"dangling"],
                &[b"MGET", b"", b"k", b"dangling"],
                &[b"PTTL", b"k"],
                &[b"DEL", b"missing", b"k", b"k", b""],
                &[b"MGET", b"k", b""],
            ],
            b"+OK\r\n+OK\r\n-ERR wrong number of arguments for 'mset' command\r\n*3\r\n$1\r\n\0\r\n$4\r\nlast\r\n$-1\r\n:-1\r\n:2\r\n*2\r\n$-1\r\n$-1\r\n",
        );
        if storage.is_some() {
            expect(&mut client, &[&[b"NZSYNC"]], b"+OK\r\n");
            drop(client);
            drop(server);
            let reopened = Server::start(storage);
            expect(
                &mut reopened.connect(),
                &[&[b"MGET", b"k", b"", b"dangling", b"kept"]],
                b"*4\r\n$-1\r\n$-1\r\n$-1\r\n$1\r\nv\r\n",
            );
        }
    }
}

#[test]
fn two_pair_mset_preserves_watch_expiry_and_binary_values() {
    let directory = Directory::new();
    for storage in [None, Some(directory.0.as_path())] {
        let server = Server::start(storage);
        let mut writer = server.connect();
        let mut watcher = server.connect();
        expect(
            &mut writer,
            &[&[b"SET", b"k", b"old", b"PX", b"60000"]],
            b"+OK\r\n",
        );
        expect(&mut watcher, &[&[b"WATCH", b"k"]], b"+OK\r\n");
        expect(
            &mut writer,
            &[
                &[b"MSET", b"k", b"first", b"k", b"\xfflast"],
                &[b"PTTL", b"k"],
                &[b"GET", b"k"],
                &[b"MSET", b"k", b"longer", b"other", b"\xff"],
                &[b"MGET", b"k", b"other"],
            ],
            b"+OK\r\n:-1\r\n$5\r\n\xfflast\r\n+OK\r\n*2\r\n$6\r\nlonger\r\n$1\r\n\xff\r\n",
        );
        expect(
            &mut watcher,
            &[&[b"MULTI"], &[b"GET", b"k"], &[b"EXEC"]],
            b"+OK\r\n+QUEUED\r\n*-1\r\n",
        );
    }
}

#[test]
fn ordered_replies_and_watch_own_write_in_both_modes() {
    let directory = Directory::new();
    for storage in [None, Some(directory.0.as_path())] {
        let server = Server::start(storage);
        let mut conn = server.connect();
        let key: &[u8] = b"k\x00\xff";
        expect(
            &mut conn,
            &[
                &[b"SET", key, b"v"],
                &[b"EXISTS", key],
                &[b"EXISTS", key, key],
                &[b"EXISTS", b"missing", key, key],
                &[b"GET", key],
                &[b"STRLEN", key],
            ],
            b"+OK\r\n:1\r\n:2\r\n:2\r\n$1\r\nv\r\n:1\r\n",
        );
        let mut batch = server.connect();
        expect(
            &mut batch,
            &[
                &[b"WATCH", key],
                &[b"SET", key, b"changed"],
                &[b"MULTI"],
                &[b"DEL", key],
                &[b"EXEC"],
            ],
            b"+OK\r\n+OK\r\n+OK\r\n+QUEUED\r\n*-1\r\n",
        );
        expect(&mut conn, &[&[b"GET", key]], b"$7\r\nchanged\r\n");
    }
}

#[test]
fn conditional_set_keeps_or_removes_the_exact_deadline() {
    let directory = Directory::new();
    let at = future_ms().to_string();
    for path in [None, Some(directory.0.as_path())] {
        let server = Server::start(path);
        expect(
            &mut server.connect(),
            &[
                &[b"SET", b"k", b"a", b"NX", b"PXAT", at.as_bytes()],
                &[b"SET", b"k", b"b", b"PXAT", b"1", b"NX"],
                &[b"SET", b"k", b"b", b"XX", b"GET", b"KEEPTTL"],
                &[b"PEXPIREAT", b"k", at.as_bytes(), b"GT"],
                &[b"PEXPIREAT", b"k", at.as_bytes(), b"LT"],
                &[b"SET", b"k", b"c", b"KEEPTTL", b"EX", b"1"],
                &[b"SET", b"k", b"c", b"XX", b"PXAT", b"1", b"GET"],
                &[b"GET", b"k"],
            ],
            b"+OK\r\n$-1\r\n$1\r\na\r\n:0\r\n:0\r\n-ERR syntax error\r\n$1\r\nb\r\n$-1\r\n",
        );
    }
}

#[test]
fn exact_absolute_deadline_survives_reopen() {
    let directory = Directory::new();
    let ms = future_ms();
    let at = ms.to_string();
    for storage in [None, Some(directory.0.as_path())] {
        let server = Server::start(storage);
        expect(
            &mut server.connect(),
            &[&[b"SET", b"k", b"v", b"PXAT", at.as_bytes()]],
            b"+OK\r\n",
        );
        let server = if storage.is_some() {
            expect(&mut server.connect(), &[&[b"NZSYNC"]], b"+OK\r\n");
            drop(server);
            Server::start(storage)
        } else {
            server
        };
        let later = (ms + 1).to_string();
        expect(
            &mut server.connect(),
            &[
                &[b"PEXPIREAT", b"k", at.as_bytes(), b"GT"],
                &[b"PEXPIREAT", b"k", at.as_bytes(), b"LT"],
                &[b"PEXPIREAT", b"k", later.as_bytes(), b"GT"],
                &[b"PEXPIREAT", b"k", at.as_bytes(), b"LT"],
            ],
            b":0\r\n:0\r\n:1\r\n:1\r\n",
        );
    }
}

#[test]
fn large_binary_bulk_roundtrips_and_an_oversized_request_is_rejected() {
    let server = Server::start(None);
    let mut conn = server.connect();
    let value: Vec<_> = (0..=512 * 1024).map(|i| (i % 251) as u8).collect();
    expect(&mut conn, &[&[b"SET", b"key", &value]], b"+OK\r\n");
    expect(
        &mut conn,
        &[&[b"GET", b"key"]],
        &[
            format!("${}\r\n", value.len()).as_bytes(),
            value.as_slice(),
            b"\r\n",
        ]
        .concat(),
    );
    // Test the aggregate request limit without sending the declared last payload.
    let half = limits::MAX_FRAME / 2;
    write!(conn, "*3\r\n$3\r\nSET\r\n${half}\r\n").unwrap();
    conn.write_all(&vec![b'k'; half]).unwrap();
    write!(conn, "\r\n${half}\r\n").unwrap();
    let mut error = String::new();
    BufReader::new(conn).read_line(&mut error).unwrap();
    assert!(error.contains("frame size exceeds limit"));
}

#[test]
fn rejected_oversized_return_preserves_native_bytes_and_expiration() {
    let directory = Directory::new();
    let clock = FixedClock::new();
    let target = UNIX_EPOCH + Duration::from_millis(future_ms());
    let expected = vec![0xa7; limits::MAX_BULK + 1];
    let open = || DurableStore::open_with_shards_and_clock(&directory.0, 64, clock).unwrap();
    open()
        .insert_until(
            b"large".to_vec(),
            expected.clone(),
            clock.to_instant(target).unwrap(),
        )
        .unwrap();
    {
        let server = Server::start(Some(&directory.0));
        let mut conn = server.connect();
        let requests: &[&[&[u8]]] = &[
            &[b"GETDEL", b"large"],
            &[b"GETSET", b"large", b"new"],
            &[b"SET", b"large", b"new", b"GET"],
            &[b"SET", b"large", b"new", b"GET", b"PXAT", b"1"],
            &[b"GETEX", b"large", b"PERSIST"],
            &[b"GETEX", b"large", b"PX", b"60000"],
            &[b"GETEX", b"large", b"PXAT", b"1"],
        ];
        for request in requests {
            expect(
                &mut conn,
                &[request, &[b"STRLEN", b"large"]],
                format!(
                    "-ERR value exceeds service limit\r\n:{}\r\n",
                    expected.len()
                )
                .as_bytes(),
            );
        }
    }
    open()
        .update(b"large", |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, &expected);
            assert_eq!(clock.to_wall(entry.expires_at.unwrap()), Some(target));
            (Change::Keep, ())
        })
        .unwrap();
}

#[test]
fn far_native_deadline_is_preserved_across_resp_and_reopen() {
    let directory = Directory::new();
    let clock = FixedClock::new();
    let origin = UNIX_EPOCH + Duration::from_millis(future_ms());
    let mut span = i64::MAX as u64;
    // FILETIME and the platform monotonic clock can reach their own limits
    // before the signed millisecond range of RESP.
    let target = loop {
        if let Some(wall) = origin.checked_add(Duration::from_millis(span))
            && clock.to_instant(wall).is_some()
        {
            break wall;
        }
        span /= 2;
        assert!(span > 0);
    };
    let open = || DurableStore::open_with_shards_and_clock(&directory.0, 64, clock).unwrap();
    open()
        .insert_until(
            b"far".to_vec(),
            b"v".to_vec(),
            clock.to_instant(target).unwrap(),
        )
        .unwrap();
    {
        let server = Server::start(Some(&directory.0));
        let mut conn = BufReader::new(server.connect());
        let before = target.duration_since(SystemTime::now()).unwrap();
        conn.get_mut()
            .write_all(&[frame(&[b"PTTL", b"far"]), frame(&[b"TTL", b"far"])].concat())
            .unwrap();
        let mut millis = String::new();
        let mut seconds = String::new();
        conn.read_line(&mut millis).unwrap();
        conn.read_line(&mut seconds).unwrap();
        let after = target.duration_since(SystemTime::now()).unwrap();
        if after.as_millis() > i64::MAX as u128 {
            assert_eq!(millis, "-ERR TTL exceeds protocol integer range\r\n");
        } else {
            let ttl_ms = millis
                .trim_end()
                .strip_prefix(':')
                .unwrap()
                .parse::<u128>()
                .unwrap();
            let range = after.as_millis().saturating_sub(1)..=before.as_millis() + 1;
            assert!(range.contains(&ttl_ms));
        }
        let seconds: i64 = seconds
            .trim_end()
            .strip_prefix(':')
            .unwrap()
            .parse()
            .unwrap();
        let range = after.as_secs().saturating_sub(1) as i64..=before.as_secs() as i64 + 1;
        assert!(range.contains(&seconds));
        expect(conn.get_mut(), &[&[b"GET", b"far"]], b"$1\r\nv\r\n");
    }
    open()
        .update(b"far", |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, b"v");
            assert_eq!(clock.to_wall(entry.expires_at.unwrap()), Some(target));
            (Change::Keep, ())
        })
        .unwrap();
}

#[test]
fn pipe_separators_are_silent_across_turns_and_do_not_mask_bad_frames() {
    let dir = Directory::new();
    for storage in [None, Some(dir.0.as_path())] {
        let server = Server::start(storage);
        let mut conn = server.connect();
        let binary = b"\0\r\n\xff";
        let mut request = frame(&[b"SET", b"k", binary]);
        request.extend(b"\r\n".repeat(129));
        request.extend(frame(&[b"GET", b"k"]));
        conn.write_all(&request).unwrap();
        let mut result = vec![0; 15];
        conn.read_exact(&mut result).unwrap();
        assert_eq!(result, b"+OK\r\n$4\r\n\0\r\n\xff\r\n");
        for bad in [b"\rX".as_slice(), b"*1\r\n\r\n", b"*1\r\n$1\r\nX!!"] {
            let mut peer = server.connect();
            peer.write_all(bad).unwrap();
            let mut output = Vec::new();
            peer.read_to_end(&mut output).unwrap();
            assert!(output.starts_with(b"-ERR Protocol error:"), "{output:?}");
        }
        expect(&mut conn, &[&[b"PING"]], b"+PONG\r\n");
    }
}

#[test]
fn concurrent_deadline_commands_claim_each_transition_once() {
    claim_each_transition_once(Server::start(None));
    let directory = Directory::new();
    claim_each_transition_once(Server::start(Some(&directory.0)));
}

fn claim_each_transition_once(server: Server) {
    let mut setup = server.connect();
    let mut clients: Vec<_> = (0..4).map(|_| server.connect()).collect();
    for client in &mut clients {
        expect(client, &[&[b"PING"]], b"+PONG\r\n");
    }
    let start = std::sync::Barrier::new(clients.len());
    for round in 0..32 {
        let key = format!("claim-{round}").into_bytes();
        expect(&mut setup, &[&[b"SET", &key, b"v"]], b"+OK\r\n");
        for command in [
            frame(&[b"PEXPIRE", &key, b"60000", b"NX"]),
            frame(&[b"PERSIST", &key]),
        ] {
            let replies = std::thread::scope(|scope| {
                let jobs: Vec<_> = clients
                    .iter_mut()
                    .map(|client| {
                        let (start, command) = (&start, &command);
                        scope.spawn(move || {
                            start.wait();
                            client.write_all(command).unwrap();
                            let mut reply = [0u8; 4];
                            client.read_exact(&mut reply).unwrap();
                            reply
                        })
                    })
                    .collect();
                jobs.into_iter()
                    .map(|job| job.join().unwrap())
                    .collect::<Vec<_>>()
            });
            assert_eq!(replies.iter().filter(|r| *r == b":1\r\n").count(), 1);
            assert_eq!(
                replies.iter().filter(|r| *r == b":0\r\n").count(),
                clients.len() - 1
            );
        }
        expect(&mut setup, &[&[b"PTTL", &key]], b":-1\r\n");
    }
}

#[test]
fn selection_is_local_and_cannot_alias_even_through_binary_keys_and_recovery() {
    let dir = Directory::new();
    let id = b"18446744073709551615";
    let fake = [b"\xff".as_slice(), &u64::MAX.to_be_bytes(), b"x"].concat();
    let server = Server::with_databases(Some(&dir.0), None, Some("unlimited"));
    let mut selected = server.connect();
    let mut default = server.connect();
    expect(
        &mut selected,
        &[
            &[b"SELECT", id],
            &[b"MSET", b"x", b"high", b"", b"empty"],
            &[b"EXPIRE", b"", b"600"],
            &[b"SELECT", b"0"],
            &[b"MGET", b"x", &fake],
        ],
        b"+OK\r\n+OK\r\n:1\r\n+OK\r\n*2\r\n$-1\r\n$-1\r\n",
    );
    expect(
        &mut default,
        &[&[b"SET", &fake, b"\xffh"], &[b"SET", b"x", b"zero"]],
        b"+OK\r\n+OK\r\n",
    );
    expect(
        &mut selected,
        &[
            &[b"SELECT", id],
            &[b"GET", b"x"],
            &[b"DEL", &fake],
            &[b"PERSIST", b""],
        ],
        b"+OK\r\n$4\r\nhigh\r\n:0\r\n:1\r\n",
    );
    expect(&mut selected, &[&[b"NZSYNC"]], b"+OK\r\n");
    drop((selected, default, server));
    let server = Server::with_databases(Some(&dir.0), None, Some("unlimited"));
    expect(
        &mut server.connect(),
        &[
            &[b"MGET", b"x", &fake],
            &[b"SELECT", id],
            &[b"MGET", b"x", b""],
            &[b"TTL", b""],
        ],
        b"*2\r\n$4\r\nzero\r\n$2\r\n\xffh\r\n+OK\r\n*2\r\n$4\r\nhigh\r\n$5\r\nempty\r\n:-1\r\n",
    );
}

#[test]
fn string_returning_mutations_reject_collections_without_changing_type_or_ttl() {
    let directory = Directory::new();
    for path in [None, Some(directory.0.as_path())] {
        let server = Server::start(path);
        let mut client = server.connect();
        expect(
            &mut client,
            &[&[b"SELECT", b"9"], &[b"HSET", b"k", b"f", b"v"]],
            b"+OK\r\n:1\r\n",
        );
        let requests: &[&[&[u8]]] = &[
            &[b"GET", b"k"],
            &[b"GETEX", b"k", b"PXAT", b"1"],
            &[b"GETDEL", b"k"],
            &[b"GETSET", b"k", b"oops"],
            &[b"SET", b"k", b"oops", b"GET"],
            &[b"STRLEN", b"k"],
            &[b"INCR", b"k"],
            &[b"APPEND", b"k", b"oops"],
            &[b"SETBIT", b"k", b"42", b"1"],
            &[b"LPOP", b"k"],
            &[b"SET", b"k", b"oops", b"GET", b"NX"],
        ];
        for cmd in requests {
            expect(&mut client,&[*cmd,&[b"TYPE",b"k"],&[b"TTL",b"k"],&[b"HGET",b"k",b"f"]],
                b"-WRONGTYPE Operation against a key holding the wrong kind of value\r\n+hash\r\n:-1\r\n$1\r\nv\r\n");
        }
        expect(
            &mut client,
            &[
                &[b"MGET", b"k", b"absent"],
                &[b"SET", b"k", b"\xffh", b"XX"],
                &[b"GETDEL", b"k"],
            ],
            b"*2\r\n$-1\r\n$-1\r\n+OK\r\n$2\r\n\xffh\r\n",
        );
    }
}

#[test]
fn half_closed_truncated_frame_cannot_execute_a_partial_command() {
    use std::net::Shutdown;
    let server = Server::start(None);
    let mut client = server.connect();
    let mut bytes = frame(&[b"SET", b"complete", b"ok"]);
    bytes.extend_from_slice(b"*3\r\n$3\r\nSET\r\n$7\r\npartial\r\n$3\r\nab");
    client.write_all(&bytes).unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    let mut replies = Vec::new();
    client.read_to_end(&mut replies).unwrap();
    assert_eq!(
        replies,
        b"+OK\r\n-ERR Protocol error: truncated request\r\n"
    );
    expect(
        &mut server.connect(),
        &[&[b"MGET", b"complete", b"partial"]],
        b"*2\r\n$2\r\nok\r\n$-1\r\n",
    );
}

#[test]
fn online_checkpoint_keeps_renames_and_concurrent_transactions_after_kill() {
    for mode in ["write", "sync"] {
        for wait_for_publish in [false, true] {
            let directory = Directory::new();
            let server = Server::start_mode(Some(&directory.0), Some(mode));
            let mut writer = server.connect();
            let mut control = server.connect();
            // Keep distinct rows live so capture overlaps an independent writer.
            let value = vec![b'x'; 512 * 1024];
            for i in 0..32 {
                expect(
                    &mut writer,
                    &[&[b"SET", format!("bulk{i}").as_bytes(), &value]],
                    b"+OK\r\n",
                );
            }
            expect(
                &mut writer,
                &[
                    &[b"RPUSH", b"old", b"x"],
                    &[b"RENAME", b"old", b"new"],
                    &[b"RPUSH", b"new", b"y"],
                    &[b"NZSYNC"],
                ],
                b":1\r\n+OK\r\n:2\r\n+OK\r\n",
            );
            control.write_all(&frame(&[b"NZCHECKPOINT"])).unwrap();
            expect(
                &mut writer,
                &[
                    &[b"MULTI"],
                    &[b"RPUSH", b"new", b"z"],
                    &[b"SET", b"receipt", b"yes"],
                    &[b"EXEC"],
                    &[b"NZSYNC"],
                ],
                b"+OK\r\n+QUEUED\r\n+QUEUED\r\n*2\r\n:3\r\n+OK\r\n+OK\r\n",
            );
            if wait_for_publish {
                let mut reply = [0; 5];
                control.read_exact(&mut reply).unwrap();
                assert_eq!(&reply, b"+OK\r\n");
            }
            drop(server); // SIGKILL on Unix, no graceful shutdown.
            let reopened = Server::start_mode(Some(&directory.0), Some(mode));
            expect(
                &mut reopened.connect(),
                &[
                    &[b"EXISTS", b"old"],
                    &[b"LRANGE", b"new", b"0", b"-1"],
                    &[b"GET", b"receipt"],
                ],
                b":0\r\n*3\r\n$1\r\nx\r\n$1\r\ny\r\n$1\r\nz\r\n$3\r\nyes\r\n",
            );
        }
    }
}

#[test]
fn numeric_databases_share_native_and_tcp_checkpoint_contents() {
    use nazo_state::Keyspace;
    let directory = Directory::new();
    {
        let store = DurableStore::open(&directory.0).unwrap();
        let high = Keyspace::select(&store, u64::MAX);
        let zero = Keyspace::select(&store, 0);
        high.hset(b"\xffh", b"", b"\0\xff").unwrap();
        assert!(high.expire(b"\xffh", 3600).unwrap());
        zero.mset(&[(b"\xffh", b"\xffh"), (b"n", b"13")]).unwrap();
        store.checkpoint().unwrap();
    }
    {
        let server = Server::with_databases(Some(&directory.0), None, Some("unlimited"));
        expect(
            &mut server.connect(),
            &[
                &[b"GET", b"\xffh"],
                &[b"SELECT", b"18446744073709551615"],
                &[b"HGET", b"\xffh", b""],
                &[b"PERSIST", b"\xffh"],
                &[b"HSET", b"\xffh", b"f", b"wire"],
                &[b"NZCHECKPOINT"],
            ],
            b"$2\r\n\xffh\r\n+OK\r\n$2\r\n\0\xff\r\n:1\r\n:1\r\n+OK\r\n",
        );
    }
    let store = DurableStore::open(&directory.0).unwrap();
    let high = Keyspace::select(&store, u64::MAX);
    let zero = Keyspace::select(&store, 0);
    assert_eq!(
        high.hget(b"\xffh", b"f").unwrap().as_deref(),
        Some(&b"wire"[..])
    );
    assert_eq!(high.ttl(b"\xffh").unwrap(), -1);
    assert_eq!(
        zero.mget(&[b"n", b"\xffh", b"n"]).unwrap(),
        [
            Some(b"13".to_vec()),
            Some(b"\xffh".to_vec()),
            Some(b"13".to_vec())
        ]
    );
}

#[test]
fn inline_commands_share_selected_db_and_never_recover_malformed_frames_as_writes() {
    let server = Server::start(None);
    let mut conn = server.connect();
    for chunk in [
        b"   \t\r\n\nSEL".as_slice(),
        b"ECT 2\nSET 'my key' \"a\\x",
        b"00\\xff\"\r",
        b"\n",
    ] {
        conn.write_all(chunk).unwrap();
    }
    expect(
        &mut conn,
        &[&[b"GET", b"my key"]],
        b"+OK\r\n+OK\r\n$3\r\na\0\xff\r\n",
    );
    conn.write_all(b"ECHO 'd\\'e'\nECHO \"\"\n").unwrap();
    expect(
        &mut conn,
        &[&[b"PING"]],
        b"$3\r\nd'e\r\n$0\r\n\r\n+PONG\r\n",
    );
    for bad in [
        b"*1\r\nSET protected wrong\r\n".as_slice(),
        b"SET protected \"unterminated\r\n",
        b"SET protected v\0alue\r\n",
    ] {
        let mut peer = server.connect();
        peer.write_all(bad).unwrap();
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert!(response.starts_with(b"-ERR Protocol error:"));
        expect(
            &mut server.connect(),
            &[&[b"GET", b"protected"]],
            b"$-1\r\n",
        );
    }
}

#[test]
fn stream_ranges_reverse_borrowed_entries_and_preserve_null_shape() {
    let server = Server::start(None);
    let mut client = server.connect();
    expect(
        &mut client,
        &[
            &[b"XADD", b"s", b"1-0", b"f", b"a"],
            &[b"XADD", b"s", b"1-1", b"f", b"b"],
            &[b"XADD", b"s", b"2-0", b"f", b"c"],
            &[b"XREVRANGE", b"s", b"1", b"(1-0"],
            &[b"XREVRANGE", b"s", b"+", b"-", b"COUNT", b"0"],
            &[b"XRANGE", b"missing", b"-", b"+", b"COUNT", b"0"],
            &[b"MULTI"],
            &[b"XREVRANGE", b"s", b"+", b"-", b"COUNT", b"1"],
            &[b"EXEC"],
        ],
        concat!(
            "$3\r\n1-0\r\n$3\r\n1-1\r\n$3\r\n2-0\r\n",
            "*1\r\n*2\r\n$3\r\n1-1\r\n*2\r\n$1\r\nf\r\n$1\r\nb\r\n",
            "*-1\r\n*0\r\n+OK\r\n+QUEUED\r\n",
            "*1\r\n*1\r\n*2\r\n$3\r\n2-0\r\n*2\r\n$1\r\nf\r\n$1\r\nc\r\n",
        )
        .as_bytes(),
    );
}

#[test]
fn consecutive_idle_wakeups_survive_resubscription_across_modes() {
    for mode in [None, Some("everysec"), Some("everysec-ack"), Some("always")] {
        let dir = mode.map(|_| Directory::new());
        let server = Server::start_mode(dir.as_ref().map(|d| d.0.as_path()), mode);
        let mut publisher = server.connect();
        for _ in 0..2 {
            let mut sub = server.connect();
            expect(
                &mut sub,
                &[&[b"SUBSCRIBE", b"ch"]],
                b"*3\r\n$9\r\nsubscribe\r\n$2\r\nch\r\n:1\r\n",
            );
            for msg in ["first", "again", "third"] {
                // The subscriber sends no more requests. Only the wake pipe can
                // deliver another message after the previous burst was drained.
                std::thread::sleep(Duration::from_millis(15));
                expect(
                    &mut publisher,
                    &[&[b"PUBLISH", b"ch", msg.as_bytes()]],
                    b":1\r\n",
                );
                let reply = format!("*3\r\n$7\r\nmessage\r\n$2\r\nch\r\n$5\r\n{msg}\r\n");
                let mut actual = vec![0; reply.len()];
                sub.read_exact(&mut actual).unwrap();
                assert_eq!(actual, reply.as_bytes(), "{mode:?}");
            }
            drop(sub);
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let detached = b"*2\r\n$2\r\nch\r\n:0\r\n";
            let mut reply = vec![0; detached.len()];
            loop {
                publisher
                    .write_all(&frame(&[b"PUBSUB", b"NUMSUB", b"ch"]))
                    .unwrap();
                publisher.read_exact(&mut reply).unwrap();
                if reply == detached {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "subscriber did not detach"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}
