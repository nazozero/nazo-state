use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static SERIAL: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-lua-command-capability-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn check(runtime: &EmbeddedCommands<'_>, version: RespVersion) {
    let mut client = runtime.connect(version);
    let mut other = runtime.connect(version);
    assert_eq!(
        client.command(&[b"SET", b"ordinary", b"one"]).unwrap(),
        b"+OK\r\n"
    );
    let eval = client
        .command(&[
            b"EVAL",
            b"return redis.call('GET',KEYS[1])",
            b"1",
            b"ordinary",
        ])
        .unwrap();
    let borrowed = client
        .request(b"*3\r\n$4\r\nEVAL\r\n$8\r\nreturn 7\r\n$1\r\n0\r\n")
        .unwrap();
    let library =
        b"#!lua name=capability\nredis.register_function('answer', function() return 7 end)";
    let loaded = client.command(&[b"FUNCTION", b"LOAD", library]).unwrap();
    let called = client.command(&[b"FCALL", b"answer", b"0"]).unwrap();
    if cfg!(feature = "lua") {
        assert_eq!(eval, b"$3\r\none\r\n");
        assert_eq!(borrowed, b":7\r\n");
        assert_eq!(loaded, b"$10\r\ncapability\r\n");
        assert_eq!(called, b":7\r\n");
        assert_eq!(client.command(&[b"SCRIPT", b"FLUSH"]).unwrap(), b"+OK\r\n");
        assert_eq!(
            client.command(&[b"FCALL", b"answer", b"0"]).unwrap(),
            b":7\r\n"
        );
    } else {
        for reply in [
            eval,
            borrowed,
            loaded,
            called,
            client.command(&[b"SCRIPT", b"FLUSH"]).unwrap(),
        ] {
            assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        }
    }
    // WATCH is ordinary transaction state, even when the Lua scope variant is
    // absent. Test both invalidation and a successful MULTI write/read.
    assert_eq!(
        client.command(&[b"WATCH", b"ordinary"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(
        other.command(&[b"SET", b"ordinary", b"two"]).unwrap(),
        b"+OK\r\n"
    );
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        client.command(&[b"GET", b"ordinary"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        if version == RespVersion::Resp2 {
            b"*-1\r\n".as_slice()
        } else {
            b"_\r\n"
        }
    );
    assert_eq!(client.command(&[b"MULTI"]).unwrap(), b"+OK\r\n");
    assert_eq!(
        client.command(&[b"SET", b"ordinary", b"three"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        client.command(&[b"GET", b"ordinary"]).unwrap(),
        b"+QUEUED\r\n"
    );
    assert_eq!(
        client.command(&[b"EXEC"]).unwrap(),
        b"*2\r\n+OK\r\n$5\r\nthree\r\n"
    );
    assert_eq!(
        client.command(&[b"GET", b"ordinary"]).unwrap(),
        b"$5\r\nthree\r\n"
    );
}
#[test]
fn lua_capability_embedded_command_request_and_watch_preserve_all_native_modes() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let memory = ByteStore::new(4);
        check(&EmbeddedCommands::memory(&memory), version);
        let directory = Directory::new();
        let write = WriteStore::open(directory.0.join("write")).unwrap();
        check(&EmbeddedCommands::write(&write), version);
        let sync = DurableStore::open(directory.0.join("sync")).unwrap();
        check(&EmbeddedCommands::sync(&sync), version);
    }
}
