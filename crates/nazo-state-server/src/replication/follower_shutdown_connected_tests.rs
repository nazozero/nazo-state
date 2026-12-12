//! Real FULLRESYNC and failed-save recovery cases sharing the lifecycle oracle.
use super::*;
use crate::engine::Engine;
use std::{fs, io::BufReader, path::PathBuf};

const REPLID: &str = "1111111111111111111111111111111111111111";
const INITIAL_OFFSET: i64 = 37;
const SNAPSHOT_KEY: &[u8] = b"f-shutdown-fullsync";

fn request(reader: &mut BufReader<TcpStream>) -> io::Result<Vec<Vec<u8>>> {
    let count = super::super::line(reader)?;
    let count: usize = count
        .strip_prefix('*')
        .ok_or_else(|| io::Error::other("expected RESP array"))?
        .parse()
        .map_err(io::Error::other)?;
    require(count <= 8, "unexpected upstream array length")?;
    let mut words = Vec::new();
    for _ in 0..count {
        let length = super::super::line(reader)?;
        let length: usize = length
            .strip_prefix('$')
            .ok_or_else(|| io::Error::other("expected RESP bulk"))?
            .parse()
            .map_err(io::Error::other)?;
        require(length <= 4096, "unexpected upstream word length")?;
        let mut word = vec![0; length];
        reader.read_exact(&mut word)?;
        let mut end = [0; 2];
        reader.read_exact(&mut end)?;
        require(end == *b"\r\n", "invalid upstream bulk terminator")?;
        words.push(word);
    }
    Ok(words)
}

fn ack(reader: &mut BufReader<TcpStream>) -> io::Result<i64> {
    let words = request(reader)?;
    require(
        words.len() == 3 && words[0] == b"REPLCONF" && words[1] == b"ACK",
        format!("expected replica ACK, got {words:?}"),
    )?;
    std::str::from_utf8(&words[2])
        .map_err(io::Error::other)?
        .parse()
        .map_err(io::Error::other)
}

fn bytes(words: &[&[u8]]) -> io::Result<Vec<u8>> {
    let mut bytes = format!("*{}\r\n", words.len()).into_bytes();
    for word in words {
        write!(bytes, "${}\r\n", word.len())?;
        bytes.extend_from_slice(word);
        bytes.extend_from_slice(b"\r\n");
    }
    Ok(bytes)
}

enum Action {
    Set {
        key: Vec<u8>,
        value: Vec<u8>,
        completed: mpsc::Sender<io::Result<i64>>,
    },
    Finish,
}

fn serve_connected(
    listener: TcpListener,
    snapshot: Vec<u8>,
    trace: Arc<Trace>,
    commands: mpsc::Receiver<Action>,
    ready: &mpsc::Sender<io::Result<()>>,
) -> io::Result<()> {
    let (stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(GUARD))?;
    stream.set_write_timeout(Some(GUARD))?;
    let mut reader = BufReader::new(stream);
    for expected in [b"PING".as_slice(), b"REPLCONF", b"REPLCONF"] {
        let words = request(&mut reader)?;
        require(
            words.first().is_some_and(|word| word == expected),
            "unexpected replica handshake command",
        )?;
        reader.get_mut().write_all(b"+OK\r\n")?;
    }
    require(
        request(&mut reader)? == [b"PSYNC".to_vec(), b"?".to_vec(), b"-1".to_vec()],
        "expected initial PSYNC",
    )?;
    write!(
        reader.get_mut(),
        "+FULLRESYNC {REPLID} {INITIAL_OFFSET}\r\n${}\r\n",
        snapshot.len()
    )?;
    reader.get_mut().write_all(&snapshot)?;
    require(
        ack(&mut reader)? == INITIAL_OFFSET,
        "initial FULLRESYNC ACK offset mismatch",
    )?;
    trace.record("fullsync_ack_connected", |_| {});
    let _ = ready.send(Ok(()));
    let mut offset = INITIAL_OFFSET;
    while let Ok(action) = commands.recv() {
        match action {
            Action::Finish => break,
            Action::Set {
                key,
                value,
                completed,
            } => {
                let applied = (|| -> io::Result<i64> {
                    let mut batch = bytes(&[b"SET", &key, &value])?;
                    batch.extend(bytes(&[b"REPLCONF", b"GETACK", b"*"])?);
                    let target = offset
                        .checked_add(i64::try_from(batch.len()).map_err(io::Error::other)?)
                        .ok_or_else(|| io::Error::other("test offset overflow"))?;
                    reader.get_mut().write_all(&batch)?;
                    let deadline = Instant::now() + GUARD;
                    loop {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        require(!remaining.is_zero(), "replicated write ACK guard expired")?;
                        reader.get_mut().set_read_timeout(Some(remaining))?;
                        let applied = ack(&mut reader)?;
                        require(
                            applied <= target,
                            "ACK advanced beyond the exact owned stream",
                        )?;
                        if applied == target {
                            break;
                        }
                    }
                    offset = target;
                    trace.record(format!("fullsync_followup_ack:{target}"), |_| {});
                    Ok(target)
                })();
                let failure = applied.as_ref().err().map(ToString::to_string);
                let _ = completed.send(applied);
                if let Some(error) = failure {
                    return Err(io::Error::other(error));
                }
            }
        }
    }
    Ok(())
}

struct ConnectedUpstream {
    address: SocketAddr,
    actions: mpsc::Sender<Action>,
    ready: mpsc::Receiver<io::Result<()>>,
    finished: mpsc::Receiver<io::Result<()>>,
    thread: Option<JoinHandle<()>>,
    ready_received: bool,
}

impl ConnectedUpstream {
    fn start(trace: Arc<Trace>) -> io::Result<Self> {
        let source = Memory::new(4);
        Engine::put(
            &source,
            SNAPSHOT_KEY,
            &nazo_state::native::encode_string(b"initial"),
            None,
        )?;
        let snapshot = Engine::command_scope(&source, |read| {
            Ok((Vec::new(), crate::rdb::snapshot(read)?))
        })?;
        drop(source);
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let (actions, commands) = mpsc::channel();
        let (send_ready, ready) = mpsc::channel();
        let (send_finished, finished) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("f-shutdown-fullsync-upstream".into())
            .spawn(move || {
                let outcome = serve_connected(listener, snapshot, trace, commands, &send_ready);
                if let Err(error) = &outcome {
                    let _ = send_ready.send(Err(io::Error::other(error.to_string())));
                }
                let _ = send_finished.send(outcome);
            })?;
        Ok(Self {
            address,
            actions,
            ready,
            finished,
            thread: Some(thread),
            ready_received: false,
        })
    }

    fn wait_ready(&mut self) -> io::Result<()> {
        self.ready.recv_timeout(GUARD).map_err(io::Error::other)??;
        self.ready_received = true;
        Ok(())
    }

    fn set_and_ack(&self, key: &[u8], value: &[u8]) -> io::Result<i64> {
        let (completed, result) = mpsc::channel();
        self.actions
            .send(Action::Set {
                key: key.to_vec(),
                value: value.to_vec(),
                completed,
            })
            .map_err(io::Error::other)?;
        result.recv_timeout(GUARD).map_err(io::Error::other)?
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.thread.is_none() {
            return Ok(());
        }
        let _ = self.actions.send(Action::Finish);
        if !self.ready_received {
            let _ = TcpStream::connect_timeout(&self.address, GUARD);
        }
        let outcome = self
            .finished
            .recv_timeout(GUARD)
            .map_err(io::Error::other)?;
        self.thread
            .take()
            .unwrap()
            .join()
            .map_err(|_| io::Error::other("FULLRESYNC upstream panicked"))?;
        outcome
    }
}

impl Drop for ConnectedUpstream {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn connect_replica(
    probe: &Probe,
    upstream: &mut ConnectedUpstream,
) -> io::Result<(TcpStream, u64)> {
    let mut client = connect(probe.address.unwrap())?;
    let port = upstream.address.port().to_string();
    command(&mut client, &[b"REPLICAOF", b"127.0.0.1", port.as_bytes()])?;
    reply(&mut client, b"+OK\r\n")?;
    upstream.wait_ready()?;
    let shared = probe.shared.as_ref().unwrap();
    let state = shared.follower.state.lock().unwrap();
    require(
        state.connected && state.client.is_some(),
        "FULLRESYNC did not register a connected receiver",
    )?;
    require(
        state.replid == REPLID
            && state.offset == INITIAL_OFFSET
            && state.upstream == Some(upstream.address),
        "FULLRESYNC role/resume metadata mismatch",
    )?;
    let epoch = state.epoch;
    drop(state);
    command(&mut client, &[b"GET", SNAPSHOT_KEY])?;
    reply(&mut client, b"$7\r\ninitial\r\n")?;
    Ok((client, epoch))
}

#[test]
fn shutdown_after_fullresync_revokes_receiver() {
    let mut probe = Probe::default();
    let mut upstream = ConnectedUpstream::start(probe.trace.clone())
        .expect("F_SHUTDOWN_CONNECTED_PEER_START_FAILED");
    let observed = (|| -> io::Result<Observation> {
        probe.start_runtime()?;
        let (client, epoch) = connect_replica(&probe, &mut upstream)?;
        probe.observe_shutdown(client, upstream.address, epoch, false)
    })();
    let cleanup = probe.cleanup_with_peer(|| upstream.finish());
    cleanup.expect("F_SHUTDOWN_CONNECTED_CLEANUP_FAILED");
    let observed = observed.expect("F_SHUTDOWN_CONNECTED_FIXTURE_FAILED");
    eprintln!(
        "F_SHUTDOWN_CONNECTED_OBSERVATION {}",
        serde_json::to_string(&observed).unwrap()
    );
    assert!(
        observed.receiver_released(),
        "F_SHUTDOWN_CONNECTED_RECEIVER_RETAINED: {observed:?}"
    );
}

#[cfg(feature = "lua")]
#[test]
fn terminal_cleanup_joins_activated_lua_and_connected_receiver() {
    let mut probe = Probe::default();
    let mut upstream =
        ConnectedUpstream::start(probe.trace.clone()).expect("F_LUA_RECEIVER_PEER_START_FAILED");
    let observed = (|| -> io::Result<Observation> {
        probe.start_runtime()?;
        // Activate Lua while this service is still primary. Replica read-only
        // admission remains unchanged when FULLRESYNC is established below.
        let mut client = connect(probe.address.unwrap())?;
        command(&mut client, &[b"EVAL", b"return 23", b"0"])?;
        reply(&mut client, b":23\r\n")?;
        drop(client);
        let (client, epoch) = connect_replica(&probe, &mut upstream)?;
        let trace = probe.trace.snapshot();
        for owner in [LUA, RECEIVER] {
            require(
                trace.owners.get(owner).is_some_and(|counts| {
                    counts.entered == 1
                        && counts.active == 1
                        && counts.thread_entered == 1
                        && counts.thread_exited == 0
                }),
                format!("Lua and FULLRESYNC receiver must both be live: {owner}"),
            )?;
        }
        probe
            .trace
            .record("lua_and_connected_receiver_live", |_| {});
        // This observation still precedes the outer terminal owner cleanup.
        probe.observe_shutdown(client, upstream.address, epoch, false)
    })();
    let cleanup = probe.cleanup_with_peer(|| upstream.finish());
    cleanup.expect("F_LUA_RECEIVER_CLEANUP_FAILED");
    let observed = observed.expect("F_LUA_RECEIVER_FIXTURE_FAILED");
    assert!(observed.receiver_released(), "{observed:?}");
    let trace = probe.trace.snapshot();
    assert!(trace.runtime_join_complete);
    assert_eq!(trace.lua_cleanup, Some("joined"));
    for owner in [LUA, RECEIVER] {
        let counts = &trace.owners[owner];
        assert_eq!((counts.entered, counts.exited, counts.active), (1, 1, 0));
        assert_eq!((counts.thread_entered, counts.thread_exited), (1, 1));
    }
    assert!(trace.source_dropped && probe.source.upgrade().is_none());
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> io::Result<Self> {
        let path =
            std::env::temp_dir().join(format!("nazo-f-shutdown-save-{}", crate::identity::new()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn failed_shutdown_save_keeps_connected_receiver_applying() {
    let directory = Directory::new().expect("F_SHUTDOWN_SAVE_DIRECTORY_FAILED");
    fs::create_dir(directory.0.join("occupied")).unwrap();
    let mut probe = Probe::default();
    let mut upstream =
        ConnectedUpstream::start(probe.trace.clone()).expect("F_SHUTDOWN_SAVE_PEER_START_FAILED");
    let recovered = (|| -> io::Result<serde_json::Value> {
        probe.start_runtime()?;
        let (mut client, epoch) = connect_replica(&probe, &mut upstream)?;
        let path = directory
            .0
            .to_str()
            .ok_or_else(|| io::Error::other("non-UTF8 owned test directory"))?;
        command(&mut client, &[b"CONFIG", b"SET", b"dir", path.as_bytes()])?;
        reply(&mut client, b"+OK\r\n")?;
        command(
            &mut client,
            &[b"CONFIG", b"SET", b"dbfilename", b"occupied"],
        )?;
        reply(&mut client, b"+OK\r\n")?;
        command(&mut client, &[b"SHUTDOWN", b"SAVE", b"NOW"])?;
        reply(
            &mut client,
            b"-ERR Errors trying to SHUTDOWN. Check logs.\r\n",
        )?;
        // Failure retires this attempt's Source view and restores admission.
        // The same shutdown owner remains available for a later attempt; its
        // real thread exit and join belong to terminal cleanup, not this ACK.
        probe
            .trace
            .wait("failed SAVE released its attempt view", |state| {
                state.owners.get(SHUTDOWN).is_some_and(|counts| {
                    counts.entered == 1 && counts.exited == 1 && counts.active == 0
                })
            })?;
        require(
            probe
                .trace
                .snapshot()
                .owners
                .get(SHUTDOWN)
                .is_some_and(|counts| counts.thread_entered == 1 && counts.thread_exited == 0),
            "failed SAVE stopped its reusable shutdown owner",
        )?;
        probe
            .trace
            .record("failed_save_attempt_returned_owner_live", |_| {});
        let shared = probe.shared.as_ref().unwrap();
        require(
            !shared.shutdown.stopped(),
            "failed SAVE incorrectly stopped the service",
        )?;
        require(
            directory.0.join("occupied").is_dir(),
            "owned directory collision disappeared",
        )?;
        require(
            shared.follower.active() && shared.follower.connected(),
            "failed SAVE revoked the connected replica",
        )?;
        require(
            shared.follower.state.lock().unwrap().epoch == epoch,
            "failed SAVE changed receiver generation",
        )?;
        let offset = upstream.set_and_ack(b"f-shutdown-after-failure", b"after-failure")?;
        command(&mut client, &[b"GET", b"f-shutdown-after-failure"])?;
        reply(&mut client, b"$13\r\nafter-failure\r\n")?;
        command(&mut client, &[b"PING"])?;
        reply(&mut client, b"+PONG\r\n")?;
        let state = shared.follower.state.lock().unwrap();
        require(
            state.epoch == epoch
                && state.connected
                && state.replid == REPLID
                && state.offset == offset,
            "failed-close recovery changed stream identity or applied offset",
        )?;
        drop(state);
        require(
            probe
                .trace
                .snapshot()
                .owners
                .get(RECEIVER)
                .is_some_and(|counts| {
                    counts.entered == 1 && counts.active == 1 && counts.thread_exited == 0
                }),
            "failed-close recovery replaced or stopped the receiver",
        )?;
        probe
            .trace
            .record("failed_save_recovery_applied_and_read", |_| {});
        Ok(serde_json::json!({
            "schema": "pr158-f-shutdown-save-recovery-v1",
            "epoch_before": epoch, "epoch_after": epoch,
            "offset_before": INITIAL_OFFSET, "offset_after": offset,
            "connected_after": true, "follower_active_after": true,
            "shutdown_stopped": false, "read_after": "after-failure",
            "wire_error": "ERR Errors trying to SHUTDOWN. Check logs.",
            "same_receiver_thread": true
        }))
    })();
    let cleanup = probe.cleanup_with_peer(|| upstream.finish());
    cleanup.expect("F_SHUTDOWN_SAVE_CLEANUP_FAILED");
    let recovered = recovered.expect("F_SHUTDOWN_SAVE_RECOVERY_FAILED");
    let trace = probe.trace.snapshot();
    assert!(trace.runtime_join_complete);
    let shutdown = &trace.owners[SHUTDOWN];
    assert_eq!(
        (shutdown.entered, shutdown.exited, shutdown.active),
        (2, 2, 0),
        "failed SAVE and terminal cleanup must each release their attempt view"
    );
    assert_eq!(
        (shutdown.thread_entered, shutdown.thread_exited),
        (1, 1),
        "both attempts must reuse one shutdown owner and actually join it at cleanup"
    );
    eprintln!("F_SHUTDOWN_SAVE_FAILURE_RECOVERED {recovered}");
}
