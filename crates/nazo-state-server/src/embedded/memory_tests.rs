use super::*;
use std::{sync::mpsc, time::Duration};

fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut c = runtime.connect(version);
    let mut ask = |args: &[&[u8]], expected: &[u8]| {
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
    ask(&[b"EVAL", b"redis.call('GET','frequency');redis.call('GET','frequency');return redis.call('OBJECT','FREQ','frequency')",b"0"],b":7\r\n");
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
    for (script, frequency) in [
        (b"redis.call('SET','fresh','1');redis.call('GET','fresh');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')".as_slice(), b":7\r\n".as_slice()),
        (b"redis.call('DEL','fresh');redis.call('SET','fresh','2');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')", b":6\r\n"),
        (b"redis.call('SET','fresh','3');return redis.call('OBJECT','FREQ','fresh')", b":7\r\n"),
        (b"redis.call('SET','fresh','4');redis.call('SET','fresh','5');return redis.call('OBJECT','FREQ','fresh')", b":9\r\n"),
    ] {
        ask(&[b"EVAL",script,b"0"],frequency);
        ask(&[b"OBJECT",b"FREQ",b"fresh"],frequency);
    }
    for (script,frequency) in [
        (b"redis.call('TTL','fresh');redis.call('PTTL','fresh');redis.call('EXISTS','fresh');redis.call('TYPE','fresh');return redis.call('OBJECT','FREQ','fresh')".as_slice(),b":9\r\n".as_slice()),
        (b"redis.call('MSET','fresh','6');redis.call('MSET','fresh','7');return redis.call('OBJECT','FREQ','fresh')",b":11\r\n"),
        (b"redis.call('PEXPIRE','fresh',100000);return redis.call('OBJECT','FREQ','fresh')",b":12\r\n"),
        (b"redis.call('GETEX','fresh','PERSIST');return redis.call('OBJECT','FREQ','fresh')",b":13\r\n"),
    ] {
        ask(&[b"EVAL",script,b"0"],frequency);ask(&[b"OBJECT",b"FREQ",b"fresh"],frequency);
    }
    ask(&[b"CLIENT", b"NO-TOUCH", b"ON"], b"+OK\r\n");
    ask(&[b"EVAL", b"redis.call('GET','fresh');redis.call('GET','fresh');return redis.call('OBJECT','FREQ','fresh')",b"0"],b":13\r\n");
    ask(&[b"CLIENT", b"NO-TOUCH", b"OFF"], b"+OK\r\n");
    ask(
        &[b"EVAL", b"return redis.call('MEMORY','PURGE')", b"0"],
        b"+OK\r\n",
    );
    ask(&[b"MULTI"], b"+OK\r\n");
    ask(&[b"MEMORY", b"PURGE"], b"+QUEUED\r\n");
    ask(&[b"OBJECT", b"FREQ", b"fresh"], b"+QUEUED\r\n");
    ask(&[b"EXEC"], b"*2\r\n+OK\r\n:13\r\n");
}

#[test]
fn logical_access_and_reclamation_are_safe_inside_scripts_and_exec() {
    let (send, receive) = mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        for version in [RespVersion::Resp2, RespVersion::Resp3] {
            let store = ByteStore::new(4);
            check(&EmbeddedCommands::memory(&store), version);
            let root = std::env::temp_dir()
                .join(format!("nazo-access-{}-{version:?}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let write = WriteStore::open(root.join("write")).unwrap();
            check(&EmbeddedCommands::write(&write), version);
            let sync = DurableStore::open(root.join("sync")).unwrap();
            check(&EmbeddedCommands::sync(&sync), version);
            drop((write, sync));
            std::fs::remove_dir_all(root).unwrap();
        }
        send.send(()).unwrap();
    });
    receive
        .recv_timeout(Duration::from_secs(5))
        .expect("script/EXEC access or deferred MEMORY PURGE did not release its row guards");
    worker.join().unwrap();
}
