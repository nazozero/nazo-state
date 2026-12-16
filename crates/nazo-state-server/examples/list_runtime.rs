//! Native and embedded deque benchmark. Each sample includes the complete
//! acknowledged operation; EXEC includes queuing, and Lua includes VM dispatch.
//! Usage: list_runtime memory|write|sync native|command|lua|exec items pairs ms
//!                     [document-prefix] [disabled|lru|lfu|lrm]
use nazo_state::{
    AccessConfig, AccessMode, ByteStore, PersistentStore,
    native::{Native, NativeBackend},
};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use std::{
    io,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Directory(PathBuf);
impl Directory {
    fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "nazo-list-runtime-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
struct Options {
    storage: String,
    scope: String,
    items: usize,
    pairs: usize,
    milliseconds: u64,
    schema: bool,
    access: AccessMode,
}

fn measure(
    backend: &impl NativeBackend,
    runtime: EmbeddedCommands<'_>,
    options: &Options,
) -> io::Result<()> {
    if let Some(memory) = backend.native_memory() {
        memory.configure_access(AccessConfig {
            mode: options.access,
            ..Default::default()
        })?;
    }
    let mut connection = runtime.connect(RespVersion::Resp2);
    if options.schema {
        assert_eq!(
            connection.command(&[
                b"FT.CREATE",
                b"list-index",
                b"ON",
                b"HASH",
                b"PREFIX",
                b"1",
                b"bench:",
                b"SCHEMA",
                b"title",
                b"TEXT"
            ])?,
            b"+OK\r\n"
        );
    }
    let native = Native::new(backend);
    let value = [b'x'; 32];
    let init = Instant::now();
    for start in (0..options.items).step_by(512) {
        native.rpush(
            b"bench:list",
            &vec![value.as_slice(); (options.items - start).min(512)],
        )?;
    }
    let initialization_ms = init.elapsed().as_secs_f64() * 1000.0;
    let script = format!(
        "for i=1,{} do redis.call('LPUSH',KEYS[1],ARGV[1]);redis.call('RPOP',KEYS[1]);end;return redis.call('LLEN',KEYS[1])",
        options.pairs
    );
    let mut batch = || -> io::Result<()> {
        let mut command = |args: &[&[u8]]| -> io::Result<()> {
            let reply = connection.command(args)?;
            if reply.first() == Some(&b'-') {
                return Err(io::Error::other(
                    String::from_utf8_lossy(&reply).into_owned(),
                ));
            }
            Ok(())
        };
        match options.scope.as_str() {
            "native" => {
                for _ in 0..options.pairs {
                    native.lpush(b"bench:list", &[&value])?;
                    native.rpop(b"bench:list")?;
                }
            }
            "command" => {
                for _ in 0..options.pairs {
                    command(&[b"LPUSH", b"bench:list", &value])?;
                    command(&[b"RPOP", b"bench:list"])?;
                }
            }
            "lua" => command(&[b"EVAL", script.as_bytes(), b"1", b"bench:list", &value])?,
            "exec" => {
                command(&[b"MULTI"])?;
                for _ in 0..options.pairs {
                    command(&[b"LPUSH", b"bench:list", &value])?;
                    command(&[b"RPOP", b"bench:list"])?;
                }
                command(&[b"EXEC"])?;
            }
            _ => return Err(io::Error::other("unknown execution scope")),
        }
        Ok(())
    };
    let first = Instant::now();
    batch()?;
    let first_batch_ms = first.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..3 {
        batch()?;
    }
    let mut samples = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(options.milliseconds) {
        let begin = Instant::now();
        batch()?;
        samples.push(begin.elapsed().as_nanos() as u64);
    }
    let seconds = start.elapsed().as_secs_f64();
    assert_eq!(native.llen(b"bench:list")?, options.items);
    samples.sort_unstable();
    let usage = backend
        .native_memory()
        .map(|store| store.memory_usage())
        .transpose()?;
    let commands = samples.len() * options.pairs * 2;
    println!(
        "{}",
        serde_json::json!({
            "storage": options.storage, "scope": options.scope, "items": options.items,
            "pairs_per_batch": options.pairs, "document_prefix": options.schema,
            "access": format!("{:?}", options.access), "initialization_ms": initialization_ms,
            "first_batch_ms": first_batch_ms, "commands": commands, "seconds": seconds,
            "commands_per_second": commands as f64 / seconds,
            "p50_us": samples[samples.len()/2] as f64 / 1000.0,
            "p99_us": samples[(samples.len()-1)*99/100] as f64 / 1000.0,
            "max_us": samples[samples.len()-1] as f64 / 1000.0,
            "storage_allocated_bytes": usage.map(|usage| usage.allocated_bytes),
            "latency": "complete acknowledged native/embedded batch; EXEC includes queuing"
        })
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 6 {
        return Err(io::Error::other(
            "usage: list_runtime storage scope items pairs milliseconds [document-prefix] [access]",
        ));
    }
    let number = |index: usize| args[index].parse::<usize>().map_err(io::Error::other);
    let options = Options {
        storage: args[1].clone(),
        scope: args[2].clone(),
        items: number(3)?,
        pairs: number(4)?,
        milliseconds: number(5)? as u64,
        schema: args.get(6).is_some_and(|value| value == "document-prefix"),
        access: match args.get(7).map(String::as_str).unwrap_or("disabled") {
            "disabled" => AccessMode::Disabled,
            "lru" => AccessMode::Lru,
            "lfu" => AccessMode::Lfu,
            "lrm" => AccessMode::Lrm,
            _ => return Err(io::Error::other("unknown access mode")),
        },
    };
    if options.items == 0 || options.pairs == 0 || options.milliseconds == 0 {
        return Err(io::Error::other(
            "items, pairs and milliseconds must be positive",
        ));
    }
    match options.storage.as_str() {
        "memory" => {
            let store = ByteStore::new(4);
            measure(&store, EmbeddedCommands::memory(&store), &options)
        }
        "write" => {
            let directory = Directory::new()?;
            let store = PersistentStore::<false>::open_with_shards(&directory.0, 4)?;
            measure(&store, EmbeddedCommands::write(&store), &options)
        }
        "sync" => {
            let directory = Directory::new()?;
            let store = PersistentStore::<true>::open_with_shards(&directory.0, 4)?;
            measure(&store, EmbeddedCommands::sync(&store), &options)
        }
        _ => Err(io::Error::other("unknown storage mode")),
    }
}
