//! Versioned full-path Lua workload. See PLAN.md for measurement boundaries.
#[cfg(embedded_commands)]
use nazo_state::{ByteStore, DurableStore, FixedClock, WriteStore};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const VERSION: &str = "pr158-lua-recovery-r1";
const WRITE_SCRIPT: &[u8] = include_bytes!("write_read.lua");
const READ_SCRIPT: &[u8] = include_bytes!("read.lua");
const SET_VALUE_SCRIPT: &[u8] = include_bytes!("set_value.lua");
const COMPUTE_SCRIPT: &[u8] = include_bytes!("compute.lua");
const LIBRARY: &[u8] = include_bytes!("library.lua");
const WRITE_SHA: &[u8] = b"57be1f7213b0dae4d6e8109e25fed028b568196d";
const READ_SHA: &[u8] = b"962ef7ffbffdbf52cf57ecc425495323212f835c";
const SET_VALUE_SHA: &[u8] = b"99e9ba465eb84a71045a2da8a170839e1dd419f1";
const COMPUTE_SHA: &[u8] = b"a0ebae2df7f535e15ebda72ba54fe22c2936486e";
const MAX_ARGV: usize = 512;

// The original pr158_performance histogram algorithm, unchanged.
struct Latencies {
    bins: Vec<u64>,
    batches: u64,
}
impl Latencies {
    fn new() -> Self {
        let mut bins = vec![u64::MAX; 64 * 1024];
        std::hint::black_box(&bins);
        bins.fill(0);
        Self { bins, batches: 0 }
    }
    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.batches += 1;
    }
    fn percentile_us(&self, percent: u64) -> f64 {
        let mut rank = (self.batches * percent).div_ceil(100);
        for (i, count) in self.bins.iter().enumerate() {
            if rank <= *count {
                let shift = (i / 1024).saturating_sub(1);
                let base = (i - shift * 1024) as u64;
                return ((base << shift) | ((1_u64 << shift) - 1)) as f64 / 1000.0;
            }
            rank -= count;
        }
        unreachable!()
    }
    fn write(&self, path: &str) -> io::Result<()> {
        let mut hist = Vec::new();
        for (bin, count) in self.bins.iter().enumerate() {
            if *count == 0 {
                continue;
            }
            let shift = (bin / 1024).saturating_sub(1);
            let base = (bin - shift * 1024) as u64;
            let ns = (base << shift) | ((1_u64 << shift) - 1);
            writeln!(&mut hist, "{ns} {count}")?;
        }
        std::fs::write(path, hist)
    }
}

fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{}\"}}", phase);
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn setting(name: &str, default: usize) -> io::Result<usize> {
    match std::env::var(name) {
        Ok(value) => value.parse().map_err(|_| invalid(name)),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(invalid(name)),
    }
}
fn nanos(start: Instant) -> u64 {
    start.elapsed().as_nanos().try_into().unwrap_or(u64::MAX)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Kv,
    Eval,
    Evalsha,
    Fcall,
}
impl Method {
    fn parse(name: &str) -> io::Result<Self> {
        match name {
            "kv" => Ok(Self::Kv),
            "eval" => Ok(Self::Eval),
            "evalsha" => Ok(Self::Evalsha),
            "fcall" => Ok(Self::Fcall),
            _ => Err(invalid("unknown method")),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Workload {
    Read,
    WriteRead,
    SetValue,
    Compute,
}
impl Workload {
    fn parse(name: &str) -> io::Result<Self> {
        match name {
            "read" => Ok(Self::Read),
            "write_read" => Ok(Self::WriteRead),
            "set_value" => Ok(Self::SetValue),
            "compute" => Ok(Self::Compute),
            _ => Err(invalid("unknown workload")),
        }
    }
    fn writes(self) -> bool {
        matches!(self, Self::WriteRead | Self::SetValue)
    }
    fn script(self) -> &'static [u8] {
        match self {
            Self::Read => READ_SCRIPT,
            Self::WriteRead => WRITE_SCRIPT,
            Self::SetValue => SET_VALUE_SCRIPT,
            Self::Compute => COMPUTE_SCRIPT,
        }
    }
    fn sha(self) -> &'static [u8] {
        match self {
            Self::Read => READ_SHA,
            Self::WriteRead => WRITE_SHA,
            Self::SetValue => SET_VALUE_SHA,
            Self::Compute => COMPUTE_SHA,
        }
    }
    fn function(self) -> &'static [u8] {
        match self {
            Self::Read => b"pr158_lua_recovery_r1_read",
            Self::WriteRead => b"pr158_lua_recovery_r1_write",
            Self::SetValue => b"pr158_lua_recovery_r1_set_value",
            Self::Compute => b"pr158_lua_recovery_r1_compute",
        }
    }
    fn bridge_calls(self) -> u64 {
        match self {
            Self::Compute => 0,
            Self::Read | Self::SetValue => 1,
            Self::WriteRead => 2,
        }
    }
}
struct Settings {
    method: Method,
    workload: Workload,
    write: bool,
    pipeline: usize,
    keys: Vec<Vec<u8>>,
    values: [Vec<u8>; 2],
    leader: bool,
}
impl Settings {
    fn new(method: &str, workload: &str) -> io::Result<Self> {
        let count = setting("KEYS", 1)?;
        let width = setting("VALUE_BYTES", 32)?;
        let pipeline = setting("PIPELINE", 1)?;
        if count == 0
            || count > 128
            || width == 0
            || width > 1024 * 1024
            || pipeline == 0
            || pipeline > 256
        {
            return Err(invalid(
                "recovery r1 requires 1..128 keys, 1..1MiB values, and 1..256 pipeline",
            ));
        }
        if count
            .checked_mul(width)
            .and_then(|n| n.checked_mul(pipeline))
            .is_none_or(|n| n > 16 * 1024 * 1024)
        {
            return Err(invalid(
                "recovery r1 prepared payload limit is 16MiB per batch",
            ));
        }
        let workload = Workload::parse(workload)?;
        let method = Method::parse(method)?;
        if matches!(workload, Workload::SetValue | Workload::Compute) && count != 1 {
            return Err(invalid("set_value and compute use one prepared state key"));
        }
        if method == Method::Kv && matches!(workload, Workload::SetValue | Workload::Compute) {
            return Err(invalid("set_value and compute require a Lua method"));
        }
        let write = workload.writes();
        let owner = std::env::var("OWNER").unwrap_or_default();
        let key_width = setting("KEY_BYTES", 16)?;
        if key_width > 4096 || owner.len() > 128 {
            return Err(invalid("recovery r1 key shape limit exceeded"));
        }
        let keys = (0..count)
            .map(|i| {
                let mut key = format!("{owner}k{i:07}").into_bytes();
                key.resize(key_width.max(key.len()), b'k');
                key
            })
            .collect();
        let x: Vec<u8> = (0..width).map(|i| ((i % 251 + 17) % 256) as u8).collect();
        let y = x.iter().map(|byte| byte ^ 0x5a).collect();
        Ok(Self {
            method,
            workload,
            write,
            pipeline,
            keys,
            values: [x, y],
            leader: setting("LEADER", 1)? != 0,
        })
    }
    fn final_value(&self, phase: usize) -> usize {
        // Cold write ends at y. Warm work starts x,y,x,y... and has a two-batch cycle.
        usize::from(self.write && (phase * self.pipeline).is_multiple_of(2))
    }
}

#[derive(Default)]
struct Batch {
    req: Vec<u8>,
    rep: Vec<u8>,
    commands: u64,
    #[cfg(embedded_commands)]
    frames: Vec<(Vec<Vec<u8>>, std::ops::Range<usize>, std::ops::Range<usize>)>,
}
fn bulk(out: &mut Vec<u8>, value: &[u8]) {
    write!(out, "${}\r\n", value.len()).unwrap();
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}
impl Batch {
    fn add(&mut self, argv: Vec<Vec<u8>>, reply: &[u8]) {
        assert!(argv.len() <= MAX_ARGV);
        #[cfg(embedded_commands)]
        let request_start = self.req.len();
        #[cfg(embedded_commands)]
        let reply_start = self.rep.len();
        write!(&mut self.req, "*{}\r\n", argv.len()).unwrap();
        for argument in &argv {
            bulk(&mut self.req, argument);
        }
        self.rep.extend_from_slice(reply);
        self.commands += 1;
        #[cfg(embedded_commands)]
        self.frames.push((
            argv,
            request_start..self.req.len(),
            reply_start..self.rep.len(),
        ));
    }
}
fn array(s: &Settings, value: usize) -> Vec<u8> {
    let mut reply = Vec::new();
    write!(&mut reply, "*{}\r\n", s.keys.len()).unwrap();
    for _ in &s.keys {
        bulk(&mut reply, &s.values[value]);
    }
    reply
}
fn set(batch: &mut Batch, s: &Settings, value: usize) {
    let mut argv = vec![b"MSET".to_vec()];
    for key in &s.keys {
        argv.push(key.clone());
        argv.push(s.values[value].clone());
    }
    batch.add(argv, b"+OK\r\n");
}
fn get(batch: &mut Batch, s: &Settings, value: usize) {
    let mut argv = vec![b"MGET".to_vec()];
    argv.extend(s.keys.iter().cloned());
    batch.add(argv, &array(s, value));
}
fn unit(batch: &mut Batch, s: &Settings, method: Method, workload: Workload, value: usize) {
    if method == Method::Kv {
        if workload.writes() {
            set(batch, s, value);
        }
        get(batch, s, value);
        return;
    }
    let mut argv = match method {
        Method::Eval => vec![b"EVAL".to_vec(), workload.script().to_vec()],
        Method::Evalsha => vec![b"EVALSHA".to_vec(), workload.sha().to_vec()],
        Method::Fcall => vec![b"FCALL".to_vec(), workload.function().to_vec()],
        Method::Kv => unreachable!(),
    };
    if workload == Workload::Compute {
        // Ordinary setup/terminal verification still use the prepared key, but
        // the Lua invocation receives no keys/arguments and makes no bridge call.
        argv.push(b"0".to_vec());
        batch.add(argv, b":5050\r\n");
        return;
    }
    argv.push(s.keys.len().to_string().into_bytes());
    argv.extend(s.keys.iter().cloned());
    if workload.writes() {
        argv.extend((0..s.keys.len()).map(|_| s.values[value].clone()));
    }
    let reply = if workload == Workload::SetValue {
        let mut reply = Vec::new();
        bulk(&mut reply, &s.values[value]);
        reply
    } else {
        array(s, value)
    };
    batch.add(argv, &reply);
}
struct Plan {
    setup: Batch,
    preparation: Batch,
    fence: Batch,
    first: Batch,
    work: [Batch; 2],
    check: [Batch; 2],
    function_check: [Batch; 2],
}
impl Plan {
    fn new(s: &Settings) -> Self {
        let mut setup = Batch::default();
        set(&mut setup, s, 0);
        get(&mut setup, s, 0);
        let mut preparation = Batch::default();
        if s.leader {
            if s.method == Method::Evalsha {
                let mut reply = Vec::new();
                bulk(&mut reply, s.workload.sha());
                preparation.add(
                    vec![
                        b"SCRIPT".to_vec(),
                        b"LOAD".to_vec(),
                        s.workload.script().to_vec(),
                    ],
                    &reply,
                );
            } else if s.method == Method::Fcall {
                let mut reply = Vec::new();
                bulk(&mut reply, b"pr158_lua_recovery_r1");
                preparation.add(
                    vec![b"FUNCTION".to_vec(), b"LOAD".to_vec(), LIBRARY.to_vec()],
                    &reply,
                );
            }
        }
        let mut fence = Batch::default();
        fence.add(vec![b"PING".to_vec()], b"+PONG\r\n");
        let mut first = Batch::default();
        unit(&mut first, s, s.method, s.workload, usize::from(s.write));
        let work = std::array::from_fn(|phase| {
            let mut batch = Batch::default();
            for i in 0..s.pipeline {
                let value = usize::from(s.write && !(phase * s.pipeline + i).is_multiple_of(2));
                unit(&mut batch, s, s.method, s.workload, value);
            }
            batch
        });
        let check = std::array::from_fn(|value| {
            let mut batch = Batch::default();
            get(&mut batch, s, value);
            batch
        });
        let function_check = std::array::from_fn(|value| {
            let mut batch = Batch::default();
            unit(&mut batch, s, Method::Fcall, Workload::Read, value);
            batch
        });
        Self {
            setup,
            preparation,
            fence,
            first,
            work,
            check,
            function_check,
        }
    }
    fn maximum_reply(&self) -> usize {
        [
            &self.setup,
            &self.preparation,
            &self.fence,
            &self.first,
            &self.work[0],
            &self.work[1],
            &self.check[0],
            &self.check[1],
            &self.function_check[0],
            &self.function_check[1],
        ]
        .into_iter()
        .map(|b| b.rep.len())
        .max()
        .unwrap()
    }
}
fn same_reply(actual: &[u8], expected: &[u8]) -> io::Result<()> {
    if actual == expected {
        return Ok(());
    }
    let offset = actual
        .iter()
        .zip(expected)
        .position(|(a, b)| a != b)
        .unwrap_or(actual.len().min(expected.len()));
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "reply mismatch at {offset}; actual {} bytes, expected {} bytes",
            actual.len(),
            expected.len()
        ),
    ))
}
fn measure(
    s: &Settings,
    plan: &Plan,
    ms: u64,
    verify: Option<usize>,
    mut run: impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(phase) = verify {
        if phase > 1 {
            return Err(invalid("invalid terminal phase"));
        }
        let value = s.final_value(phase);
        run(&plan.check[value])?;
        if s.method == Method::Fcall {
            // No FUNCTION LOAD: the persisted definition must survive reopening.
            run(&plan.function_check[value])?;
            run(&plan.check[value])?;
        }
        println!("{{\"reopen_verified\":true}}");
        return Ok(());
    }
    let minimum = setting("MIN_BATCHES", 1000)? as u64;
    let cap = setting("BATCH_LIMIT", 10_000_000)? as u64;
    let byte_cap = setting("REQUEST_BYTE_LIMIT", usize::MAX)? as u64;
    let max_ms = setting("MAX_MS", 15000)? as u64;
    if ms == 0 || minimum == 0 || cap == 0 || max_ms < ms {
        return Err(invalid("invalid time or batch limits"));
    }
    run(&plan.setup)?;
    let mut samples = Latencies::new();
    barrier("prepare_ready")?;
    let preparation_ns = if plan.preparation.commands != 0 {
        let at = Instant::now();
        run(&plan.preparation)?;
        nanos(at)
    } else {
        0
    };
    let preparation_fence_ns = if plan.preparation.commands != 0 {
        let at = Instant::now();
        run(&plan.fence)?;
        nanos(at)
    } else {
        0
    };
    barrier("prepared")?;
    let at = Instant::now();
    run(&plan.first)?;
    let first_ns = nanos(at);
    let at = Instant::now();
    run(&plan.check[usize::from(s.write)])?;
    let first_verify_ns = nanos(at);
    barrier("first_measured")?;
    let mut phase = 0;
    for _ in 0..4 {
        run(&plan.work[phase])?;
        phase ^= 1;
    }
    run(&plan.check[s.final_value(phase)])?;
    barrier("ready")?;
    let target = Duration::from_millis(ms);
    let hard_limit = Duration::from_millis(max_ms);
    let mut request_bytes = 0_u64;
    let mut reply_bytes = 0_u64;
    let start = Instant::now();
    while (start.elapsed() < target || samples.batches < minimum)
        && start.elapsed() < hard_limit
        && samples.batches < cap
        && request_bytes.saturating_add(plan.work[phase].req.len() as u64) <= byte_cap
    {
        let batch = &plan.work[phase];
        let at = Instant::now();
        run(batch)?;
        samples.add(nanos(at));
        request_bytes += batch.req.len() as u64;
        reply_bytes += batch.rep.len() as u64;
        phase ^= 1;
    }
    let seconds = start.elapsed().as_secs_f64();
    if samples.batches == 0 {
        return Err(invalid("zero measured batches; increase common caps"));
    }
    barrier("measured")?;
    run(&plan.check[s.final_value(phase)])?;
    if let Ok(path) = std::env::var("HISTOGRAM") {
        samples.write(&path)?;
    }
    let units = samples.batches * s.pipeline as u64;
    let outer_commands = samples.batches * plan.work[0].commands;
    let bridge_calls = if s.method == Method::Kv {
        0
    } else {
        units * s.workload.bridge_calls()
    };
    println!(
        concat!(
            "{{\"version\":\"{}\",\"seconds\":{},\"batches\":{},\"units\":{},\"outer_commands\":{},\"bridge_calls\":{},\"phase\":{},",
            "\"p50_us\":{},\"p99_us\":{},\"units_per_second\":{},\"debug_assertions\":{},\"request_bytes\":{},\"reply_bytes\":{},",
            "\"minimum_batches_met\":{},\"time_target_met\":{},\"batch_cap_hit\":{},\"request_cap_hit\":{},\"hard_time_hit\":{},",
            "\"preparation_ns\":{},\"preparation_fence_ns\":{},\"preparation_commands\":{},\"preparation_request_bytes\":{},",
            "\"first_ns\":{},\"first_verify_ns\":{},\"first_outer_commands\":{},\"first_request_bytes\":{},\"first_reply_bytes\":{},",
            "\"final_state_verified\":true}}"
        ),
        VERSION,
        seconds,
        samples.batches,
        units,
        outer_commands,
        bridge_calls,
        phase,
        samples.percentile_us(50),
        samples.percentile_us(99),
        units as f64 / seconds,
        cfg!(debug_assertions),
        request_bytes,
        reply_bytes,
        samples.batches >= minimum,
        seconds >= target.as_secs_f64(),
        samples.batches >= cap,
        request_bytes.saturating_add(plan.work[phase].req.len() as u64) > byte_cap,
        seconds >= hard_limit.as_secs_f64(),
        preparation_ns,
        preparation_fence_ns,
        plan.preparation.commands,
        plan.preparation.req.len(),
        first_ns,
        first_verify_ns,
        plan.first.commands,
        plan.first.req.len(),
        plan.first.rep.len()
    );
    Ok(())
}
fn tcp(port: u16, s: &Settings, plan: &Plan, ms: u64, verify: Option<usize>) -> io::Result<()> {
    let mut socket = TcpStream::connect(("127.0.0.1", port))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(Duration::from_secs(30)))?;
    socket.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reply = vec![0_u8; plan.maximum_reply()];
    measure(s, plan, ms, verify, |batch| {
        socket.write_all(&batch.req)?;
        socket.read_exact(&mut reply[..batch.rep.len()])?;
        same_reply(&reply[..batch.rep.len()], &batch.rep)
    })
}
#[cfg(embedded_commands)]
fn commands(
    runtime: nazo_state_server::EmbeddedCommands<'_>,
    s: &Settings,
    plan: &Plan,
    ms: u64,
    verify: Option<usize>,
) -> io::Result<()> {
    let mut connection = runtime.connect(nazo_state_server::resp_codec::RespVersion::Resp2);
    let request = std::env::var("COMMAND_API").is_ok_and(|v| v == "request");
    measure(s, plan, ms, verify, |batch| {
        for (argv, frame, expected) in &batch.frames {
            let reply = if request {
                connection.request(&batch.req[frame.clone()])?
            } else {
                let mut refs: [&[u8]; MAX_ARGV] = [&[]; MAX_ARGV];
                for (to, arg) in refs.iter_mut().zip(argv) {
                    *to = arg;
                }
                connection.command(&refs[..argv.len()])?
            };
            same_reply(&reply, &batch.rep[expected.clone()])?;
        }
        Ok(())
    })
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    #[cfg(embedded_commands)]
    if a.get(1).is_some_and(|a| a == "shards") {
        println!("{}", nazo_state::default_shard_count());
        return Ok(());
    }
    if a.len() != 6 && a.len() != 7 {
        return Err(invalid(
            "usage: driver MODE TARGET METHOD WORKLOAD MS [VERIFY_PHASE]",
        ));
    }
    let s = Settings::new(&a[3], &a[4])?;
    let plan = Plan::new(&s);
    let ms = a[5].parse().map_err(|_| invalid("MS"))?;
    let verify = a
        .get(6)
        .map(|p| p.parse().map_err(|_| invalid("VERIFY_PHASE")))
        .transpose()?;
    #[cfg(embedded_commands)]
    {
        use nazo_state_server::EmbeddedCommands;
        let shards = nazo_state::default_shard_count();
        match a[1].as_str() {
            "memory" => {
                return commands(
                    EmbeddedCommands::memory(&ByteStore::new(shards)),
                    &s,
                    &plan,
                    ms,
                    verify,
                );
            }
            "write" => {
                return commands(
                    EmbeddedCommands::write(&WriteStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    &s,
                    &plan,
                    ms,
                    verify,
                );
            }
            "sync" => {
                return commands(
                    EmbeddedCommands::sync(&DurableStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    &s,
                    &plan,
                    ms,
                    verify,
                );
            }
            _ => {}
        }
    }
    if a[1] == "tcp" {
        return tcp(
            a[2].parse().map_err(|_| invalid("PORT"))?,
            &s,
            &plan,
            ms,
            verify,
        );
    }
    Err(invalid(
        "unsupported surface; no Native fallback is provided",
    ))
}


pub mod supplement {
    include!("supplement-body.rs");
}
