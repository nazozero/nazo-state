//! Public EmbeddedCommands AOF client. Link against the measured server/native
//! rlibs and their dependency search directories; no private server API is used.
//! embedded_aof.py replays this binary's wire observations against Redis 8.12.
use nazo_state::ByteStore;
use nazo_state_server::{EmbeddedCommands, EmbeddedConnection, resp_codec::RespVersion};
use std::{io, path::PathBuf};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn ask(client: &mut EmbeddedConnection<'_, '_>, actor: &str, args: &[&[u8]]) -> io::Result<()> {
    let reply = client.command(args)?;
    let request = args
        .iter()
        .map(|arg| format!("\"{}\"", hex(arg)))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "{{\"actor\":\"{actor}\",\"request_hex\":[{request}],\"reply_hex\":\"{}\"}}",
        hex(&reply)
    );
    Ok(())
}
fn main() -> io::Result<()> {
    let directory = PathBuf::from(std::env::args_os().nth(1).expect("AOF directory"));
    let version = if std::env::args().nth(2).as_deref() == Some("3") {
        RespVersion::Resp3
    } else {
        RespVersion::Resp2
    };
    std::fs::create_dir_all(&directory)?;
    let store = ByteStore::new(4);
    let runtime = EmbeddedCommands::memory(&store);
    let mut owner = runtime.connect(version);
    ask(&mut owner, "owner", &[b"SET", b"counter", b"0"])?;
    ask(
        &mut owner,
        "owner",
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
    )?;
    for command in [
        &[b"CONFIG".as_slice(), b"GET", b"appendonly"][..],
        &[b"INCR", b"counter"],
        &[b"WAITAOF", b"1", b"0", b"1000"],
        &[b"CONFIG", b"SET", b"appendfsync", b"no"],
        &[b"INCR", b"counter"],
        &[b"WAITAOF", b"1", b"0", b"1"],
    ] {
        ask(&mut owner, "owner", command)?;
    }
    let mut fresh = runtime.connect(version);
    ask(&mut fresh, "fresh", &[b"WAITAOF", b"1", b"0", b"1"])?;
    for command in [
        &[b"MULTI".as_slice()][..], &[b"INCR", b"counter"],
        &[b"WAITAOF", b"1", b"0", b"1"], &[b"EXEC"],
        &[b"CONFIG", b"SET", b"appendfsync", b"always"],
        &[b"WAITAOF", b"1", b"0", b"1000"],
        &[b"EVAL", b"redis.set_repl(redis.REPL_NONE);redis.call('SET','hidden','value');redis.set_repl(redis.REPL_ALL);return redis.call('INCR','counter')", b"0"],
        &[b"SELECT", b"1"], &[b"SET", b"other", b"database"], &[b"SELECT", b"0"],
        &[b"MULTI"], &[b"INCR", b"counter"],
        &[b"CONFIG", b"SET", b"appendonly", b"no"], &[b"INCR", b"counter"],
        &[b"CONFIG", b"SET", b"appendonly", b"yes"], &[b"INCR", b"counter"],
        &[b"WAITAOF", b"1", b"0", b"1"], &[b"EXEC"],
        &[b"WAITAOF", b"1", b"0", b"1000"], &[b"INCR", b"counter"],
        &[b"WAITAOF", b"1", b"0", b"1000"], &[b"GET", b"counter"], &[b"GET", b"hidden"],
    ] { ask(&mut owner, "owner", command)?; }
    Ok(())
}
