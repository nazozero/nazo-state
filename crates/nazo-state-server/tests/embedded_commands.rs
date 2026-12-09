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
