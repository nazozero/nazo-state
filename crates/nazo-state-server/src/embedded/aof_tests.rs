use super::*;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-embedded-aof-{}",
            crate::replication::primary::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn ask(client: &mut EmbeddedConnection<'_, '_>, command: &[&[u8]], expected: &[u8]) {
    assert_eq!(client.command(command).unwrap(), expected, "{command:?}");
}
fn enable<'a, 'b>(
    runtime: &'a EmbeddedCommands<'b>,
    directory: &Path,
    version: RespVersion,
) -> EmbeddedConnection<'a, 'b> {
    let mut client = runtime.connect(version);
    ask(&mut client, &[b"SET", b"counter", b"0"], b"+OK\r\n");
    ask(
        &mut client,
        &[
            b"CONFIG",
            b"SET",
            b"dir",
            directory.as_os_str().as_encoded_bytes(),
            b"appendonly",
            b"yes",
            b"appendfsync",
            b"always",
        ],
        b"+OK\r\n",
    );
    client
}
fn increments(directory: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in std::fs::read_dir(directory.join("appendonlydir")).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with(".incr.aof")
        {
            bytes.extend(std::fs::read(path).unwrap());
        }
    }
    bytes
}

#[test]
fn embedded_aof_records_commands_and_owns_its_fsync_position() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let directory = Directory::new();
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut owner = enable(&runtime, &directory.0, version);
        ask(&mut owner, &[b"INCR", b"counter"], b":1\r\n");
        ask(
            &mut owner,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:1\r\n:0\r\n",
        );
        assert!(!increments(&directory.0).is_empty());
        ask(
            &mut owner,
            &[b"CONFIG", b"SET", b"appendfsync", b"no"],
            b"+OK\r\n",
        );
        ask(&mut owner, &[b"INCR", b"counter"], b":2\r\n");
        let mut fresh = runtime.connect(version);
        ask(
            &mut fresh,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:1\r\n:0\r\n",
        );
        ask(
            &mut owner,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:0\r\n:0\r\n",
        );
        ask(&mut owner, &[b"MULTI"], b"+OK\r\n");
        ask(&mut owner, &[b"INCR", b"counter"], b"+QUEUED\r\n");
        ask(&mut owner, &[b"WAITAOF", b"1", b"0", b"1"], b"+QUEUED\r\n");
        ask(&mut owner, &[b"EXEC"], b"*2\r\n:3\r\n*2\r\n:0\r\n:0\r\n");
        ask(
            &mut owner,
            &[b"CONFIG", b"SET", b"appendfsync", b"always"],
            b"+OK\r\n",
        );
        ask(
            &mut owner,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:1\r\n:0\r\n",
        );
        ask(
            &mut owner,
            &[
                b"EVAL",
                b"redis.call('INCR',KEYS[1]);return redis.call('GET',KEYS[1])",
                b"1",
                b"counter",
            ],
            b"$1\r\n4\r\n",
        );
        ask(
            &mut owner,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:1\r\n:0\r\n",
        );
        ask(&mut owner, &[b"GET", b"counter"], b"$1\r\n4\r\n");
    }
}

#[test]
fn embedded_aof_failure_after_native_commit_cannot_return_success() {
    let directory = Directory::new();
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut owner = enable(&runtime, &directory.0, RespVersion::Resp2);
    let armed = Arc::new(AtomicBool::new(true));
    let persistence = runtime.waiters.persistence.clone();
    let callback_armed = armed.clone();
    let observer: Arc<nazo_state::KeyObserver> = Arc::new(move |key, kind| {
        if key == b"counter"
            && matches!(kind, nazo_state::KeyPublication::Write)
            && callback_armed.swap(false, Ordering::AcqRel)
        {
            persistence.poison(&io::Error::other("injected post-commit AOF failure"));
        }
    });
    Engine::observe_keys(&store, &observer).unwrap();
    let error = owner.command(&[b"INCR", b"counter"]).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("injected post-commit AOF failure")
    );
    assert!(!armed.load(Ordering::Acquire));
    ask(&mut owner, &[b"GET", b"counter"], b"$1\r\n1\r\n");
    assert!(increments(&directory.0).is_empty());
    assert!(owner.command(&[b"INCR", b"counter"]).is_err());
}

#[test]
fn embedded_aof_blocking_pop_releases_history_before_waiting() {
    let (complete, completed) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let directory = Directory::new();
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        let mut writer = enable(&runtime, &directory.0, RespVersion::Resp2);
        let (started, started_rx) = mpsc::sync_channel(1);
        let (done, done_rx) = mpsc::sync_channel(1);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut reader = runtime.connect(RespVersion::Resp2);
                started.send(reader.session.record.clone()).unwrap();
                let result = reader.command(&[b"BLPOP", b"list", b"2"]);
                done.send(result).unwrap();
            });
            let reader = started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let limit = Instant::now() + Duration::from_secs(2);
            while !reader.waiting.load(Ordering::Acquire) && Instant::now() < limit {
                std::thread::yield_now();
            }
            assert!(reader.waiting.load(Ordering::Acquire));
            ask(&mut writer, &[b"LPUSH", b"list", b"value"], b":1\r\n");
            assert_eq!(
                done_rx
                    .recv_timeout(Duration::from_secs(3))
                    .unwrap()
                    .unwrap(),
                b"*2\r\n$4\r\nlist\r\n$5\r\nvalue\r\n"
            );
        });
        ask(&mut writer, &[b"LLEN", b"list"], b":0\r\n");
        ask(
            &mut writer,
            &[b"WAITAOF", b"1", b"0", b"1"],
            b"*2\r\n:1\r\n:0\r\n",
        );
        complete.send(()).unwrap();
    });
    completed
        .recv_timeout(Duration::from_secs(6))
        .expect("blocking pop retained AOF history while waiting");
}
