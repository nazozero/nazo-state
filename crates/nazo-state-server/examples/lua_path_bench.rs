//! Verified public Lua command research over EmbeddedCommands or TCP.
//!
//! Run one workload per fresh process and, for TCP, use an isolated external
//! server. The benchmark owns only its named key and function library; it never
//! flushes the database or starts/stops a TCP server. TCP storage mode is declared
//! by the caller, while INFO SERVER verifies the process used for CPU accounting.
//!
//! Examples:
//!   lua_path_bench --path embedded --mode memory --workload evalsha_loop
//!   lua_path_bench --path embedded --mode sync --workload fcall_calls --data-root /disk/bench
//!   lua_path_bench --path tcp --mode memory --addr 127.0.0.1:6380 --pid 1234 --workload get
//!
//! Every command is checked, including setup, the cold call, warmup, and the
//! terminal GET. Individual connections do not pipeline; demand activation
//! cases use two concurrent connections with an explicit arrival schedule.
//! Latencies are individual acknowledged commands and exclude response validation. Throughput and process CPU
//! include validation and sample recording. Embedded process memory/CPU include
//! the driver; TCP reports server and driver separately. Retained latency sample
//! storage is reported explicitly and is not the driver's total allocation.
//! The output retains raw CPU clock readings and an exact, complete latency
//! histogram. Each research module declares its phase and complete-lifecycle
//! ledger; demand lifecycle accounting includes sample/histogram materialization
//! while its cold business-ACK chain uses only light clock observations.
//! Linux provides high-resolution process CPU
//! clocks and /proc RSS/PSS. Other targets report these metrics as unavailable.

#![recursion_limit = "512"]

use nazo_state::{ByteStore, DatabaseId, PersistentStore};
use nazo_state_server::{
    EmbeddedCommands,
    resp_codec::{self, Frame, Limits, RespVersion},
};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::TcpStream,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[path = "lua_path_bench/cache.rs"]
mod cache;
#[path = "lua_path_bench/completion.rs"]
mod completion;
#[path = "lua_path_bench/demand.rs"]
mod demand;
#[path = "lua_path_bench/evalsha.rs"]
mod evalsha;

const SCHEMA: &str = "pr158.lua-path-bench.v1";
const LIBRARY: &[u8] = b"pr158_d_bench";
const FUNCTION: &[u8] = b"pr158_d_run";
const CATALOG_FILLERS: usize = 256;
const GET_VALUE: &[u8] = b"0123456789abcdef0123456789abcdef";
const LOOP_SUM: i64 = 50_005_000;
const GC_SUM: i64 = 128 * 128 + 128 * 129 / 2;
const LOOP: &str = "local sum=0;for i=1,10000 do sum=sum+i end;return sum";
const CALLS: &str = "local value=0;for i=1,32 do value=redis.call('INCR',keys[1]) end;return value";
const ACL: &str = "local allowed=0;for i=1,16 do if redis.acl_check_cmd('GET',keys[1]) then allowed=allowed+1 end;if redis.acl_check_cmd('CONFIG','GET','maxmemory') then allowed=allowed+1 end end;return allowed";
const BYTES: &str = "local value=args[1];redis.call('SET',keys[1],value);local actual=redis.call('GET',keys[1]);if #actual~=#value or actual~=value then error('byte payload mismatch') end;return {#actual,actual}";
const GC: &str = "local values={};local sum=0;for i=1,128 do local s=string.rep(string.char(65+i%26),128);values[i]={s,i};sum=sum+#values[i][1]+values[i][2] end;values=nil;collectgarbage('collect');assert(type(collectgarbage('count'))=='number');return sum";

#[derive(Clone)]
struct Options {
    path: String,
    mode: String,
    workload: String,
    addr: Option<String>,
    pid: Option<u32>,
    seconds: Duration,
    min_samples: usize,
    warmup_samples: usize,
    shards: usize,
    key: Vec<u8>,
    data_root: PathBuf,
    embedded_api: String,
    catalog_state: String,
    label: Option<String>,
    resp: u8,
    cache_expected_counter: Option<u64>,
    demand_reopen_case: Option<String>,
    demand_expected_counter: Option<u64>,
}

impl Options {
    fn parse() -> io::Result<Self> {
        let mut options = Self {
            path: "embedded".into(),
            mode: "memory".into(),
            workload: "eval_loop".into(),
            addr: None,
            pid: None,
            seconds: Duration::from_secs(1),
            min_samples: 1000,
            warmup_samples: 16,
            shards: 4,
            key: b"pr158:d:lua_path_bench:counter".to_vec(),
            data_root: std::env::temp_dir(),
            embedded_api: "command".into(),
            catalog_state: "as-is".into(),
            label: None,
            resp: 2,
            cache_expected_counter: None,
            demand_reopen_case: None,
            demand_expected_counter: None,
        };
        let mut args = std::env::args().skip(1);
        while let Some(flag) = args.next() {
            if flag == "--help" {
                println!(
                    "lua_path_bench --path embedded|tcp --mode memory|write|sync \
                     --workload eval_const|eval_loop|evalsha_loop|fcall_const|fcall_catalog|fcall_loop|fcall_calls|fcall_acl|fcall_bytes_small|fcall_bytes_large|fcall_gc|get \
                     [--addr HOST:PORT --pid PID] [--seconds N] [--min-samples N] \
                     [--warmup-samples N] [--shards N] [--embedded-api command|request] \
                     [--data-root DIRECTORY] [--key KEY] [--label LABEL] \
                     [--catalog-state as-is|public-command]"
                );
                std::process::exit(0);
            }
            let value = args
                .next()
                .ok_or_else(|| invalid(format!("missing value for {flag}")))?;
            match flag.as_str() {
                "--path" => options.path = value,
                "--mode" => options.mode = value,
                "--workload" => options.workload = value,
                "--addr" => options.addr = Some(value),
                "--pid" => options.pid = Some(value.parse().map_err(invalid)?),
                "--seconds" => {
                    let seconds: f64 = value.parse().map_err(invalid)?;
                    if !seconds.is_finite() || seconds <= 0.0 {
                        return Err(invalid("seconds must be finite and positive"));
                    }
                    options.seconds = Duration::try_from_secs_f64(seconds).map_err(invalid)?;
                }
                "--min-samples" => options.min_samples = value.parse().map_err(invalid)?,
                "--warmup-samples" => options.warmup_samples = value.parse().map_err(invalid)?,
                "--shards" => options.shards = value.parse().map_err(invalid)?,
                "--key" => options.key = value.into_bytes(),
                "--data-root" => options.data_root = PathBuf::from(value),
                "--embedded-api" => options.embedded_api = value,
                "--catalog-state" => options.catalog_state = value,
                "--label" => options.label = Some(value),
                "--resp" => options.resp = value.parse().map_err(invalid)?,
                "--cache-expected-counter" => {
                    options.cache_expected_counter = Some(value.parse().map_err(invalid)?);
                }
                "--demand-reopen-case" => options.demand_reopen_case = Some(value),
                "--demand-expected-counter" => {
                    options.demand_expected_counter = Some(value.parse().map_err(invalid)?);
                }
                _ => return Err(invalid(format!("unknown option {flag}"))),
            }
        }
        if !matches!(options.path.as_str(), "embedded" | "tcp")
            || !matches!(options.mode.as_str(), "memory" | "write" | "sync")
            || !matches!(options.embedded_api.as_str(), "command" | "request")
            || !matches!(options.catalog_state.as_str(), "as-is" | "public-command")
        {
            return Err(invalid(
                "invalid path, mode, embedded API, or catalog state",
            ));
        }
        if !matches!(
            options.workload.as_str(),
            "eval_const"
                | "eval_loop"
                | "evalsha_loop"
                | "fcall_const"
                | "fcall_catalog"
                | "fcall_loop"
                | "fcall_calls"
                | "fcall_acl"
                | "fcall_bytes_small"
                | "fcall_bytes_large"
                | "fcall_gc"
                | "get"
                | "get_with_lua"
        ) && evalsha::shape(&options.workload).is_none()
            && !cache::recognized(&options.workload)
            && !demand::recognized(&options.workload)
        {
            return Err(invalid("unknown workload"));
        }
        if !matches!(options.resp, 2 | 3)
            || (options.resp != 2 && options.workload != "get_with_lua")
            || (options.workload == "get_with_lua" && options.path != "tcp")
        {
            return Err(invalid(
                "RESP3 and concurrent workload require TCP get_with_lua",
            ));
        }
        if options.min_samples == 0 || options.shards == 0 || options.key.is_empty() {
            return Err(invalid(
                "min-samples, shards, and key must be nonempty/positive",
            ));
        }
        if options.path == "tcp"
            && (options.addr.is_none() || options.pid.is_none_or(|pid| pid == 0))
        {
            return Err(invalid("TCP requires --addr and a positive --pid"));
        }
        Ok(options)
    }
}

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_string())
}

fn mismatch(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn wire(args: &[&[u8]]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    write!(out, "*{}\r\n", args.len())?;
    for arg in args {
        write!(out, "${}\r\n", arg.len())?;
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    Ok(out)
}

fn frame(reply: &[u8]) -> io::Result<Frame<'_>> {
    let Some((value, used)) =
        resp_codec::decode(reply, RespVersion::Resp2, Limits::default()).map_err(mismatch)?
    else {
        return Err(mismatch("incomplete reply"));
    };
    if used != reply.len() {
        return Err(mismatch("extra reply bytes"));
    }
    Ok(value)
}

fn expect_bytes(reply: &[u8], expected: &[u8]) -> io::Result<()> {
    if reply != expected {
        return Err(mismatch(format!(
            "reply mismatch: expected {expected:?}, received {reply:?}"
        )));
    }
    Ok(())
}

fn expect_bulk(reply: &[u8], expected: &[u8]) -> io::Result<()> {
    match frame(reply)? {
        Frame::Bulk(actual) if actual == expected => Ok(()),
        actual => Err(mismatch(format!(
            "expected bulk {expected:?}, received {actual:?}"
        ))),
    }
}

fn expect_integer(reply: &[u8], expected: i64) -> io::Result<()> {
    match frame(reply)? {
        Frame::Integer(actual) if actual == expected => Ok(()),
        actual => Err(mismatch(format!(
            "expected integer {expected}, received {actual:?}"
        ))),
    }
}

type RequestResult = io::Result<Vec<u8>>;

fn command(
    request: &mut impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
    args: &[&[u8]],
) -> RequestResult {
    request(args, &wire(args)?)
}

struct Tcp {
    socket: TcpStream,
    rx: Vec<u8>,
    version: RespVersion,
}

impl Tcp {
    fn connect(options: &Options) -> io::Result<Self> {
        let socket = TcpStream::connect(options.addr.as_deref().unwrap())?;
        if !socket.peer_addr()?.ip().is_loopback() {
            return Err(invalid(
                "TCP CPU accounting requires a loopback server with a local --pid",
            ));
        }
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(30)))?;
        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut tcp = Self {
            socket,
            rx: Vec::new(),
            version: RespVersion::Resp2,
        };
        let reply = tcp.request(&wire(&[b"INFO", b"SERVER"])?)?;
        let Frame::Bulk(body) = frame(&reply)? else {
            return Err(mismatch("INFO SERVER did not return RESP2 bulk text"));
        };
        let text = std::str::from_utf8(body).map_err(mismatch)?;
        let pids: Vec<_> = text
            .lines()
            .filter_map(|line| line.strip_prefix("process_id:"))
            .collect();
        if pids.len() != 1 || pids[0].parse::<u32>().map_err(mismatch)? != options.pid.unwrap() {
            return Err(mismatch("INFO SERVER process_id differs from --pid"));
        }
        Ok(tcp)
    }

    fn request(&mut self, request: &[u8]) -> RequestResult {
        self.rx.clear();
        self.socket.write_all(request)?;
        loop {
            if let Some((_, used)) =
                resp_codec::decode(&self.rx, self.version, Limits::default()).map_err(mismatch)?
            {
                if used != self.rx.len() {
                    return Err(mismatch("unexpected additional TCP response"));
                }
                return Ok(self.rx.clone());
            }
            let mut bytes = [0; 4096];
            let count = match self.socket.read(&mut bytes) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.rx.extend_from_slice(&bytes[..count]);
        }
    }
}

struct ProcessClock {
    #[cfg(target_os = "linux")]
    clock: libc::clockid_t,
}

impl ProcessClock {
    fn for_pid(pid: u32) -> io::Result<Option<Self>> {
        #[cfg(target_os = "linux")]
        {
            let pid = libc::pid_t::try_from(pid).map_err(invalid)?;
            let mut clock = 0;
            // SAFETY: clock points to an initialized, writable clockid_t.
            let code = unsafe { libc::clock_getcpuclockid(pid, &mut clock) };
            if code != 0 {
                return Err(io::Error::from_raw_os_error(code));
            }
            Ok(Some(Self { clock }))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = pid;
            Ok(None)
        }
    }

    fn read(&self) -> io::Result<u64> {
        #[cfg(target_os = "linux")]
        {
            let mut value = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: value is a valid writable timespec; clock was obtained
            // from clock_getcpuclockid for the process checked by the driver.
            if unsafe { libc::clock_gettime(self.clock, &mut value) } != 0 {
                return Err(io::Error::last_os_error());
            }
            let seconds = u64::try_from(value.tv_sec).map_err(mismatch)?;
            let nanos = u64::try_from(value.tv_nsec).map_err(mismatch)?;
            seconds
                .checked_mul(1_000_000_000)
                .and_then(|seconds| seconds.checked_add(nanos))
                .ok_or_else(|| mismatch("process CPU clock overflow"))
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

fn cpu(clock: Option<&ProcessClock>) -> io::Result<Option<u64>> {
    clock.map(ProcessClock::read).transpose()
}

fn cpu_delta(before: Option<u64>, after: Option<u64>) -> io::Result<Option<u64>> {
    before
        .zip(after)
        .map(|(before, after)| {
            after
                .checked_sub(before)
                .ok_or_else(|| mismatch("process CPU clock moved backwards"))
        })
        .transpose()
}

fn process_start(pid: u32) -> io::Result<Option<u64>> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
        let tail = stat
            .rsplit_once(") ")
            .map(|(_, tail)| tail)
            .ok_or_else(|| mismatch("malformed /proc stat"))?;
        let ticks = tail
            .split_ascii_whitespace()
            .nth(19)
            .ok_or_else(|| mismatch("missing process starttime"))?
            .parse::<u64>()
            .map_err(mismatch)?;
        Ok(Some(ticks))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        Ok(None)
    }
}

fn memory(pid: u32) -> io::Result<Value> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))?;
        let field = |name: &str| -> io::Result<u64> {
            let line = text
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .ok_or_else(|| mismatch(format!("smaps_rollup lacks {name}")))?;
            let mut parts = line.split_ascii_whitespace();
            let value = parts
                .next()
                .ok_or_else(|| mismatch("missing memory value"))?
                .parse()
                .map_err(mismatch)?;
            if parts.next() != Some("kB") || parts.next().is_some() {
                return Err(mismatch("unexpected smaps_rollup units"));
            }
            Ok(value)
        };
        let status = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
        let threads: u64 = status
            .lines()
            .find_map(|line| line.strip_prefix("Threads:"))
            .ok_or_else(|| mismatch("missing Threads"))?
            .trim()
            .parse()
            .map_err(mismatch)?;
        Ok(json!({"rss_kib": field("Rss:")?, "pss_kib": field("Pss:")?, "threads": threads}))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        Ok(json!({"rss_kib": null, "pss_kib": null}))
    }
}

fn binary_payload(workload: &str) -> Option<Vec<u8>> {
    let bytes = match workload {
        "fcall_bytes_small" => 256,
        "fcall_bytes_large" => 64 * 1024,
        _ => return None,
    };
    // Every 256-byte block contains all byte values, including NUL and invalid
    // UTF-8. Generation happens during setup, outside all measured commands.
    Some((0..bytes).map(|index| (index * 73 + 19) as u8).collect())
}

fn expect_binary_reply(reply: &[u8], expected: &[u8]) -> io::Result<()> {
    match frame(reply)? {
        Frame::Array(values)
            if matches!(values.as_slice(), [Frame::Integer(length), Frame::Bulk(value)]
                if *length == expected.len() as i64 && *value == expected) =>
        {
            Ok(())
        }
        _ => Err(mismatch(
            "binary FCALL reply length or full payload mismatch",
        )),
    }
}

fn catalog_value(value: &Frame<'_>) -> bool {
    match value {
        Frame::Bulk(_) | Frame::Simple(_) | Frame::Integer(_) => true,
        Frame::Array(values) => values.iter().all(catalog_value),
        _ => false,
    }
}

fn catalog_entries(
    rows: &[Frame<'_>],
    parent: Option<&str>,
    entries: &mut BTreeMap<String, i64>,
) -> io::Result<()> {
    for value in rows {
        let Frame::Array(row) = value else {
            return Err(mismatch("COMMAND row is not an array"));
        };
        let [
            Frame::Bulk(display),
            Frame::Integer(arity),
            Frame::Array(flags),
            Frame::Integer(_),
            Frame::Integer(_),
            Frame::Integer(_),
            Frame::Array(categories),
            Frame::Array(tips),
            Frame::Array(specs),
            Frame::Array(children),
        ] = row.as_slice()
        else {
            return Err(mismatch(
                "COMMAND row does not contain all ten typed fields",
            ));
        };
        let display = std::str::from_utf8(display).map_err(mismatch)?;
        let name = display.to_ascii_lowercase();
        let family_valid = parent.map_or(!name.contains('|'), |parent| {
            name.strip_prefix(parent)
                .is_some_and(|suffix| suffix.starts_with('|') && suffix.len() > 1)
        });
        if name.is_empty()
            || !name.is_ascii()
            || *arity == 0
            || !family_valid
            || !flags
                .iter()
                .chain(categories)
                .all(|value| matches!(value, Frame::Simple(_)))
            || !tips.iter().all(|value| matches!(value, Frame::Bulk(_)))
            || !specs.iter().all(catalog_value)
            || entries.insert(name.clone(), *arity).is_some()
        {
            return Err(mismatch(
                "COMMAND row identity, fields, or family is invalid",
            ));
        }
        catalog_entries(children, Some(&name), entries)?;
    }
    Ok(())
}

fn prime_catalog(
    options: &Options,
    request: &mut impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Value> {
    if options.catalog_state == "as-is" {
        return Ok(Value::Null);
    }
    // Public native introspection constructs the rich OnceLock catalog. This
    // complete request/validation precedes prepare, cold, warmup and all steady
    // timing/CPU/RSS observations; the existing workloads are unchanged.
    let started = Instant::now();
    let reply = command(request, &[b"COMMAND"])?;
    let Frame::Array(rows) = frame(&reply)? else {
        return Err(mismatch("full COMMAND did not return a RESP2 array"));
    };
    let mut entries = BTreeMap::new();
    catalog_entries(&rows, None, &mut entries)?;
    let mut inventory = Sha1::new();
    for (name, arity) in &entries {
        inventory.update(name.as_bytes());
        inventory.update(b"\0");
        inventory.update(arity.to_string().as_bytes());
        inventory.update(b"\n");
    }
    let inventory_sha1 = format!("{:x}", inventory.finalize());
    // Frozen full-capability source inventory for the predeclared production
    // pair. Names are case-normalized because public module display names can
    // be uppercase. A partial or reduced-capability catalog must fail here.
    if rows.len() != 461
        || entries.len() != 693
        || inventory_sha1 != "326c3a7eb5eadcc8f8d4844da85fd9f16af088f1"
    {
        return Err(mismatch(
            "COMMAND inventory differs from the frozen full catalog",
        ));
    }
    expect_integer(
        &command(request, &[b"COMMAND", b"COUNT"])?,
        rows.len() as i64,
    )?;
    Ok(json!({
        "schema": "pr158.command-catalog-prime.v1",
        "verified": true,
        "requests": [["COMMAND"], ["COMMAND", "COUNT"]],
        "position": "before_prepare_cold_and_warmup",
        "top_level_commands": rows.len(),
        "total_rows_including_subcommands": entries.len(),
        "row_fields": 10,
        "inventory_sha1": inventory_sha1,
        "inventory_format": "sorted lowercase name + NUL + signed decimal arity + LF",
        "command_reply_bytes": reply.len(),
        "command_reply_sha1": format!("{:x}", Sha1::digest(&reply)),
        "command_count_verified": true,
        "preprocessing_seconds": started.elapsed().as_secs_f64(),
        "scope": "public COMMAND and COUNT plus validation; outside setup/cold/warmup/steady timing; parsed reply and inventory dropped before prepare; connection buffers and allocator may retain capacity"
    }))
}

fn prepare(
    options: &Options,
    request: &mut impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Vec<Vec<u8>>> {
    let initial: &[u8] = if options.workload == "get" {
        GET_VALUE
    } else {
        b"0"
    };
    expect_bytes(
        &command(request, &[b"SET", &options.key, initial])?,
        b"+OK\r\n",
    )?;
    let own = |args: &[&[u8]]| {
        args.iter()
            .map(|arg| arg.to_vec())
            .collect::<Vec<Vec<u8>>>()
    };
    if evalsha::shape(&options.workload).is_some() {
        return evalsha::prepare(options, request);
    }
    match options.workload.as_str() {
        "get" => Ok(own(&[b"GET", &options.key])),
        "eval_const" => Ok(own(&[b"EVAL", b"return 17", b"0"])),
        "eval_loop" => Ok(own(&[b"EVAL", LOOP.as_bytes(), b"0"])),
        "evalsha_loop" => {
            let digest = format!("{:x}", Sha1::digest(LOOP.as_bytes()));
            expect_bulk(
                &command(request, &[b"SCRIPT", b"LOAD", LOOP.as_bytes()])?,
                digest.as_bytes(),
            )?;
            Ok(own(&[b"EVALSHA", digest.as_bytes(), b"0"]))
        }
        name => {
            let body = match name {
                "fcall_const" | "fcall_catalog" => "return 17",
                "fcall_loop" => LOOP,
                "fcall_calls" => CALLS,
                "fcall_acl" => ACL,
                "fcall_bytes_small" | "fcall_bytes_large" => BYTES,
                "fcall_gc" => GC,
                _ => return Err(invalid("unknown function workload")),
            };
            let source = if name == "fcall_catalog" {
                let mut source = String::from("#!lua name=pr158_d_bench\n");
                for id in 0..CATALOG_FILLERS {
                    source.push_str(&format!(
                        "redis.register_function('pr158_d_filler_{id}',function(keys,args) return {id} end)\n"
                    ));
                }
                source.push_str(&format!(
                    "redis.register_function('pr158_d_run',function(keys,args) {body} end)"
                ));
                source
            } else {
                format!(
                    "#!lua name=pr158_d_bench\nredis.register_function('pr158_d_run',function(keys,args) {body} end)"
                )
            };
            expect_bulk(
                &command(
                    request,
                    &[b"FUNCTION", b"LOAD", b"REPLACE", source.as_bytes()],
                )?,
                LIBRARY,
            )?;
            if let Some(payload) = binary_payload(name) {
                let mut args = own(&[b"FCALL", FUNCTION, b"1", &options.key]);
                args.push(payload);
                Ok(args)
            } else if matches!(name, "fcall_calls" | "fcall_acl") {
                Ok(own(&[b"FCALL", FUNCTION, b"1", &options.key]))
            } else {
                Ok(own(&[b"FCALL", FUNCTION, b"0"]))
            }
        }
    }
}

fn validate(
    options: &Options,
    reply: &[u8],
    counter: &mut i64,
    payload: Option<&[u8]>,
) -> io::Result<()> {
    if evalsha::shape(&options.workload).is_some() {
        return evalsha::validate(options, reply, counter);
    }
    let expected = match options.workload.as_str() {
        "get" => return expect_bulk(reply, GET_VALUE),
        "eval_const" | "fcall_const" | "fcall_catalog" => 17,
        "eval_loop" | "evalsha_loop" | "fcall_loop" => LOOP_SUM,
        "fcall_gc" => GC_SUM,
        "fcall_acl" => 32,
        "fcall_bytes_small" | "fcall_bytes_large" => {
            return expect_binary_reply(
                reply,
                payload.ok_or_else(|| mismatch("missing binary request payload"))?,
            );
        }
        "fcall_calls" => counter
            .checked_add(32)
            .ok_or_else(|| mismatch("counter overflow"))?,
        _ => return Err(invalid("unknown workload")),
    };
    expect_integer(reply, expected)?;
    if options.workload == "fcall_calls" {
        *counter = expected;
    }
    Ok(())
}

fn measure(
    options: &Options,
    mut request: impl FnMut(&[&[u8]], &[u8]) -> RequestResult,
) -> io::Result<Value> {
    let driver_pid = std::process::id();
    let target_pid = if options.path == "tcp" {
        options.pid.unwrap()
    } else {
        driver_pid
    };
    let identity = process_start(target_pid)?;
    let target_clock = ProcessClock::for_pid(target_pid)?;
    let driver_clock = ProcessClock::for_pid(driver_pid)?;
    let catalog_prime = prime_catalog(options, &mut request)?;
    let before_prepare = completion::snapshot(
        target_pid,
        driver_pid,
        target_clock.as_ref(),
        driver_clock.as_ref(),
    )?;
    let setup_started = Instant::now();
    let command = prepare(options, &mut request)?;
    let args: Vec<_> = command.iter().map(Vec::as_slice).collect();
    let encoded = wire(&args)?;
    let payload = if matches!(
        options.workload.as_str(),
        "fcall_bytes_small" | "fcall_bytes_large"
    ) {
        Some(args[4])
    } else {
        None
    };
    let setup_seconds = setup_started.elapsed().as_secs_f64();
    let after_prepare = completion::snapshot(
        target_pid,
        driver_pid,
        target_clock.as_ref(),
        driver_clock.as_ref(),
    )?;
    let mut counter = 0;
    let cold_start = Instant::now();
    let cold_reply = request(&args, &encoded)?;
    let cold_ns = cold_start.elapsed().as_nanos() as u64;
    validate(options, &cold_reply, &mut counter, payload)?;
    drop(cold_reply);
    let after_cold = completion::snapshot(
        target_pid,
        driver_pid,
        target_clock.as_ref(),
        driver_clock.as_ref(),
    )?;
    let warmup_started = Instant::now();
    for _ in 0..options.warmup_samples {
        let reply = request(&args, &encoded)?;
        validate(options, &reply, &mut counter, payload)?;
    }
    let warmup_seconds = warmup_started.elapsed().as_secs_f64();
    let mut samples = Vec::with_capacity(options.min_samples.clamp(4096, 1_000_000));
    let memory_before = memory(target_pid)?;
    let driver_memory_before = if target_pid == driver_pid {
        memory_before.clone()
    } else {
        memory(driver_pid)?
    };
    let target_before = cpu(target_clock.as_ref())?;
    let driver_before = if target_pid == driver_pid {
        target_before
    } else {
        cpu(driver_clock.as_ref())?
    };
    let started = Instant::now();
    while started.elapsed() < options.seconds || samples.len() < options.min_samples {
        let begin = Instant::now();
        let reply = request(&args, &encoded)?;
        let elapsed = begin.elapsed().as_nanos() as u64;
        validate(options, &reply, &mut counter, payload)?;
        samples.push(elapsed);
    }
    let seconds = started.elapsed().as_secs_f64();
    let target_after = cpu(target_clock.as_ref())?;
    let driver_after = if target_pid == driver_pid {
        target_after
    } else {
        cpu(driver_clock.as_ref())?
    };
    let target_cpu = cpu_delta(target_before, target_after)?;
    let driver_cpu = cpu_delta(driver_before, driver_after)?;
    let memory_after = memory(target_pid)?;
    let driver_memory_after = if target_pid == driver_pid {
        memory_after.clone()
    } else {
        memory(driver_pid)?
    };
    if process_start(target_pid)? != identity {
        return Err(mismatch("target PID was reused during measurement"));
    }
    let terminal = if let Some(payload) = payload {
        payload.to_vec()
    } else if options.workload == "get" {
        GET_VALUE.to_vec()
    } else {
        counter.to_string().into_bytes()
    };
    expect_bulk(
        &request(&[b"GET", &options.key], &wire(&[b"GET", &options.key])?)?,
        &terminal,
    )?;
    let count = samples.len();
    let sample_storage_bytes = samples.capacity() * std::mem::size_of::<u64>();
    samples.sort_unstable();
    // All timing, CPU and RSS/PSS observations above are complete. Group exact
    // nanosecond values only now; do not bin, hash, sample or truncate the tail.
    let histogram: Vec<[u64; 2]> = samples
        .chunk_by(|left, right| left == right)
        .map(|values| [values[0], values.len() as u64])
        .collect();
    // Nearest-rank quantiles over every measured command, with no dropped tail.
    let percentile = |p: usize| samples[(count * p).div_ceil(100).saturating_sub(1)];
    let mut result = json!({
        "schema": SCHEMA,
        "status": "ok",
        "label": options.label,
        "path": options.path,
        "mode": options.mode,
        "mode_verified": options.path == "embedded",
        "mode_source": if options.path == "embedded" { "constructed native store" } else { "caller-declared external server; not inferred from INFO" },
        "workload": options.workload,
        "catalog_state": options.catalog_state,
        "catalog_prime": catalog_prime,
        "embedded_api": if options.path == "embedded" { Some(options.embedded_api.as_str()) } else { None },
        "protocol": "RESP2",
        "connections": 1,
        "pipeline": 1,
        "shards": if options.path == "embedded" { Some(options.shards) } else { None },
        "driver_pid": driver_pid,
        "target_pid": target_pid,
        "target_start_ticks": identity,
        "tcp_pid_verified_by_info": options.path == "tcp",
        "addr": options.addr,
        "requested_seconds": options.seconds.as_secs_f64(),
        "requested_min_samples": options.min_samples,
        "setup_seconds": setup_seconds,
        "lifecycle": {"before_prepare": before_prepare, "after_prepare": after_prepare, "after_cold": after_cold,
            "scope": "snapshots outside phase timers; first EVAL is cold, FCALL load and EVALSHA SCRIPT LOAD are prepare; construction reported separately"},
        "cold_samples": 1,
        "cold_command_ns": cold_ns,
        "warmup_samples": options.warmup_samples,
        "warmup_seconds": warmup_seconds,
        "seconds": seconds,
        "samples": count,
        "p99_report_min_samples": 10000,
        "p99_sample_count_gate": count >= 10000,
        "p99_sampling_scope": if count < 10000 { "observed P99 only: sample-count reporting floor unmet" } else { "sample-count reporting floor met; this alone does not establish stable P99" },
        "commands_per_second": count as f64 / seconds,
        "p50_us": percentile(50) as f64 / 1000.0,
        "p99_us": percentile(99) as f64 / 1000.0,
        "max_us": samples[count - 1] as f64 / 1000.0,
        "cpu_ns_per_op": target_cpu.map(|value| value as f64 / count as f64),
        "driver_cpu_ns_per_op": driver_cpu.map(|value| value as f64 / count as f64),
        "target_cpu_ns": target_cpu,
        "driver_cpu_ns": driver_cpu,
        "process_cpu_samples_ns": {
            "target_before": target_before,
            "target_after": target_after,
            "driver_before": driver_before,
            "driver_after": driver_after
        },
        "cpu_source": if cfg!(target_os = "linux") { "clock_getcpuclockid/clock_gettime" } else { "unavailable on this target" },
        "memory_source": if cfg!(target_os = "linux") { "/proc/PID/smaps_rollup" } else { "unavailable on this target" },
        "memory_before": memory_before,
        "memory_after": memory_after,
        "driver_memory_before": driver_memory_before,
        "driver_memory_after": driver_memory_after,
        "latency_sample_capacity_bytes": sample_storage_bytes,
        "latency_sample_capacity_scope": "raw Vec<u64> backing capacity only; not total driver allocation or RSS; excludes allocator overhead, request/reply buffers, other driver state and post-measurement histogram/JSON",
        "latency_histogram_ns_count": histogram,
        "latency_histogram_format": "ascending [exact nanoseconds, count] pairs; includes every measured sample and the complete tail",
        "latency_quantile_method": "nearest rank: index ceil(sample_count * percentile / 100) - 1",
        "postprocessing_scope": "sorting, histogram construction and JSON encoding occur after all timing, process CPU and RSS/PSS observations",
        "latency_scope": "one acknowledged command including transport/API and reply framing; excludes response validation; no pipelining",
        "throughput_scope": "measured loop including every reply validation and sample recording; excludes setup/cold/warmup/final GET/sorting",
        "cpu_scope": if options.path == "tcp" { "target is external server process; driver is reported separately" } else { "target and driver are the same complete embedded process, including validation and sample recording" },
        "internal_incr_per_command": if options.workload == "fcall_calls" { 32 } else { 0 },
        "internal_acl_checks_per_command": if options.workload == "fcall_acl" { 32 } else { 0 },
        "binary_payload_bytes": payload.map_or(0, <[u8]>::len),
        "binary_payload_pattern": if payload.is_some() { Some("byte[i] = (i * 73 + 19) mod 256") } else { None },
        "binary_reply_verification": if payload.is_some() { Some("every complete FCALL returns [length, payload]; both length and all bytes compared") } else { None },
        "internal_set_get_per_command": if payload.is_some() { 1 } else { 0 },
        "loop_iterations": if options.workload.ends_with("loop") { 10000 } else { 0 },
        "validated_measured_commands": count,
        "validated_cold_commands": 1,
        "validated_warmup_commands": options.warmup_samples,
        "all_replies_verified": true,
        "final_state_verified": true,
        "final_value": std::str::from_utf8(&terminal).ok(),
        "final_value_bytes": terminal.len(),
        "final_value_sha1": format!("{:x}", Sha1::digest(&terminal)),
        "native_final_value_verified": null,
        "native_reopen_value_verified": null,
        "reopen_verified": null,
        "reopen_scope": "not performed for Memory or externally owned TCP server",
        "data_directory": null,
        "driver_version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH
    });
    if let Some(proof) = evalsha::proof(&options.workload) {
        result["evalsha_identity"] = proof;
        result["internal_incr_per_command"] =
            json!(usize::from(options.workload == "evalsha_write_128"));
    }
    if options.workload == "fcall_catalog" {
        result["catalog_functions"] = json!(CATALOG_FILLERS + 1);
        result["target_index"] = json!(CATALOG_FILLERS);
    }
    Ok(result)
}

fn embedded(options: &Options, runtime: &EmbeddedCommands<'_>) -> io::Result<Value> {
    let mut connection = runtime.connect(RespVersion::Resp2);
    measure(options, |args, encoded| {
        if options.embedded_api == "request" {
            connection.request(encoded)
        } else {
            connection.command(args)
        }
    })
}

struct Directory(PathBuf);

impl Directory {
    fn new(root: &std::path::Path) -> io::Result<Self> {
        std::fs::create_dir_all(root)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let directory = root.join(format!("nazo-lua-path-{}-{stamp}", std::process::id()));
        // create_dir must succeed: never remove a pre-existing caller directory.
        std::fs::create_dir(&directory)?;
        Ok(Self(directory))
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn expected_terminal(options: &Options, report: &Value) -> io::Result<Vec<u8>> {
    let expected = match binary_payload(&options.workload) {
        Some(payload) => payload,
        None => report["final_value"]
            .as_str()
            .ok_or_else(|| mismatch("missing final value in report"))?
            .as_bytes()
            .to_vec(),
    };
    if report["final_value_bytes"].as_u64() != Some(expected.len() as u64)
        || report["final_value_sha1"].as_str()
            != Some(format!("{:x}", Sha1::digest(&expected)).as_str())
    {
        return Err(mismatch("terminal value identity differs from report"));
    }
    Ok(expected)
}

fn verify_native(
    options: &Options,
    report: &mut Value,
    stage: &str,
    read: impl FnOnce(&[u8]) -> io::Result<Option<Vec<u8>>>,
) -> io::Result<()> {
    // Only new binary workloads extend the existing benchmark's checks.
    if !matches!(
        options.workload.as_str(),
        "fcall_bytes_small" | "fcall_bytes_large"
    ) {
        return Ok(());
    }
    let expected = expected_terminal(options, report)?;
    let actual = DatabaseId(0).with_key(&options.key, read)?;
    if actual.as_deref() != Some(expected.as_slice()) {
        return Err(mismatch(
            "direct native bytes differ from the acknowledged FCALL value",
        ));
    }
    report[stage] = json!(true);
    Ok(())
}

fn verify_reopen(
    options: &Options,
    runtime: &EmbeddedCommands<'_>,
    report: &mut Value,
    directory: &std::path::Path,
) -> io::Result<()> {
    let expected = expected_terminal(options, report)?;
    expect_bulk(
        &runtime
            .connect(RespVersion::Resp2)
            .command(&[b"GET", &options.key])?,
        &expected,
    )?;
    report["reopen_verified"] = json!(true);
    report["reopen_scope"] = json!(
        "normal close and native-store reopen; acknowledged terminal value checked; no crash or power-loss inference"
    );
    report["data_directory"] = json!(directory);
    Ok(())
}

fn run(options: &Options) -> io::Result<Value> {
    if demand::recognized(&options.workload) {
        return demand::run(options);
    }
    if cache::recognized(&options.workload) {
        return cache::run(options);
    }
    if options.workload == "get_with_lua" {
        return completion::run(options);
    }
    if options.path == "tcp" {
        let mut tcp = Tcp::connect(options)?;
        return measure(options, |_, encoded| tcp.request(encoded));
    }
    match options.mode.as_str() {
        "memory" => {
            let store = ByteStore::new(options.shards);
            let mut report = embedded(options, &EmbeddedCommands::memory(&store))?;
            verify_native(options, &mut report, "native_final_value_verified", |key| {
                Ok(store.read(key, |value| value.map(<[u8]>::to_vec)))
            })?;
            Ok(report)
        }
        "write" => {
            let directory = Directory::new(&options.data_root)?;
            let mut report = {
                let store =
                    PersistentStore::<false>::open_with_shards(&directory.0, options.shards)?;
                let mut report = embedded(options, &EmbeddedCommands::write(&store))?;
                verify_native(options, &mut report, "native_final_value_verified", |key| {
                    store.read(key, |value| value.map(<[u8]>::to_vec))
                })?;
                report
            };
            let reopened =
                PersistentStore::<false>::open_with_shards(&directory.0, options.shards)?;
            verify_reopen(
                options,
                &EmbeddedCommands::write(&reopened),
                &mut report,
                &directory.0,
            )?;
            verify_native(
                options,
                &mut report,
                "native_reopen_value_verified",
                |key| reopened.read(key, |value| value.map(<[u8]>::to_vec)),
            )?;
            Ok(report)
        }
        "sync" => {
            let directory = Directory::new(&options.data_root)?;
            let mut report = {
                let store =
                    PersistentStore::<true>::open_with_shards(&directory.0, options.shards)?;
                let mut report = embedded(options, &EmbeddedCommands::sync(&store))?;
                verify_native(options, &mut report, "native_final_value_verified", |key| {
                    store.read(key, |value| value.map(<[u8]>::to_vec))
                })?;
                report
            };
            let reopened = PersistentStore::<true>::open_with_shards(&directory.0, options.shards)?;
            verify_reopen(
                options,
                &EmbeddedCommands::sync(&reopened),
                &mut report,
                &directory.0,
            )?;
            verify_native(
                options,
                &mut report,
                "native_reopen_value_verified",
                |key| reopened.read(key, |value| value.map(<[u8]>::to_vec)),
            )?;
            Ok(report)
        }
        _ => Err(invalid("unknown storage mode")),
    }
}

fn main() {
    match Options::parse().and_then(|options| run(&options)) {
        Ok(report) => println!("{report}"),
        Err(error) => {
            println!(
                "{}",
                json!({"schema": SCHEMA, "status": "error", "error": error.to_string()})
            );
            std::process::exit(1);
        }
    }
}
