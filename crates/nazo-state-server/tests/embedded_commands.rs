use nazo_state::{ByteStore, DatabaseId};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};

#[test]
fn native_and_command_clients_use_the_same_bytes_and_script_libraries() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut session = runtime.connect(RespVersion::Resp3);
    let mut peer = runtime.connect(RespVersion::Resp2);
    let id = u64::MAX.to_string();
    assert_eq!(
        session.command(&[b"SELECT", id.as_bytes()]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        session
            .request(b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$3\r\nv\0x\r\n")
            .unwrap(),
        b"+OK\r\n"
    );
    DatabaseId(u64::MAX).with_key(b"k", |key| {
        assert_eq!(store.get_owned(key).unwrap(), b"v\0x")
    });
    assert_eq!(peer.command(&[b"GET", b"k"]).unwrap(), b"$-1\r\n");
    assert_eq!(
        session
            .command(&[b"EVAL", b"return redis.call('GET',KEYS[1])", b"1", b"k"])
            .unwrap(),
        b"$3\r\nv\0x\r\n"
    );
    assert_eq!(session.command(&[b"FUNCTION",b"LOAD",b"#!lua name=echo\nredis.register_function('echo',function(keys,args) return args[1] end)"]).unwrap(),b"$4\r\necho\r\n");
    assert_eq!(
        peer.command(&[b"FCALL", b"echo", b"0", b"t"]).unwrap(),
        b"$1\r\nt\r\n"
    );
    assert_eq!(session.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        session.command(&[b"GETEX", b"k", b"EX", b"10"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(session.command(&[b"PTTL", b"k"]).unwrap(), b"+QUEUED\r\n");
    assert_eq!(
        session.command(&[b"EXEC"]).unwrap(),
        b"*2\r\n$3\r\nv\0x\r\n:10000\r\n"
    );
}

#[test]
fn a_blocked_embedded_client_wakes_after_a_peer_push() {
    let store = ByteStore::new(4);
    let service = EmbeddedCommands::memory(&store);
    std::thread::scope(|s| {
        let pop = s.spawn(|| {
            service
                .connect(RespVersion::Resp2)
                .command(&[b"BLPOP", b"work", b"2"])
                .unwrap()
        });
        let mut push = service.connect(RespVersion::Resp2);
        assert_eq!(push.command(&[b"RPUSH", b"work", b"x"]).unwrap(), b":1\r\n");
        assert_eq!(pop.join().unwrap(), b"*2\r\n$4\r\nwork\r\n$1\r\nx\r\n");
    });
}

#[test]
fn exec_loads_calls_and_removes_a_shared_library_and_retries_computed_eval_keys() {
    let store = ByteStore::new(8);
    let runtime = EmbeddedCommands::memory(&store);
    let mut conn = runtime.connect(RespVersion::Resp2);
    let function=b"#!lua name=counters\nlocal calls=0;redis.register_function('calls',function(keys,args) calls=calls+1; return calls end)";
    assert_eq!(conn.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    for args in [
        &[b"SET".as_slice(), b"seq", b"0"][..],
        &[
            b"EVAL",
            b"redis.call('INCR',KEYS[1]); return redis.call('INCR',ARGV[1])",
            b"1",
            b"seq",
            b"computed",
        ],
        &[b"FUNCTION", b"LOAD", function],
        &[b"FCALL", b"calls", b"0"],
        &[b"FCALL", b"calls", b"0"],
    ] {
        assert_eq!(conn.command(args).unwrap(), b"+QUEUED\r\n");
    }
    assert_eq!(
        conn.command(&[b"EXEC"]).unwrap(),
        b"*5\r\n+OK\r\n:1\r\n$8\r\ncounters\r\n:1\r\n:2\r\n"
    );
    assert_eq!(
        conn.command(&[b"MGET", b"seq", b"computed"]).unwrap(),
        b"*2\r\n$1\r\n1\r\n$1\r\n1\r\n"
    );
    let mut peer = runtime.connect(RespVersion::Resp2);
    assert_eq!(
        peer.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":3\r\n"
    );
    assert_eq!(
        peer.command(&[
            b"FUNCTION",
            b"LOAD",
            b"#!lua name=other\nredis.register_function('other',function() return 1 end)"
        ])
        .unwrap(),
        b"$5\r\nother\r\n"
    );
    assert_eq!(
        conn.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":4\r\n"
    );
    assert_eq!(
        conn.command(&[b"FUNCTION", b"LOAD", b"REPLACE", function])
            .unwrap(),
        b"$8\r\ncounters\r\n"
    );
    assert_eq!(
        peer.command(&[b"FCALL", b"calls", b"0"]).unwrap(),
        b":1\r\n"
    );
}

#[test]
fn another_embedded_connection_can_cancel_a_read_only_script() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    std::thread::scope(|scope| {
        let script = scope.spawn(|| {
            runtime
                .connect(RespVersion::Resp2)
                .command(&[b"EVAL", b"local n=0; while true do n=n+1 end", b"0"])
                .unwrap()
        });
        let mut control = runtime.connect(RespVersion::Resp2);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let reply = control.command(&[b"SCRIPT", b"KILL"]).unwrap();
            if reply == b"+OK\r\n" {
                break;
            }
            assert!(reply.starts_with(b"-NOTBUSY") && std::time::Instant::now() < end);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            script
                .join()
                .unwrap()
                .starts_with(b"-ERR Script killed by user")
        );
        assert_eq!(control.command(&[b"PING"]).unwrap(), b"+PONG\r\n");
    });
}
