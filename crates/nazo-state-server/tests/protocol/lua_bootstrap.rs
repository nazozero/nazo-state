use super::{Directory, RespVersion, Server, frame, hello, message};
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::EmbeddedCommands;
use sha1::{Digest, Sha1};
use std::io::Write;
use std::sync::mpsc;

const FAILURE: &[u8] = b"local function fail()\n error('bootstrap-marker')\nend\nfail()";
const SCRIPT: &[u8] = b"local function denied(f) local ok,err=pcall(f);assert(not ok and string.find(err,'readonly',1,true)) end;denied(function() _G.bootstrap_leak=1 end);denied(function() rawset(_G,'bootstrap_leak',1) end);denied(function() table.insert(math,1) end);assert(getmetatable(_G)==false);local t={3,1,2};table.sort(t);local co=coroutine.create(function() coroutine.yield(ARGV[1]);return 9 end);collectgarbage();local ok,value=coroutine.resume(co);assert(ok and value==ARGV[1]);local done,n=coroutine.resume(co);assert(done and n==9);return {redis.call('INCR',KEYS[1]),value,t[1],t[3]}";
const LIBRARY: &[u8] = b"#!lua name=bootstrap_library\nlocal count=0;redis.register_function('bootstrap_count',function(keys,args) count=count+1;collectgarbage();return {count,redis.call('GET',keys[1]),args[1]} end)";

fn bulk(value: &[u8]) -> Vec<u8> {
    let mut out = format!("${}\r\n", value.len()).into_bytes();
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
    out
}

fn exercise(mut command: impl FnMut(&[&[u8]]) -> Vec<u8>) {
    assert_eq!(command(&[b"PING"]), b"+PONG\r\n");
    assert_eq!(command(&[b"SET", b"bootstrap-counter", b"0"]), b"+OK\r\n");
    // This is the first actual Lua use for this runtime. Keep the full error
    // bytes across a later fresh VM, including source/debug information.
    let first = command(&[b"EVAL", FAILURE, b"0"]);
    assert!(first.starts_with(b"-ERR "), "{first:?}");
    let text = String::from_utf8_lossy(&first);
    assert!(text.contains("bootstrap-marker") && text.contains("user_script:2"));
    let failure_sha = format!("{:x}", Sha1::digest(FAILURE));
    assert_eq!(command(&[b"EVALSHA", failure_sha.as_bytes(), b"0"]), first);

    let script_sha = format!("{:x}", Sha1::digest(SCRIPT));
    for (index, (verb, source, value)) in [
        (b"EVAL".as_slice(), SCRIPT, b"first\0\xff".as_slice()),
        (b"EVALSHA".as_slice(), script_sha.as_bytes(), b"second"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut expected = format!("*4\r\n:{}\r\n", index + 1).into_bytes();
        expected.extend(bulk(value));
        expected.extend_from_slice(b":1\r\n:3\r\n");
        assert_eq!(
            command(&[verb, source, b"1", b"bootstrap-counter", value]),
            expected
        );
    }
    assert_eq!(command(&[b"SCRIPT", b"FLUSH"]), b"+OK\r\n");
    assert_eq!(
        command(&[b"EVALSHA", script_sha.as_bytes(), b"0"]),
        b"-NOSCRIPT No matching script. Please use EVAL.\r\n"
    );
    assert_eq!(
        command(&[b"EVAL", SCRIPT, b"1", b"bootstrap-counter", b"third"]),
        b"*4\r\n:3\r\n$5\r\nthird\r\n:1\r\n:3\r\n"
    );
    assert_eq!(
        command(&[b"FUNCTION", b"LOAD", LIBRARY]),
        bulk(b"bootstrap_library")
    );
    for count in 1..=3 {
        if count == 3 {
            assert_eq!(command(&[b"SCRIPT", b"FLUSH"]), b"+OK\r\n");
        }
        assert_eq!(
            command(&[
                b"FCALL",
                b"bootstrap_count",
                b"1",
                b"bootstrap-counter",
                b"x"
            ]),
            format!("*3\r\n:{count}\r\n$1\r\n3\r\n$1\r\nx\r\n").as_bytes()
        );
    }
    assert_eq!(
        command(&[
            b"EVAL",
            b"return redis.call('GET',KEYS[1])",
            b"1",
            b"bootstrap-counter"
        ]),
        b"$1\r\n3\r\n"
    );
}

fn recovered(mut command: impl FnMut(&[&[u8]]) -> Vec<u8>) {
    assert_eq!(command(&[b"GET", b"bootstrap-counter"]), b"$1\r\n3\r\n");
    // The source catalog persists; function upvalues belong to each runtime.
    assert_eq!(
        command(&[
            b"FCALL",
            b"bootstrap_count",
            b"1",
            b"bootstrap-counter",
            b"x"
        ]),
        b"*3\r\n:1\r\n$1\r\n3\r\n$1\r\nx\r\n"
    );
}

#[test]
fn lua_bootstrap_cold_warm_and_recovered_embedded_environments() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let store = ByteStore::new(4);
        let runtime = EmbeddedCommands::memory(&store);
        exercise(|args| runtime.connect(version).command(args).unwrap());
        drop(runtime);
        let runtime = EmbeddedCommands::memory(&store);
        recovered(|args| runtime.connect(version).command(args).unwrap());

        let write = Directory::new();
        {
            let store = WriteStore::open_with_shards(&write.0, 4).unwrap();
            let runtime = EmbeddedCommands::write(&store);
            let mut connection = runtime.connect(version);
            exercise(|args| connection.command(args).unwrap());
        }
        {
            let store = WriteStore::open_with_shards(&write.0, 4).unwrap();
            let runtime = EmbeddedCommands::write(&store);
            recovered(|args| runtime.connect(version).command(args).unwrap());
        }

        let sync = Directory::new();
        {
            let store = DurableStore::open_with_shards(&sync.0, 4).unwrap();
            let runtime = EmbeddedCommands::sync(&store);
            let mut connection = runtime.connect(version);
            exercise(|args| connection.request(&frame(args)).unwrap());
        }
        {
            let store = DurableStore::open_with_shards(&sync.0, 4).unwrap();
            let runtime = EmbeddedCommands::sync(&store);
            recovered(|args| runtime.connect(version).command(args).unwrap());
        }
    }
}

#[test]
fn lua_bootstrap_cold_warm_tcp_environments_and_native_reopen() {
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        for mode in [None, Some("write"), Some("sync")] {
            let directory = Directory::new();
            let storage = mode.map(|_| directory.0.as_path());
            {
                let server = Server::start_mode(storage, mode);
                let mut socket = server.connect();
                hello(&mut socket, version);
                exercise(|args| {
                    socket.write_all(&frame(args)).unwrap();
                    message(&mut socket, version)
                });
            }
            if mode.is_some() {
                let server = Server::start_mode(storage, mode);
                let mut socket = server.connect();
                hello(&mut socket, version);
                recovered(|args| {
                    socket.write_all(&frame(args)).unwrap();
                    message(&mut socket, version)
                });
            }
        }
    }
}

#[test]
fn lua_bootstrap_concurrent_first_loads_share_only_source() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let digest = format!("{:x}", Sha1::digest(SCRIPT));
    std::thread::scope(|scope| {
        let mut starts = Vec::new();
        let mut joins = Vec::new();
        for number in 0..4 {
            let (runtime, digest) = (&runtime, &digest);
            let (start, ready) = mpsc::channel();
            starts.push(start);
            joins.push(scope.spawn(move || {
                let mut connection = runtime.connect(RespVersion::Resp2);
                if ready.recv().is_err() {
                    return;
                }
                assert_eq!(
                    connection.command(&[b"SCRIPT", b"LOAD", SCRIPT]).unwrap(),
                    bulk(digest.as_bytes())
                );
                let key = format!("bootstrap-thread-{number}");
                assert_eq!(
                    connection
                        .command(&[b"EVALSHA", digest.as_bytes(), b"1", key.as_bytes(), b"own"])
                        .unwrap(),
                    b"*4\r\n:1\r\n$3\r\nown\r\n:1\r\n:3\r\n"
                );
            }));
        }
        // Create every peer before opening gates, while allowing a spawn
        // failure to disconnect already waiting peers during unwind.
        for start in starts {
            start.send(()).unwrap();
        }
        for join in joins {
            join.join().unwrap();
        }
    });
}
