use super::*;
use std::{sync::mpsc, time::Duration};

fn check(
    runtime: &EmbeddedCommands<'_>,
    version: RespVersion,
    mode: &str,
    progress: &mpsc::Sender<Option<String>>,
) {
    let context = format!("{mode}/{version:?}");
    progress.send(Some(format!("{context} connect"))).unwrap();
    let mut c = runtime.connect(version);
    let mut ordinal = 0;
    let mut ask = |args: &[&[u8]], expected: &[u8]| {
        ordinal += 1;
        let command = args
            .iter()
            .take(2)
            .map(|arg| String::from_utf8_lossy(arg))
            .collect::<Vec<_>>()
            .join(" ");
        progress
            .send(Some(format!("{context} command {ordinal}: {command}")))
            .unwrap();
        let actual = c.command(args).unwrap();
        assert_eq!(actual, expected, "{args:?}");
    };
    ask(
        &[
            b"CONFIG",
            b"SET",
            b"maxmemory-policy",
            b"allkeys-lfu",
            b"lfu-log-factor",
            b"0",
            b"lfu-decay-time",
            b"0",
        ],
        b"+OK\r\n",
    );
    ask(&[b"SET", b"frequency", b"1"], b"+OK\r\n");
    ask(&[b"OBJECT", b"FREQ", b"frequency"], b":5\r\n");
    #[cfg(feature = "lua")]
    ask(&[b"EVAL", b"redis.call('GET','frequency');redis.call('GET','frequency');return redis.call('OBJECT','FREQ','frequency')",b"0"],b":7\r\n");
    #[cfg(not(feature = "lua"))]
    {
        // These ordinary calls establish the same state for the shared EXEC
        // assertions. The no-Lua build does not claim to execute a script.
        ask(&[b"GET", b"frequency"], b"$1\r\n1\r\n");
        ask(&[b"GET", b"frequency"], b"$1\r\n1\r\n");
    }
    ask(&[b"OBJECT", b"FREQ", b"frequency"], b":7\r\n");
    ask(&[b"MULTI"], b"+OK\r\n");
    for args in [
        &[b"GET".as_slice(), b"frequency"][..],
        &[b"GET", b"frequency"],
        &[b"OBJECT", b"FREQ", b"frequency"],
    ] {
        ask(args, b"+QUEUED\r\n");
    }
    ask(&[b"EXEC"], b"*3\r\n$1\r\n1\r\n$1\r\n1\r\n:9\r\n");
    ask(&[b"OBJECT", b"FREQ", b"frequency"], b":9\r\n");
    #[cfg(feature = "lua")]
    for (script, frequency) in [
        (b"redis.call('SET','fresh','1');redis.call('GET','fresh');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')".as_slice(), b":7\r\n".as_slice()),
        (b"redis.call('DEL','fresh');redis.call('SET','fresh','2');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')", b":6\r\n"),
        (b"redis.call('SET','fresh','3');return redis.call('OBJECT','FREQ','fresh')", b":7\r\n"),
        (b"redis.call('SET','fresh','4');redis.call('SET','fresh','5');return redis.call('OBJECT','FREQ','fresh')", b":9\r\n"),
    ] {
        ask(&[b"EVAL",script,b"0"],frequency);
        ask(&[b"OBJECT",b"FREQ",b"fresh"],frequency);
    }
    #[cfg(not(feature = "lua"))]
    {
        ask(&[b"SET", b"fresh", b"1"], b"+OK\r\n");
        ask(&[b"GET", b"fresh"], b"$1\r\n1\r\n");
        ask(&[b"GET", b"fresh"], b"$1\r\n1\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":7\r\n");
        ask(&[b"DEL", b"fresh"], b":1\r\n");
        ask(&[b"SET", b"fresh", b"2"], b"+OK\r\n");
        ask(&[b"GET", b"fresh"], b"$1\r\n2\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":6\r\n");
        ask(&[b"SET", b"fresh", b"3"], b"+OK\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":7\r\n");
        ask(&[b"SET", b"fresh", b"4"], b"+OK\r\n");
        ask(&[b"SET", b"fresh", b"5"], b"+OK\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":9\r\n");
    }
    #[cfg(feature = "lua")]
    for (script,frequency) in [
        (b"redis.call('TTL','fresh');redis.call('PTTL','fresh');redis.call('EXISTS','fresh');redis.call('TYPE','fresh');return redis.call('OBJECT','FREQ','fresh')".as_slice(),b":9\r\n".as_slice()),
        (b"redis.call('MSET','fresh','6');redis.call('MSET','fresh','7');return redis.call('OBJECT','FREQ','fresh')",b":11\r\n"),
        (b"redis.call('PEXPIRE','fresh',100000);return redis.call('OBJECT','FREQ','fresh')",b":12\r\n"),
        (b"redis.call('GETEX','fresh','PERSIST');return redis.call('OBJECT','FREQ','fresh')",b":13\r\n"),
    ] {
        ask(&[b"EVAL",script,b"0"],frequency);ask(&[b"OBJECT",b"FREQ",b"fresh"],frequency);
    }
    #[cfg(not(feature = "lua"))]
    {
        ask(&[b"TTL", b"fresh"], b":-1\r\n");
        ask(&[b"PTTL", b"fresh"], b":-1\r\n");
        ask(&[b"EXISTS", b"fresh"], b":1\r\n");
        ask(&[b"TYPE", b"fresh"], b"+string\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":9\r\n");
        ask(&[b"MSET", b"fresh", b"6"], b"+OK\r\n");
        ask(&[b"MSET", b"fresh", b"7"], b"+OK\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":11\r\n");
        ask(&[b"PEXPIRE", b"fresh", b"100000"], b":1\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":12\r\n");
        ask(&[b"GETEX", b"fresh", b"PERSIST"], b"$1\r\n7\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":13\r\n");
    }
    ask(&[b"CLIENT", b"NO-TOUCH", b"ON"], b"+OK\r\n");
    #[cfg(feature = "lua")]
    ask(&[b"EVAL", b"redis.call('GET','fresh');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')",b"0"],b":13\r\n");
    #[cfg(not(feature = "lua"))]
    {
        ask(&[b"GET", b"fresh"], b"$1\r\n7\r\n");
        ask(&[b"GET", b"fresh"], b"$1\r\n7\r\n");
        ask(&[b"OBJECT", b"FREQ", b"fresh"], b":13\r\n");
    }
    ask(&[b"CLIENT", b"NO-TOUCH", b"OFF"], b"+OK\r\n");
    #[cfg(feature = "lua")]
    ask(
        &[b"EVAL", b"return redis.call('MEMORY','PURGE')", b"0"],
        b"+OK\r\n",
    );
    #[cfg(not(feature = "lua"))]
    ask(&[b"MEMORY", b"PURGE"], b"+OK\r\n");
    ask(&[b"MULTI"], b"+OK\r\n");
    ask(&[b"MEMORY", b"PURGE"], b"+QUEUED\r\n");
    ask(&[b"OBJECT", b"FREQ", b"fresh"], b"+QUEUED\r\n");
    ask(&[b"EXEC"], b"*2\r\n+OK\r\n:13\r\n");
}

#[test]
fn logical_access_and_reclamation_are_safe_inside_scripts_and_exec() {
    let (send, receive) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            check(&EmbeddedCommands::memory(&store), version, "memory", &send);
            let root = std::env::temp_dir()
                .join(format!("nazo-access-{}-{version:?}", std::process::id()));
            send.send(Some(format!("write/{version:?} directory setup")))
                .unwrap();
            let _ = std::fs::remove_dir_all(&root);
            let write = WriteStore::open(root.join("write")).unwrap();
            check(&EmbeddedCommands::write(&write), version, "write", &send);
            send.send(Some(format!("sync/{version:?} open"))).unwrap();
            let sync = DurableStore::open(root.join("sync")).unwrap();
            check(&EmbeddedCommands::sync(&sync), version, "sync", &send);
            send.send(Some(format!("durable/{version:?} cleanup")))
                .unwrap();
            drop((write, sync));
            std::fs::remove_dir_all(root).unwrap();
        }
        send.send(None).unwrap();
    });
    // Each command must make progress within five seconds. A single budget
    // for all six cases would conflate a stuck guard with cumulative fsync and
    // directory work, especially on Windows CI.
    let mut step = "worker startup".to_owned();
    let completed = loop {
        match receive.recv_timeout(Duration::from_secs(5)) {
            Ok(Some(next)) => step = next,
            Ok(None) => break true,
            Err(mpsc::RecvTimeoutError::Disconnected) => break false,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!(
                    "script/EXEC access or deferred MEMORY PURGE made no progress for 5s at {step}"
                );
            }
        }
    };
    worker.join().unwrap();
    assert!(completed, "worker exited before completing {step}");
}

#[test]
fn memory_expiration_and_ttl_reads_preserve_frequency() {
    let mut observed = Vec::new();
    let mut expected = Vec::new();
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for method in ["expiration", "ttl"] {
            for expiring in [false, true] {
                let store = ByteStore::new(4);
                let runtime = EmbeddedCommands::memory(&store);
                let mut connection = runtime.connect(version);
                assert_eq!(
                    connection
                        .command(&[
                            b"CONFIG",
                            b"SET",
                            b"maxmemory-policy",
                            b"allkeys-lfu",
                            b"lfu-log-factor",
                            b"0",
                            b"lfu-decay-time",
                            b"0",
                        ])
                        .unwrap(),
                    b"+OK\r\n"
                );
                let args: &[&[u8]] = if expiring {
                    &[b"SET", b"key", b"v", b"PX", b"60000"]
                } else {
                    &[b"SET", b"key", b"v"]
                };
                assert_eq!(connection.command(args).unwrap(), b"+OK\r\n");
                assert_eq!(
                    connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap(),
                    b":5\r\n"
                );
                if method == "expiration" {
                    let expiry = Engine::expiration(&store, b"key").unwrap().unwrap();
                    assert_eq!(expiry.is_some(), expiring);
                    if let Some(expiry) = expiry {
                        assert!(expiry > std::time::Instant::now());
                    }
                    assert_eq!(Engine::expiration(&store, b"absent").unwrap(), None);
                } else {
                    let ttl = Engine::ttl(&store, b"key").unwrap().unwrap();
                    assert_eq!(ttl.is_some(), expiring);
                    if let Some(ttl) = ttl {
                        assert!(!ttl.is_zero() && ttl <= Duration::from_secs(60));
                    }
                    assert_eq!(Engine::ttl(&store, b"absent").unwrap(), None);
                }
                let metadata_frequency = connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap();
                assert_eq!(
                    connection.command(&[b"GET", b"key"]).unwrap(),
                    b"$1\r\nv\r\n"
                );
                let following_get_frequency =
                    connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap();
                // Retain every method/protocol/key-kind observation before the
                // final assertion, including a normal read after the scope.
                let case = format!("{version:?}/{method}/{expiring}");
                observed.push((case.clone(), metadata_frequency, following_get_frequency));
                expected.push((case, b":5\r\n".to_vec(), b":6\r\n".to_vec()));
            }
        }
    }
    assert_eq!(
        observed, expected,
        "expiry inspection changed LFU access metadata"
    );
}

fn check_ordinary_expiration_reads(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut connection = runtime.connect(version);
    assert_eq!(
        connection
            .command(&[
                b"CONFIG",
                b"SET",
                b"maxmemory-policy",
                b"allkeys-lfu",
                b"lfu-log-factor",
                b"0",
                b"lfu-decay-time",
                b"0",
            ])
            .unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        connection.command(&[b"SET", b"key", b"v"]).unwrap(),
        b"+OK\r\n"
    );
    let mut frequency = 5;
    for name in [b"TTL".as_slice(), b"PTTL", b"EXPIRETIME", b"PEXPIRETIME"] {
        assert_eq!(connection.command(&[name, b"key"]).unwrap(), b":-1\r\n");
        assert_eq!(connection.command(&[name, b"absent"]).unwrap(), b":-2\r\n");
        assert_eq!(
            connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap(),
            format!(":{frequency}\r\n").as_bytes(),
            "ordinary expiration metadata command {:?} changed LFU",
            String::from_utf8_lossy(name)
        );
        assert_eq!(
            connection.command(&[b"GET", b"key"]).unwrap(),
            b"$1\r\nv\r\n"
        );
        frequency += 1;
        assert_eq!(
            connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap(),
            format!(":{frequency}\r\n").as_bytes(),
            "expiration metadata scope suppressed the following ordinary GET"
        );
    }
    assert_eq!(connection.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for name in [
        b"TTL".as_slice(),
        b"PTTL",
        b"EXPIRETIME",
        b"PEXPIRETIME",
        b"GET",
    ] {
        assert_eq!(connection.command(&[name, b"key"]).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        connection.command(&[b"EXEC"]).unwrap(),
        b"*5\r\n:-1\r\n:-1\r\n:-1\r\n:-1\r\n$1\r\nv\r\n"
    );
    assert_eq!(
        connection.command(&[b"OBJECT", b"FREQ", b"key"]).unwrap(),
        b":10\r\n"
    );
}

#[test]
fn ordinary_expiration_reads_preserve_frequency_in_memory_write_and_sync() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check_ordinary_expiration_reads(&EmbeddedCommands::memory(&memory), version);
        let root = std::env::temp_dir().join(format!(
            "nazo-expiration-access-{}-{version:?}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let write = WriteStore::open(root.join("write")).unwrap();
        check_ordinary_expiration_reads(&EmbeddedCommands::write(&write), version);
        let sync = DurableStore::open(root.join("sync")).unwrap();
        check_ordinary_expiration_reads(&EmbeddedCommands::sync(&sync), version);
        drop((write, sync));
        std::fs::remove_dir_all(root).unwrap();
    }
}
