#[cfg(not(wire_only))]
use nazo_state::{
    ByteStore, DurableStore, FixedClock, WriteStore,
    native::{Native, NativeBackend},
};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::OnceLock,
    time::{Duration, Instant},
};

/// Nearest-rank upper bounds. Every latency under 2048 ns is exact.
/// For longer intervals, keep eleven significant bits (error < 1/1024).
/// Touch the entire fixed allocation before the RSS and CPU barriers.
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
}

fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{}\"}}", phase);
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).map_or(default, |s| s.parse().expect("integer setting"))
}
fn key_count() -> usize {
    setting("KEYS", 64)
}
fn pipeline() -> usize {
    setting("PIPELINE", 16)
}
fn resp_version() -> usize {
    static VERSION: OnceLock<usize> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let version = setting("RESP_VERSION", 2);
        assert!(matches!(version, 2 | 3), "RESP_VERSION must be 2 or 3");
        version
    })
}
fn mget_keys() -> usize {
    setting("MGET_KEYS", 1)
}
fn tracking_state() -> &'static str {
    static STATE: OnceLock<String> = OnceLock::new();
    STATE.get_or_init(|| {
        let state = std::env::var("TRACKING_STATE").unwrap_or_else(|_| "disabled".into());
        assert!(
            matches!(state.as_str(), "disabled" | "none" | "peer" | "self"),
            "TRACKING_STATE must be disabled, none, peer or self"
        );
        state
    })
}


fn request_shape() -> &'static str {
    static SHAPE: OnceLock<String> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let shape = std::env::var("REQUEST_SHAPE").unwrap_or_else(|_| "ordinary".into());
        assert!(matches!(shape.as_str(), "ordinary" | "attribute" | "streamed" | "chunked" | "combo"), "invalid REQUEST_SHAPE");
        shape
    })
}
fn request_overhead(argc: usize) -> io::Result<usize> {
    let shape = request_shape();
    memory_add(&[
        if matches!(shape, "attribute" | "combo") { 64 } else { 0 },
        if matches!(shape, "streamed" | "combo") { 8 } else { 0 },
        if matches!(shape, "chunked" | "combo") { memory_mul(64, argc)? } else { 0 },
    ])
}
fn encode_request(out: &mut Vec<u8>, args: &[&[u8]]) {
    let shape = request_shape();
    if matches!(shape, "attribute" | "combo") {
        out.extend_from_slice(b"|1\r\n+source\r\n+session-c\r\n");
    }
    let streamed = matches!(shape, "streamed" | "combo");
    if streamed {
        out.extend_from_slice(b"*?\r\n");
    } else {
        write!(out, "*{}\r\n", args.len()).unwrap();
    }
    for value in args {
        if matches!(shape, "chunked" | "combo") {
            out.extend_from_slice(b"$?\r\n");
            let middle = value.len().div_ceil(2);
            for chunk in [&value[..middle], &value[middle..]] {
                if !chunk.is_empty() {
                    write!(out, ";{}\r\n", chunk.len()).unwrap();
                    out.extend_from_slice(chunk);
                    out.extend_from_slice(b"\r\n");
                }
            }
            out.extend_from_slice(b";0\r\n");
        } else {
            bulk(out, value);
        }
    }
    if streamed {
        out.extend_from_slice(b".\r\n");
    }
}
fn request_memory_guard(scenario: &str) -> io::Result<()> {
    if scenario == "mget" {
        return mget_memory_guard();
    }
    if !matches!(scenario, "get" | "set" | "mixed50") {
        return if request_shape() == "ordinary" { Ok(()) } else {
            Err(io::Error::other("extended request budget covers declared GET/SET/MIX50/MGET only"))
        };
    }
    let n = key_count();
    let q = pipeline();
    let value = setting("VALUE_BYTES", 32);
    let resident = setting("RESIDENT_KEYS", n);
    if n == 0 || q == 0 || value == 0 || !n.is_multiple_of(q) || resident < n {
        return Err(io::Error::other("invalid scalar request allocation geometry"));
    }
    let owner = std::env::var("OWNER").unwrap_or_default().len();
    let key_bytes = setting("KEY_BYTES", 8).max(memory_add(&[
        owner, 1, 7.max((resident - 1).to_string().len()),
    ])?);
    let frames = memory_add(&[memory_mul(8, n)?, 128])?;
    let frame_bound = memory_add(&[memory_mul(2, key_bytes)?, memory_mul(2, value)?, 512, request_overhead(3)?])?;
    let estimated = memory_add(&[1024 * 1024, memory_mul(4, memory_mul(frames, frame_bound)?)?])?;
    let budget = setting("MAX_DRIVER_BYTES", 256 * 1024 * 1024);
    if estimated > budget {
        return Err(io::Error::other(format!("request preparation estimate {estimated} bytes exceeds MAX_DRIVER_BYTES={budget}")));
    }
    Ok(())
}

fn memory_overflow() -> io::Error {
    io::Error::other("MGET driver allocation estimate overflows usize; reduce KEYS, PIPELINE or VALUE_BYTES")
}
fn memory_add(parts: &[usize]) -> io::Result<usize> {
    parts.iter().try_fold(0_usize, |total, n| {
        total.checked_add(*n).ok_or_else(memory_overflow)
    })
}
fn memory_mul(a: usize, b: usize) -> io::Result<usize> {
    a.checked_mul(b).ok_or_else(memory_overflow)
}
fn mget_memory_guard() -> io::Result<()> {
    let n = key_count();
    let q = pipeline();
    let width = mget_keys();
    let value = setting("VALUE_BYTES", 32);
    let resident = setting("RESIDENT_KEYS", n);
    if n == 0 || q == 0 || width == 0 || value == 0 || width > 512
        || !n.is_multiple_of(q) || resident < n
    {
        return Err(io::Error::other("invalid MGET keys, pipeline, value or resident-key geometry"));
    }
    let owner = std::env::var("OWNER").unwrap_or_default().len();
    let key_bytes = setting("KEY_BYTES", 8).max(memory_add(&[
        owner, 1, 7.max((resident - 1).to_string().len()),
    ])?);
    let reply = memory_add(&[value, value.to_string().len(), 5])?;
    let key_bulk = memory_add(&[key_bytes, key_bytes.to_string().len(), 5])?;
    let array = memory_add(&[width.to_string().len(), 3])?;
    let request_head = memory_add(&[memory_add(&[width, 1])?.to_string().len(), 3, 10])?;
    let request = memory_add(&[request_head, memory_mul(width, key_bulk)?])?;
    let response = memory_add(&[array, memory_mul(width, reply)?])?;
    let set_request = memory_add(&[13, key_bulk, reply])?;
    let get_request = memory_add(&[13, key_bulk])?;
    let groups = (n - 1) / width + 1;
    let stream = (resident - n).min(64);
    let check_request = memory_add(&[
        memory_mul(n, get_request)?, memory_mul(groups, request_head)?,
        memory_mul(n, key_bulk)?,
    ])?;
    let check_response = memory_add(&[
        memory_mul(memory_mul(2, n)?, reply)?, memory_mul(groups, array)?,
    ])?;
    let reply_buffer = memory_mul(q, response)?
        .max(check_response)
        .max(memory_mul(stream, reply)?);
    // Identical conservative formula in run.py. Charge all retained request /
    // expected frames, the final-check frames, receiving Vec, payload owners,
    // key copies and Op/tuple/Vec metadata before allocating any workload data.
    let metadata = memory_add(&[
        memory_mul(n, 32)?,
        memory_mul(memory_add(&[memory_mul(2, n / q)?, 2])?, 128)?,
        memory_mul(memory_add(&[memory_mul(3, n)?, groups, stream])?, 128)?,
        memory_mul(memory_add(&[memory_mul(n, width)?, n])?, 64)?,
        memory_mul(memory_add(&[memory_mul(n, width)?, memory_mul(3, n)?, stream])?, key_bytes)?,
    ])?;
    let raw = memory_add(&[
        memory_mul(n, value)?,
        memory_mul(n, memory_add(&[set_request, 5, request, response])?)?,
        check_request, check_response, reply_buffer, metadata,
        memory_mul(stream, memory_add(&[set_request, reply])?)?,
        if stream > 0 { value } else { 0 },
    ])?;
    // Four times the live payload estimate allows Vec capacity growth and old
    // allocations during reallocation; 1 MiB includes the 512 KiB histogram.
    // This is an allocation guard, not an exact process-RSS or allocator bound.
    let extension = memory_add(&[
        memory_mul(n, memory_add(&[request_overhead(3)?, request_overhead(memory_add(&[width, 1])?)?, request_overhead(2)?])?)?,
        memory_mul(groups, request_overhead(memory_add(&[width, 1])?)?)?,
        memory_mul(stream, request_overhead(3)?)?,
    ])?;
    let estimated = memory_add(&[1024 * 1024, memory_mul(4, memory_add(&[raw, extension])?)?])?;
    let budget = setting("MAX_DRIVER_BYTES", 256 * 1024 * 1024);
    if estimated > budget {
        return Err(io::Error::other(format!(
            "MGET driver allocation estimate {estimated} bytes exceeds MAX_DRIVER_BYTES={budget}; reduce KEYS, PIPELINE or VALUE_BYTES, or explicitly increase the driver budget"
        )));
    }
    Ok(())
}

fn mget_value(i: usize) -> &'static [u8] {
    static VALUES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    &VALUES.get_or_init(|| {
        let bytes = setting("VALUE_BYTES", 32);
        assert!(
            bytes >= 8 || (key_count() as u128) <= (1_u128 << (bytes * 8)),
            "VALUE_BYTES must distinguish every active MGET key"
        );
        (0..key_count())
            .map(|i| {
                let mut value = vec![b'x'; bytes];
                let id = (i as u64).to_le_bytes();
                let n = value.len().min(id.len());
                value[..n].copy_from_slice(&id[..n]);
                value
            })
            .collect()
    })[i]
}
fn x() -> &'static [u8] {
    static X: OnceLock<Vec<u8>> = OnceLock::new();
    X.get_or_init(|| vec![b'x'; setting("VALUE_BYTES", 32)])
}
fn y() -> &'static [u8] {
    static Y: OnceLock<Vec<u8>> = OnceLock::new();
    Y.get_or_init(|| vec![b'y'; setting("VALUE_BYTES", 32)])
}
fn list_key() -> &'static [u8] {
    static K: OnceLock<Vec<u8>> = OnceLock::new();
    K.get_or_init(|| format!("{}benchkey", std::env::var("OWNER").unwrap_or_default()).into_bytes())
}
fn val(i: usize) -> &'static [u8] {
    if i % 7 == 0 || i % 7 == 1 || i % 7 == 3 {
        y()
    } else {
        x()
    }
}
#[derive(Default)]
struct Batch {
    req: Vec<u8>,
    rep: Vec<u8>,
    ops: Vec<Op>,
    // Individual frames and argv are prepared before timing for command/request API controls.
    #[cfg(embedded_commands)]
    frames: Vec<(Vec<Vec<u8>>, std::ops::Range<usize>, std::ops::Range<usize>)>,
}
enum Op {
    Push(bool, Vec<&'static [u8]>, usize),
    Pop(&'static [u8]),
    Del,
    Set(Vec<u8>, &'static [u8]),
    Get(Vec<u8>, &'static [u8]),
    MGet(Vec<(Vec<u8>, &'static [u8])>),
    Nx(Vec<u8>, &'static [u8], bool),
    HSet(Vec<u8>, &'static [u8], usize),
    HGet(Vec<u8>, &'static [u8]),
    Range(Vec<&'static [u8]>),
}
fn bulk(out: &mut Vec<u8>, val: &[u8]) {
    write!(out, "${}\r\n", val.len()).unwrap();
    out.extend(val);
    out.extend(b"\r\n");
}
impl Batch {
    fn add(&mut self, op: Op) {
        let mut args: Vec<&[u8]> = vec![];
        #[cfg(embedded_commands)]
        let reply_start = self.rep.len();
        #[cfg(embedded_commands)]
        let request_start = self.req.len();
        let out = &mut self.rep;
        match &op {
            Op::Push(left, chunk, n) => {
                args.extend_from_slice(&[if *left { b"LPUSH" } else { b"RPUSH" }, list_key()]);
                args.extend_from_slice(chunk);
                write!(out, ":{n}\r\n").unwrap();
            }
            Op::Pop(v) => {
                args.extend_from_slice(&[b"RPOP", list_key()]);
                bulk(out, v);
            }
            Op::Del => {
                args.extend_from_slice(&[b"DEL", list_key()]);
                out.extend(b":1\r\n");
            }
            Op::Set(k, v) => {
                args.extend_from_slice(&[b"SET", k, v]);
                out.extend(b"+OK\r\n");
            }
            Op::Get(k, v) => {
                args.extend_from_slice(&[b"GET", k]);
                bulk(out, v);
            }
            Op::MGet(items) => {
                args.push(b"MGET");
                write!(out, "*{}\r\n", items.len()).unwrap();
                for (key, value) in items {
                    args.push(key);
                    bulk(out, value);
                }
            }
            Op::Nx(k, v, yes) => {
                args.extend_from_slice(&[b"SET", k, v, b"NX"]);
                out.extend_from_slice(if *yes {
                    b"+OK\r\n"
                } else if resp_version() == 3 {
                    b"_\r\n"
                } else {
                    b"$-1\r\n"
                });
            }
            Op::HSet(k, v, added) => {
                args.extend_from_slice(&[b"HSET", k, b"f", v]);
                write!(out, ":{added}\r\n").unwrap();
            }
            Op::HGet(k, v) => {
                args.extend_from_slice(&[b"HGET", k, b"f"]);
                bulk(out, v);
            }
            Op::Range(v) => {
                args.extend_from_slice(&[b"LRANGE", list_key(), b"0", b"-1"]);
                write!(out, "*{}\r\n", v.len()).unwrap();
                for value in v {
                    bulk(out, value);
                }
            }
        }
        #[cfg(embedded_commands)]
        let argv = args.iter().map(|a| a.to_vec()).collect();
        encode_request(&mut self.req, &args);
        #[cfg(embedded_commands)]
        self.frames.push((
            argv,
            request_start..self.req.len(),
            reply_start..self.rep.len(),
        ));
        self.ops.push(op);
    }
}
#[cfg(not(wire_only))]
fn embedded<B: NativeBackend>(
    db: Native<B>,
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
) -> io::Result<()> {
    let k = list_key();
    measure(scenario, ms, verify, |b| {
        for op in &b.ops {
            match op {
                Op::Push(left, v, n) => assert_eq!(
                    if *left {
                        db.lpush(k, v)?
                    } else {
                        db.rpush(k, v)?
                    },
                    *n
                ),
                Op::Pop(v) => assert_eq!(db.rpop(k)?.as_deref(), Some(*v)),
                Op::Del => assert!(db.del(k)?),
                Op::Set(k, v) => db.set(k, v)?,
                Op::Get(k, v) => assert_eq!(db.get(k)?.as_deref(), Some(*v)),
                Op::MGet(_) => return Err(io::Error::other("MGET research is TCP-only")),
                Op::Nx(k, v, expected) => assert_eq!(db.set_nx(k, v)?, *expected),
                Op::HSet(k, v, expected) => assert_eq!(db.hset(k, b"f", v)?, *expected),
                Op::HGet(k, v) => assert_eq!(db.hget(k, b"f")?.as_deref(), Some(*v)),
                Op::Range(v) => assert_eq!(&db.lrange(k, 0, -1)?, v),
            }
        }
        Ok(())
    })
}

// HELLO runs before setup and measurement. Consume a bounded, complete RESP3
// map rather than treating its first line as a bulk reply or leaving fields
// behind to be mistaken for the first workload response.
enum HelloValue {
    Bytes(Vec<u8>),
    Integer(i64),
    Map(Vec<(HelloValue, HelloValue)>),
    Other,
}
fn hello_error(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
fn hello_read(reader: &mut impl Read, out: &mut [u8], budget: &mut usize) -> io::Result<()> {
    *budget = budget
        .checked_sub(out.len())
        .ok_or_else(|| hello_error("HELLO reply exceeds the 1 MiB bound"))?;
    reader.read_exact(out)
}
fn hello_value(
    reader: &mut impl Read,
    depth: usize,
    budget: &mut usize,
) -> io::Result<HelloValue> {
    if depth > 16 {
        return Err(hello_error("HELLO reply is too deeply nested"));
    }
    let mut kind = [0];
    hello_read(reader, &mut kind, budget)?;
    let mut line = Vec::new();
    loop {
        let mut byte = [0];
        hello_read(reader, &mut byte, budget)?;
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            line.truncate(line.len() - 2);
            break;
        }
        if line.len() > 4096 {
            return Err(hello_error("HELLO reply line is too long"));
        }
    }
    let integer = || {
        std::str::from_utf8(&line)
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
            .ok_or_else(|| hello_error("invalid integer in HELLO reply"))
    };
    match kind[0] {
        b'+' => Ok(HelloValue::Bytes(line)),
        b':' => Ok(HelloValue::Integer(integer()?)),
        b'_' if line.is_empty() => Ok(HelloValue::Other),
        b'$' => {
            let n = integer()?;
            if n == -1 {
                return Ok(HelloValue::Other);
            }
            let n = usize::try_from(n).map_err(|_| hello_error("invalid HELLO bulk length"))?;
            if n > budget.saturating_sub(2) {
                return Err(hello_error("HELLO bulk exceeds the reply bound"));
            }
            let mut bytes = vec![0; n];
            hello_read(reader, &mut bytes, budget)?;
            let mut end = [0; 2];
            hello_read(reader, &mut end, budget)?;
            if end != *b"\r\n" {
                return Err(hello_error("invalid HELLO bulk terminator"));
            }
            Ok(HelloValue::Bytes(bytes))
        }
        b'*' | b'%' => {
            let n = usize::try_from(integer()?)
                .map_err(|_| hello_error("invalid HELLO aggregate length"))?;
            if n > 1024 {
                return Err(hello_error("HELLO aggregate exceeds the item bound"));
            }
            let mut fields = Vec::new();
            for _ in 0..n {
                let item = hello_value(reader, depth + 1, budget)?;
                if kind[0] == b'%' {
                    fields.push((item, hello_value(reader, depth + 1, budget)?));
                }
            }
            Ok(if kind[0] == b'%' {
                HelloValue::Map(fields)
            } else {
                HelloValue::Other
            })
        }
        _ => Err(hello_error("unexpected HELLO reply type")),
    }
}
fn hello3_response(reader: &mut impl Read) -> io::Result<()> {
    let HelloValue::Map(fields) = hello_value(reader, 0, &mut (1024 * 1024))? else {
        return Err(hello_error("HELLO 3 did not return a RESP3 map"));
    };
    let mut proto = None;
    for (key, value) in fields {
        if matches!(key, HelloValue::Bytes(ref bytes) if bytes == b"proto")
            && proto.replace(value).is_some()
        {
            return Err(hello_error("HELLO reply repeats proto"));
        }
    }
    if !matches!(proto, Some(HelloValue::Integer(3))) {
        return Err(hello_error("HELLO reply does not confirm proto=3"));
    }
    Ok(())
}

#[cfg(test)]
mod handshake_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn hello_consumes_the_complete_map_and_nested_module_data() {
        let hello = b"%3\r\n$5\r\nproto\r\n:3\r\n$7\r\nmodules\r\n*1\r\n%1\r\n$4\r\nname\r\n$3\r\nany\r\n$7\r\nversion\r\n$3\r\nnew\r\n";
        let mut bytes = hello.to_vec();
        bytes.extend_from_slice(b"+PONG\r\n");
        let mut reader = Cursor::new(bytes);
        hello3_response(&mut reader).unwrap();
        assert_eq!(reader.position(), hello.len() as u64);
    }

    #[test]
    fn hello_rejects_array_wrong_or_repeated_proto_and_truncated_maps() {
        for bytes in [
            b"*2\r\n$5\r\nproto\r\n:3\r\n".as_slice(),
            b"%1\r\n$5\r\nproto\r\n:2\r\n",
            b"%1\r\n$5\r\nproto\r\n$1\r\n3\r\n",
            b"%2\r\n$5\r\nproto\r\n:3\r\n$5\r\nproto\r\n:3\r\n",
            b"%2\r\n$5\r\nproto\r\n:3\r\n$7\r\nmodules\r\n*1\r\n",
            b"-ERR unsupported HELLO\r\n",
        ] {
            assert!(hello3_response(&mut Cursor::new(bytes)).is_err());
        }
    }
}

fn tcp(port: u16, scenario: &str, ms: u64, verify: Option<usize>) -> io::Result<()> {
    let mut sock = TcpStream::connect(("127.0.0.1", port))?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(30)))?;
    sock.set_write_timeout(Some(Duration::from_secs(30)))?;
    if resp_version() == 3 {
        sock.write_all(b"*2\r\n$5\r\nHELLO\r\n$1\r\n3\r\n")?;
        hello3_response(&mut sock)?;
    }
    let mut reply = vec![];
    measure(scenario, ms, verify, |b| {
        sock.write_all(&b.req)?;
        reply.resize(b.rep.len(), 0);
        sock.read_exact(&mut reply)?;
        if reply != b.rep {
            let first = reply.iter().zip(&b.rep).position(|(a, b)| a != b).unwrap();
            panic!(
                "unexpected reply at {}: {:?}",
                first,
                String::from_utf8_lossy(&reply[first..reply.len().min(first + 100)])
            );
        }
        Ok(())
    })
}
fn batches(scenario: &str) -> (Vec<Batch>, Vec<Batch>, usize) {
    let mut work = vec![];
    let mut setup = vec![];
    let mut count = 0;
    if scenario == "push" {
        // Exactly 32 LPUSH calls of 32 values each. Start each batch with a reset.
        let mut b = Batch::default();
        b.add(Op::Push(true, vec![val(0)], 1));
        setup.push(b);
        for p in 0..7 {
            let mut b = Batch::default();
            b.add(Op::Del);
            for i in 0..32 {
                b.add(Op::Push(
                    true,
                    (0..32).map(|j| val(p + 32 * i + j)).collect(),
                    32 * (i + 1),
                ));
            }
            count = 32;
            work.push(b);
        }
    } else if scenario.starts_with("queue") {
        let n = if scenario == "queue8" { 8 } else { 8192 };
        for offset in (0..n).step_by(32) {
            let mut b = Batch::default();
            let end = n.min(offset + 32);
            b.add(Op::Push(
                false,
                (offset..end).map(|i| val(6 - i % 7)).collect(),
                end,
            ));
            setup.push(b);
        }
        for phase in 0..7 {
            let mut b = Batch::default();
            for i in 0..32 {
                let pos = phase * 32 + i;
                b.add(Op::Push(true, vec![val(pos)], n + 1));
                b.add(Op::Pop(val(pos + 8197 - n)));
            }
            count = 64;
            work.push(b);
        }
    } else if scenario == "mget" {
        let n = key_count();
        let q = pipeline();
        let width = mget_keys();
        assert!(width > 0 && width <= 512, "MGET_KEYS must be in 1..=512");
        assert!(q > 0 && n.is_multiple_of(q), "KEYS must be a multiple of PIPELINE");
        for start in (0..n).step_by(q) {
            let mut initial = Batch::default();
            let mut b = Batch::default();
            for j in 0..q {
                initial.add(Op::Set(key(start + j), mget_value(start + j)));
                b.add(Op::MGet(
                    (0..width)
                        .map(|offset| {
                            let i = (start + j + offset) % n;
                            (key(i), mget_value(i))
                        })
                        .collect(),
                ));
            }
            setup.push(initial);
            work.push(b);
        }
        // Each MGET is one command, regardless of its returned key count.
        count = q;
    } else {
        let n = key_count();
        let q = pipeline();
        let stride = stride(scenario);
        assert!(
            q > 0 && n >= q && n.is_multiple_of(q),
            "KEYS must be a multiple of PIPELINE"
        );
        for i in (0..n).step_by(q) {
            let mut b = Batch::default();
            for j in 0..q {
                b.add(if scenario == "hash50" {
                    Op::HSet(key(i + j), x(), 1)
                } else {
                    Op::Set(key(i + j), x())
                });
            }
            setup.push(b);
        }
        let mut state = vec![false; n];
        for batch in 0..(n * stride.max(1) * 2 / q) {
            let mut b = Batch::default();
            for j in 0..q {
                let t = batch * q + j;
                let i = if stride == 0 {
                    t % n
                } else {
                    (t / stride + (t % stride) * (n / 4 + 1)) % n
                };
                let k = key(i);
                if scenario == "nx_fail" {
                    b.add(Op::Nx(k, y(), false));
                } else if stride > 0 && t % stride == 0 {
                    state[i] = !state[i];
                    let value = if state[i] { y() } else { x() };
                    b.add(if scenario == "hash50" {
                        Op::HSet(k, value, 0)
                    } else {
                        Op::Set(k, value)
                    });
                } else {
                    let value = if state[i] { y() } else { x() };
                    b.add(if scenario == "hash50" {
                        Op::HGet(k, value)
                    } else {
                        Op::Get(k, value)
                    });
                }
            }
            count = q;
            work.push(b);
        }
        assert!(!state.into_iter().any(|v| v));
    }
    (setup, work, count)
}
fn stride(scenario: &str) -> usize {
    match scenario {
        "mixed20" => 5,
        "mixed50" | "hash50" => 2,
        "set" => 1,
        "get" | "nx_fail" => 0,
        _ => panic!("unknown workload"),
    }
}
fn key(i: usize) -> Vec<u8> {
    let mut key = format!("{}k{i:07}", std::env::var("OWNER").unwrap_or_default()).into_bytes();
    key.resize(setting("KEY_BYTES", 8).max(key.len()), b'k');
    key
}
// Stream setup for extra resident keys. Never precompute a million request frames.
fn resident(set: bool, run: &mut impl FnMut(&Batch) -> io::Result<()>) -> io::Result<()> {
    let first = key_count();
    let end = setting("RESIDENT_KEYS", first);
    for base in (first..end).step_by(64) {
        let mut b = Batch::default();
        for i in base..end.min(base + 64) {
            b.add(if set {
                Op::Set(key(i), x())
            } else {
                Op::Get(key(i), x())
            });
        }
        run(&b)?;
    }
    Ok(())
}
fn check(
    scenario: &str,
    phase: usize,
    run: &mut impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    let mut b = Batch::default();
    if scenario == "push" {
        b.add(Op::Range(
            (0..1024).rev().map(|i| val((phase + 6) % 7 + i)).collect(),
        ));
    } else if scenario.starts_with("queue") {
        let n = if scenario == "queue8" { 8 } else { 8192 };
        b.add(Op::Range(
            (0..n).map(|i| val(phase * 32 + 8196 - i)).collect(),
        ));
    } else if scenario == "mget" {
        let n = key_count();
        let width = mget_keys();
        assert!(width > 0 && width <= 512, "MGET_KEYS must be in 1..=512");
        for i in 0..n {
            b.add(Op::Get(key(i), mget_value(i)));
        }
        for start in (0..n).step_by(width) {
            b.add(Op::MGet(
                (start..n.min(start + width))
                    .map(|i| (key(i), mget_value(i)))
                    .collect(),
            ));
        }
    } else {
        let stride = stride(scenario);
        let sets = if stride == 0 {
            0
        } else {
            (phase * pipeline()).div_ceil(stride)
        };
        for i in 0..key_count() {
            let value = if (sets > i) ^ (sets > i + key_count()) {
                y()
            } else {
                x()
            };
            b.add(if scenario == "hash50" {
                Op::HGet(key(i), value)
            } else {
                Op::Get(key(i), value)
            });
        }
    }
    run(&b)
}
fn tracking_control(
    state: &str,
    configure: bool,
    run: &mut impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    if state == "disabled" {
        return Ok(());
    }
    let mut batch = Batch::default();
    if configure {
        batch.req.extend_from_slice(if state == "self" {
            b"*3\r\n$6\r\nCLIENT\r\n$8\r\nTRACKING\r\n$2\r\nON\r\n"
        } else {
            b"*3\r\n$6\r\nCLIENT\r\n$8\r\nTRACKING\r\n$3\r\nOFF\r\n"
        });
        batch.rep.extend_from_slice(b"+OK\r\n");
    }
    batch.req.extend_from_slice(b"*2\r\n$6\r\nCLIENT\r\n$8\r\nGETREDIR\r\n");
    batch.rep.extend_from_slice(if state == "self" { b":0\r\n" } else { b":-1\r\n" });
    run(&batch)
}
#[cfg(test)]
mod tracking_control_tests {
    use super::*;

    #[test]
    fn disabled_sends_no_control_and_matched_states_check_their_own_mode() {
        tracking_control("disabled", true, &mut |_| panic!("disabled control performed I/O")).unwrap();
        for state in ["none", "peer", "self"] {
            for configure in [false, true] {
                let mut calls = 0;
                tracking_control(state, configure, &mut |batch| {
                    calls += 1;
                    assert!(batch.ops.is_empty());
                    assert!(batch.req.ends_with(b"*2\r\n$6\r\nCLIENT\r\n$8\r\nGETREDIR\r\n"));
                    assert_eq!(batch.rep.starts_with(b"+OK\r\n"), configure);
                    assert!(batch.rep.ends_with(if state == "self" { b":0\r\n" } else { b":-1\r\n" }));
                    if configure {
                        assert!(batch.req.starts_with(if state == "self" {
                            b"*3\r\n$6\r\nCLIENT\r\n$8\r\nTRACKING\r\n$2\r\nON\r\n"
                        } else {
                            b"*3\r\n$6\r\nCLIENT\r\n$8\r\nTRACKING\r\n$3\r\nOFF\r\n"
                        }));
                    }
                    Ok(())
                }).unwrap();
                assert_eq!(calls, 1);
            }
        }
    }
}
fn measure(
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
    mut run: impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    let tracking = tracking_state();
    if let Some(phase) = verify {
        // Reopen performs no setup writes. Each read-only self-tracking client
        // may configure itself immediately on its fresh recovered connection.
        tracking_control(tracking, true, &mut run)?;
        check(scenario, phase, &mut run)?;
        resident(false, &mut run)?;
        tracking_control(tracking, false, &mut run)?;
        println!("{{\"reopen_verified\":true}}");
        return Ok(());
    }
    resident(true, &mut run)?;
    let (setup, work, n) = batches(scenario);
    for batch in &setup {
        run(batch)?;
    }
    if tracking != "disabled" {
        // All tracking research states share this barrier. In particular, no
        // client's setup SET can invalidate another self-tracking GET client,
        // including the tcp4 shared-read control, after tracking is enabled.
        barrier("setup")?;
        tracking_control(tracking, true, &mut run)?;
    }
    let mut phase = 0;
    for _ in 0..4 {
        run(&work[phase])?;
        phase = (phase + 1) % work.len();
    }
    check(scenario, phase, &mut run)?;
    tracking_control(tracking, false, &mut run)?;
    let mut samples = Latencies::new();
    let d = Duration::from_millis(ms);
    barrier("ready")?;
    let cap = setting("BATCH_LIMIT", usize::MAX) as u64;
    let minimum = setting("MIN_BATCHES", 1000) as u64;
    let hard_limit = Duration::from_millis(setting("MAX_MS", 15000) as u64);
    let byte_cap = setting("REQUEST_BYTE_LIMIT", usize::MAX) as u64;
    let request_bytes = work[0].req.len() as u64;
    let mut request_total = 0_u64;
    let start = Instant::now();
    while (start.elapsed() < d || samples.batches < minimum)
        && start.elapsed() < hard_limit
        && samples.batches < cap
        && request_total.saturating_add(request_bytes) <= byte_cap
    {
        let at = Instant::now();
        run(&work[phase])?;
        samples.add(at.elapsed().as_nanos() as u64);
        request_total += work[phase].req.len() as u64;
        phase = (phase + 1) % work.len();
    }
    let seconds = start.elapsed().as_secs_f64();
    barrier("measured")?;
    tracking_control(tracking, false, &mut run)?;
    check(scenario, phase, &mut run)?;
    resident(false, &mut run)?;
    let commands = samples.batches * n as u64;
    if let Ok(path) = std::env::var("HISTOGRAM") {
        let mut hist = Vec::new();
        for (bin, count) in samples.bins.iter().enumerate() {
            if *count == 0 {
                continue;
            }
            let shift = (bin / 1024).saturating_sub(1);
            let base = (bin - shift * 1024) as u64;
            let ns = (base << shift) | ((1_u64 << shift) - 1);
            writeln!(&mut hist, "{ns} {count}")?;
        }
        std::fs::write(path, hist)?;
    }
    println!(
        "{{\"seconds\":{},\"batches\":{},\"commands\":{},\"phase\":{},\"p50_us\":{},\"p99_us\":{},\"commands_per_second\":{},\"debug_assertions\":{},\"request_bytes\":{},\"minimum_batches_met\":{},\"tracking_state\":\"{}\",\"tracking_state_verified\":{},\"final_state_verified\":true}}",
        seconds,
        samples.batches,
        commands,
        phase,
        samples.percentile_us(50),
        samples.percentile_us(99),
        commands as f64 / seconds,
        cfg!(debug_assertions),
        request_total,
        samples.batches >= minimum,
        tracking,
        tracking != "disabled"
    );
    Ok(())
}
#[cfg(embedded_commands)]
fn command_api(
    runtime: nazo_state_server::EmbeddedCommands<'_>,
    request: bool,
    scenario: &str,
    ms: u64,
    verify: Option<usize>,
) -> io::Result<()> {
    let mut connection = runtime.connect(nazo_state_server::resp_codec::RespVersion::Resp2);
    measure(scenario, ms, verify, |batch| {
        for (argv, frame, expected) in &batch.frames {
            let reply = if request {
                connection.request(&batch.req[frame.clone()])?
            } else {
                let mut refs: [&[u8]; 64] = [&[]; 64];
                assert!(argv.len() <= refs.len());
                for (to, arg) in refs.iter_mut().zip(argv) {
                    *to = arg;
                }
                connection.command(&refs[..argv.len()])?
            };
            assert_eq!(reply, batch.rep[expected.clone()]);
        }
        Ok(())
    })
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    #[cfg(not(wire_only))]
    let shards = nazo_state::default_shard_count();
    #[cfg(not(wire_only))]
    if a[1] == "shards" {
        println!("{shards}");
        return Ok(());
    }
    let s = &a[3];
    if tracking_state() != "disabled" && (a[1] != "tcp" || (tracking_state() == "self" && s != "get")) {
        return Err(io::Error::other("tracking research requires TCP; self tracking requires the read-only get workload"));
    }
    if a[1] != "tcp" && (resp_version() != 2 || s == "mget") {
        return Err(io::Error::other("RESP3 and MGET research require the TCP surface"));
    }
    if request_shape() != "ordinary" && (a[1] != "tcp" || resp_version() != 3) {
        return Err(io::Error::other("extended requests require the negotiated RESP3 TCP surface"));
    }
    request_memory_guard(s)?;
    let ms = a[4].parse().unwrap();
    let q = a.get(5).map(|n| n.parse().unwrap());
    #[cfg(embedded_commands)]
    {
        use nazo_state_server::EmbeddedCommands;
        let request = std::env::var("COMMAND_API").is_ok_and(|v| v == "request");
        match a[1].as_str() {
            "memory" => {
                return command_api(
                    EmbeddedCommands::memory(&ByteStore::new(shards)),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            "write" => {
                return command_api(
                    EmbeddedCommands::write(&WriteStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            "sync" => {
                return command_api(
                    EmbeddedCommands::sync(&DurableStore::open_with_shards_and_clock(
                        &a[2],
                        shards,
                        FixedClock::new(),
                    )?),
                    request,
                    s,
                    ms,
                    q,
                );
            }
            _ => {}
        }
    }
    match a[1].as_str() {
        "tcp" => tcp(a[2].parse().unwrap(), s, ms, q),
        #[cfg(not(wire_only))]
        "memory" => embedded(Native::new(ByteStore::new(shards)), s, ms, q),
        #[cfg(not(wire_only))]
        "write" => embedded(
            Native::new(WriteStore::open_with_shards_and_clock(
                &a[2],
                shards,
                FixedClock::new(),
            )?),
            s,
            ms,
            q,
        ),
        #[cfg(not(wire_only))]
        "sync" => embedded(
            Native::new(DurableStore::open_with_shards_and_clock(
                &a[2],
                shards,
                FixedClock::new(),
            )?),
            s,
            ms,
            q,
        ),
        _ => panic!("unsupported surface"),
    }
}
