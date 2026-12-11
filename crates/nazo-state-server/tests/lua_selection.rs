//! Public oracle shared by the frozen parent and the Selection candidate.
//! These tests require Lua capability and do not inspect private catalog state.
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{
    EmbeddedCommands, EmbeddedConnection,
    resp_codec::{self, Frame, Limits, RespVersion},
};
use std::{
    fmt::Write as _,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const READONLY_TAIL: &str = "redis.register_function{function_name='Selected_Tail',flags={'no-writes'},callback=function() count=count+1;return {101,count} end}\n";
const RO_REJECTED: &[u8] = b"-ERR Can not execute a script with write flag using *_ro command.\r\n";
const NOT_FOUND: &[u8] = b"-ERR Function not found\r\n";

fn ask(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], expected: &[u8]) {
    assert_eq!(client.command(args).unwrap(), expected, "{args:?}");
}

fn bulk(bytes: &[u8]) -> Vec<u8> {
    let mut reply = format!("${}\r\n", bytes.len()).into_bytes();
    reply.extend_from_slice(bytes);
    reply.extend_from_slice(b"\r\n");
    reply
}

fn library_with_tail(name: &str, tail: &str) -> Vec<u8> {
    let mut source = format!("#!lua name={name}\nlocal count=0\n");
    for index in 0..16 {
        writeln!(
            source,
            "redis.register_function('{name}_filler_{index}',function() return {index} end)"
        )
        .unwrap();
    }
    source.push_str(tail);
    source.into_bytes()
}

fn load(client: &mut EmbeddedConnection<'_, '_>, name: &[u8], source: &[u8]) {
    ask(client, &[b"FUNCTION", b"LOAD", source], &bulk(name));
}

fn dump(client: &mut EmbeddedConnection<'_, '_>) -> Vec<u8> {
    let reply = client.command(&[b"FUNCTION", b"DUMP"]).unwrap();
    let (frame, consumed) = resp_codec::decode(&reply, RespVersion::Resp2, Limits::default())
        .unwrap()
        .expect("complete FUNCTION DUMP reply");
    assert_eq!(consumed, reply.len());
    match frame {
        Frame::Bulk(payload) => payload.to_vec(),
        other => panic!("FUNCTION DUMP returned {other:?}"),
    }
}

fn ask_error(client: &mut EmbeddedConnection<'_, '_>, args: &[&[u8]], message: &[u8]) {
    let reply = client.command(args).unwrap();
    let (frame, consumed) = resp_codec::decode(&reply, RespVersion::Resp2, Limits::default())
        .unwrap()
        .expect("complete error reply");
    assert_eq!(consumed, reply.len());
    match frame {
        Frame::Error(error) => {
            assert!(error.starts_with(b"ERR "), "{error:?}");
            assert!(
                error.windows(message.len()).any(|window| window == message),
                "{args:?}: {error:?}"
            );
        }
        other => panic!("{args:?} returned {other:?}"),
    }
}

#[test]
fn selection_keeps_catalog_order_tail_index_case_and_shared_upvalues() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    for (name, tail) in [
        ("a_catalog", ""),
        ("m_catalog", ""),
        ("z_catalog", READONLY_TAIL),
    ] {
        load(&mut client, name.as_bytes(), &library_with_tail(name, tail));
    }
    ask(
        &mut client,
        &[b"FCALL", b"A_CATALOG_FILLER_0", b"0"],
        b":0\r\n",
    );
    ask(
        &mut client,
        &[b"FCALL", b"m_catalog_filler_15", b"0"],
        b":15\r\n",
    );
    ask(
        &mut client,
        &[b"fCaLl_Ro", b"sElEcTeD_tAiL", b"0"],
        b"*2\r\n:101\r\n:1\r\n",
    );
    let mut other = runtime.connect(RespVersion::Resp3);
    ask(
        &mut other,
        &[b"FCALL", b"SELECTED_TAIL", b"0"],
        b"*2\r\n:101\r\n:2\r\n",
    );
    ask(&mut client, &[b"FCALL", b"not_registered", b"0"], NOT_FOUND);

    // EXEC resolves functions through staged_library, the second lookup caller.
    ask(&mut client, &[b"MULTI"], b"+OK\r\n");
    ask(
        &mut client,
        &[b"FCALL", b"selected_tail", b"0"],
        b"+QUEUED\r\n",
    );
    ask(
        &mut client,
        &[b"FCALL_RO", b"Selected_Tail", b"0"],
        b"+QUEUED\r\n",
    );
    ask(
        &mut client,
        &[b"EXEC"],
        b"*2\r\n*2\r\n:101\r\n:3\r\n*2\r\n:101\r\n:4\r\n",
    );
    ask(
        &mut client,
        &[b"FCALL", b"selected_tail", b"0"],
        b"*2\r\n:101\r\n:5\r\n",
    );
}

#[test]
fn selection_refreshes_index_flags_and_upvalues_after_catalog_reload() {
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut client = runtime.connect(RespVersion::Resp2);
    let original = library_with_tail("reload", READONLY_TAIL);
    load(&mut client, b"reload", &original);
    ask(
        &mut client,
        &[b"FCALL_RO", b"selected_tail", b"0"],
        b"*2\r\n:101\r\n:1\r\n",
    );
    let saved = dump(&mut client);

    // Move the selected function from the final index to the first and change
    // its flags. An old index, old flags or old VM must each fail this oracle.
    let replacement = b"#!lua name=reload\nlocal count=0;redis.register_function('SELECTED_TAIL',function() count=count+1;return {202,count} end);redis.register_function('reload_last',function() return 999 end)";
    ask(
        &mut client,
        &[b"FUNCTION", b"LOAD", b"REPLACE", replacement],
        &bulk(b"reload"),
    );
    ask(
        &mut client,
        &[b"FCALL_RO", b"selected_tail", b"0"],
        RO_REJECTED,
    );
    ask(
        &mut client,
        &[b"FCALL", b"selected_tail", b"0"],
        b"*2\r\n:202\r\n:1\r\n",
    );

    let mut invalid = saved.clone();
    *invalid
        .last_mut()
        .expect("FUNCTION DUMP includes a checksum") ^= 1;
    ask(
        &mut client,
        &[b"FUNCTION", b"RESTORE", &invalid, b"FLUSH"],
        b"-ERR DUMP payload version or checksum are wrong\r\n",
    );
    ask(
        &mut client,
        &[b"FCALL", b"selected_tail", b"0"],
        b"*2\r\n:202\r\n:2\r\n",
    );
    ask(
        &mut client,
        &[b"FUNCTION", b"RESTORE", &saved, b"REPLACE"],
        b"+OK\r\n",
    );
    // DUMP stores source, not the previous VM's mutable Lua upvalues.
    ask(
        &mut client,
        &[b"FCALL_RO", b"selected_tail", b"0"],
        b"*2\r\n:101\r\n:1\r\n",
    );
    ask(&mut client, &[b"FUNCTION", b"FLUSH"], b"+OK\r\n");
    ask(&mut client, &[b"FCALL", b"selected_tail", b"0"], NOT_FOUND);
    ask(&mut client, &[b"FUNCTION", b"RESTORE", &saved], b"+OK\r\n");
    ask(
        &mut client,
        &[b"FCALL_RO", b"SELECTED_TAIL", b"0"],
        b"*2\r\n:101\r\n:1\r\n",
    );
}

const EFFECTS: &[u8] = b"#!lua name=effects\n\
local count=0\n\
redis.register_function('default_tick',function() count=count+1;return count end)\n\
redis.register_function{function_name='readonly_write',flags={'no-writes'},callback=function(keys) return redis.call('SET',keys[1],'forbidden') end}\n\
redis.register_function('write_then_error',function(keys,args) redis.call('SET',keys[1],args[1]);error('selection-after-write',0) end)\n\
redis.register_function{function_name='effects_tail',flags={'no-writes'},callback=function(keys) return redis.call('GET',keys[1]) end}\n";

fn check_effects(runtime: &EmbeddedCommands<'_>) {
    let mut client = runtime.connect(RespVersion::Resp2);
    load(&mut client, b"effects", EFFECTS);
    ask(
        &mut client,
        &[b"FCALL_RO", b"default_tick", b"0"],
        RO_REJECTED,
    );
    ask(&mut client, &[b"FCALL", b"default_tick", b"0"], b":1\r\n");
    ask_error(
        &mut client,
        &[b"FCALL", b"readonly_write", b"1", b"selection:readonly"],
        b"Write commands are not allowed from read-only scripts",
    );
    ask(&mut client, &[b"GET", b"selection:readonly"], b"$-1\r\n");
    ask_error(
        &mut client,
        &[
            b"FCALL",
            b"write_then_error",
            b"1",
            b"selection:kept",
            b"kept",
        ],
        b"selection-after-write",
    );
    ask(&mut client, &[b"GET", b"selection:kept"], b"$4\r\nkept\r\n");
    ask(
        &mut client,
        &[b"FCALL_RO", b"EFFECTS_TAIL", b"1", b"selection:kept"],
        b"$4\r\nkept\r\n",
    );
}

fn check_recovered_effects(runtime: &EmbeddedCommands<'_>) {
    let mut client = runtime.connect(RespVersion::Resp2);
    ask(&mut client, &[b"GET", b"selection:readonly"], b"$-1\r\n");
    ask(&mut client, &[b"GET", b"selection:kept"], b"$4\r\nkept\r\n");
    // Reopening recovers function definitions and native writes, not VM state.
    ask(&mut client, &[b"FCALL", b"DEFAULT_TICK", b"0"], b":1\r\n");
    ask(
        &mut client,
        &[b"FCALL_RO", b"effects_tail", b"1", b"selection:kept"],
        b"$4\r\nkept\r\n",
    );
}

#[test]
fn selection_preserves_readonly_admission_and_writes_before_lua_errors() {
    let store = ByteStore::new(4);
    check_effects(&EmbeddedCommands::memory(&store));
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-lua-selection-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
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

#[test]
fn selection_preserves_function_and_error_write_recovery_in_write_and_sync_modes() {
    // This is orderly close/reopen with a Write barrier, not a crash test.
    let directory = Directory::new();
    let write_path = directory.0.join("write");
    {
        let store = WriteStore::open(&write_path).unwrap();
        check_effects(&EmbeddedCommands::write(&store));
        store.durability_barrier().unwrap();
    }
    {
        let store = WriteStore::open(&write_path).unwrap();
        check_recovered_effects(&EmbeddedCommands::write(&store));
    }
    let sync_path = directory.0.join("sync");
    {
        let store = DurableStore::open(&sync_path).unwrap();
        check_effects(&EmbeddedCommands::sync(&store));
    }
    {
        let store = DurableStore::open(&sync_path).unwrap();
        check_recovered_effects(&EmbeddedCommands::sync(&store));
    }
}
