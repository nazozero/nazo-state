use nazo_state::{ByteStore, DurableStore, Keyspace, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{fs, path::PathBuf, sync::Barrier, time::Duration};

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
            "nazo-collection-recovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn snapshot(runtime: &EmbeddedCommands<'_>) -> Vec<Vec<u8>> {
    let mut client = runtime.connect(RespVersion::Resp2);
    let commands: &[&[&[u8]]] = &[
        &[b"SELECT", b"0"],
        &[b"ARINFO", b"array", b"FULL"],
        &[b"ARGETRANGE", b"array", b"0", b"7"],
        &[b"ARNEXT", b"array"],
        &[b"GET", b"counter"],
        &[b"PEXPIRETIME", b"counter"],
        &[b"LRANGE", b"sorted", b"0", b"-1"],
        &[b"GET", b"before"],
        &[b"SELECT", b"15"],
        &[b"GET", b"witness"],
    ];
    commands
        .iter()
        .map(|command| client.command(command).unwrap())
        .collect()
}

#[test]
fn sync_exec_flush_array_cursor_numeric_expiry_and_sort_recover_as_one_frame() {
    let directory = Directory::new();
    {
        let seed = WriteStore::open_with_shards(&directory.0, 4).unwrap();
        let runtime = EmbeddedCommands::write(&seed);
        let mut client = runtime.connect(RespVersion::Resp2);
        for command in [
            &[b"SET".as_slice(), b"before", b"old"][..],
            &[b"ARSET", b"array", b"0", b"old"],
            &[b"SET", b"counter", b"2"],
            &[b"SELECT", b"15"],
            &[b"SET", b"witness", b"10"],
        ] {
            let reply = client.command(command).unwrap();
            assert_ne!(reply.first(), Some(&b'-'));
        }
        seed.durability_barrier().unwrap();
    }
    let wal = directory.0.join("state.wal");
    let before = fs::read(&wal).unwrap();
    let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
    let runtime = EmbeddedCommands::sync(&store);
    let previous = snapshot(&runtime);
    let mut client = runtime.connect(RespVersion::Resp2);
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    let commands: &[&[&[u8]]] = &[
        &[b"FLUSHDB"],
        &[b"ARSET", b"array", b"0", b"a", b"b", b"c"],
        &[b"ARRING", b"array", b"2", b"x", b"y", b"z"],
        &[b"ARSEEK", b"array", b"1"],
        &[b"ARINSERT", b"array", b"q"],
        &[
            b"INCREX",
            b"counter",
            b"BYFLOAT",
            b"0.1",
            b"PXAT",
            b"4102444800000",
        ],
        &[b"RPUSH", b"list", b"3", b"1", b"2"],
        &[b"SORT", b"list", b"STORE", b"sorted"],
        &[b"SELECT", b"15"],
        &[b"INCREX", b"witness", b"BYINT", b"5"],
    ];
    for command in commands {
        assert_eq!(client.command(command).unwrap(), b"+QUEUED\r\n");
    }
    let reply = client.command(&[b"EXEC"]).unwrap();
    assert!(
        !reply.windows(5).any(|bytes| bytes == b"-ERR "),
        "{reply:?}"
    );
    assert_eq!(
        client.command(&[b"GET", b"witness"]).unwrap(),
        b"$2\r\n15\r\n"
    );
    let updated = snapshot(&runtime);
    assert_ne!(previous, updated);
    drop(client);
    drop(runtime);
    drop(store);
    let complete = fs::read(&wal).unwrap();
    assert!(complete.starts_with(&before));
    let cuts = Directory::new();
    fs::create_dir_all(&cuts.0).unwrap();
    for end in before.len()..=complete.len() {
        fs::write(cuts.0.join("state.wal"), &complete[..end]).unwrap();
        let recovered = WriteStore::open_with_shards(&cuts.0, 8).unwrap();
        let runtime = EmbeddedCommands::write(&recovered);
        let expected = if end == complete.len() {
            &updated
        } else {
            &previous
        };
        assert_eq!(&snapshot(&runtime), expected, "torn suffix at byte {end}");
    }
    let recovered = DurableStore::open_with_shards(&directory.0, 8).unwrap();
    assert_eq!(snapshot(&EmbeddedCommands::sync(&recovered)), updated);
}

#[test]
fn default_store_clock_preserves_absolute_expiry_across_processes() {
    const CHILD_DIRECTORY: &str = "NAZO_ABSOLUTE_EXPIRY_REOPEN_DIRECTORY";
    if let Some(path) = std::env::var_os(CHILD_DIRECTORY) {
        let store = WriteStore::open_with_shards(PathBuf::from(path), 8).unwrap();
        let runtime = EmbeddedCommands::write(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            client.command(&[b"PEXPIRETIME", b"counter"]).unwrap(),
            b":4102444800000\r\n"
        );
        return;
    }

    let directory = Directory::new();
    {
        let store = DurableStore::open_with_shards(&directory.0, 4).unwrap();
        let runtime = EmbeddedCommands::sync(&store);
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            client
                .command(&[b"SET", b"counter", b"value", b"PXAT", b"4102444800000"])
                .unwrap(),
            b"+OK\r\n"
        );
        assert_eq!(
            client.command(&[b"PEXPIRETIME", b"counter"]).unwrap(),
            b":4102444800000\r\n"
        );
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("default_store_clock_preserves_absolute_expiry_across_processes")
        .arg("--nocapture")
        .env(CHILD_DIRECTORY, &directory.0)
        .status()
        .unwrap();
    assert!(status.success(), "absolute expiry changed across processes");
}

#[test]
fn blocked_reads_observe_direct_native_writes_across_embedded_runtimes() {
    let store = ByteStore::new(4);
    let first = EmbeddedCommands::memory(&store);
    let second = EmbeddedCommands::memory(&store);
    let barrier = Barrier::new(3);
    let wait = |runtime: &EmbeddedCommands<'_>| {
        let mut client = runtime.connect(RespVersion::Resp2);
        barrier.wait();
        client.command(&[b"BZPOPMIN", b"ready", b"2"]).unwrap()
    };
    let mut replies = std::thread::scope(|scope| {
        let first = scope.spawn(|| wait(&first));
        let second = scope.spawn(|| wait(&second));
        barrier.wait();
        std::thread::sleep(Duration::from_millis(50));
        Keyspace::select(&store, 0)
            .zadd_multiple(b"ready", &[(1.0, b"one"), (2.0, b"two")])
            .unwrap();
        vec![first.join().unwrap(), second.join().unwrap()]
    });
    replies.sort();
    let mut expected = vec![
        b"*3\r\n$5\r\nready\r\n$3\r\none\r\n$1\r\n1\r\n".to_vec(),
        b"*3\r\n$5\r\nready\r\n$3\r\ntwo\r\n$1\r\n2\r\n".to_vec(),
    ];
    expected.sort();
    assert_eq!(replies, expected);
}
