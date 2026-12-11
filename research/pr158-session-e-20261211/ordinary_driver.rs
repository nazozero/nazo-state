//! Ordinary Native SET/owned GET using the exact frozen service RESP plan.
//! Usage: ordinary_driver plan.json duration_ms
//! RESP decoding, fixture verification, seed and eight warmup cycles are untimed.
use nazo_state::{ByteStore, native::Native};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn hex(text: &str) -> io::Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err(invalid("odd hex length"));
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let nibble = |byte| match byte {
                b'0'..=b'9' => Ok(byte - b'0'),
                b'a'..=b'f' => Ok(byte - b'a' + 10),
                _ => Err(invalid("invalid lowercase hex")),
            };
            Ok(nibble(pair[0])? * 16 + nibble(pair[1])?)
        })
        .collect()
}

struct Resp<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> Resp<'a> {
    fn count(&mut self, prefix: u8) -> io::Result<usize> {
        let tail = self
            .bytes
            .get(self.cursor..)
            .ok_or_else(|| invalid("RESP cursor out of bounds"))?;
        if tail.first() != Some(&prefix) {
            return Err(invalid("unexpected RESP prefix"));
        }
        let end = tail
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .ok_or_else(|| invalid("unterminated RESP count"))?;
        let text =
            std::str::from_utf8(&tail[1..end]).map_err(|_| invalid("RESP count is not UTF8"))?;
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid("RESP count is not an unsigned decimal"));
        }
        let count = text.parse().map_err(|_| invalid("RESP count overflow"))?;
        self.cursor += end + 2;
        Ok(count)
    }

    fn bulk(&mut self) -> io::Result<&'a [u8]> {
        let length = self.count(b'$')?;
        let end = self
            .cursor
            .checked_add(length)
            .ok_or_else(|| invalid("RESP bulk length overflow"))?;
        let suffix = end
            .checked_add(2)
            .ok_or_else(|| invalid("RESP bulk suffix overflow"))?;
        if self.bytes.get(end..suffix) != Some(b"\r\n") {
            return Err(invalid("RESP bulk has no CRLF suffix"));
        }
        let value = &self.bytes[self.cursor..end];
        self.cursor = suffix;
        Ok(value)
    }

    fn complete(&self) -> io::Result<()> {
        if self.cursor != self.bytes.len() {
            return Err(invalid("trailing bytes in prepared RESP frame"));
        }
        Ok(())
    }
}

enum Operation {
    Set { key: Vec<u8>, value: Vec<u8> },
    Get { key: Vec<u8>, expected: Vec<u8> },
}

impl Operation {
    fn parse(frame: &[u8], reply: &[u8]) -> io::Result<Self> {
        let mut request = Resp {
            bytes: frame,
            cursor: 0,
        };
        let count = request.count(b'*')?;
        let command = request.bulk()?;
        let key = request.bulk()?.to_vec();
        let operation = match (command, count) {
            (b"SET", 3) => {
                let value = request.bulk()?.to_vec();
                if reply != b"+OK\r\n" {
                    return Err(invalid("SET plan must expect exactly +OK"));
                }
                Self::Set { key, value }
            }
            (b"GET", 2) => {
                let mut response = Resp {
                    bytes: reply,
                    cursor: 0,
                };
                let expected = response.bulk()?.to_vec();
                response.complete()?;
                Self::Get { key, expected }
            }
            _ => return Err(invalid("ordinary plan permits only exact SET/GET arity")),
        };
        request.complete()?;
        Ok(operation)
    }

    fn run(&self, native: &Native<&ByteStore>) -> io::Result<()> {
        match self {
            Self::Set { key, value } => native.set(std::hint::black_box(key), value),
            Self::Get { key, expected } => {
                let actual = native
                    .get(std::hint::black_box(key))?
                    .ok_or_else(|| invalid("ordinary GET returned no value"))?;
                if actual != *expected {
                    return Err(invalid("ordinary GET differs from complete expected bytes"));
                }
                // The owned result is dropped before the query timer stops.
                Ok(())
            }
        }
    }

    fn matches(&self, row: usize, version: u8, write: bool) -> bool {
        let name = format!("ordinary:{row:016x}");
        let mut bytes = [0_u8; 32];
        bytes[..8].copy_from_slice(&(row as u64).to_le_bytes());
        bytes[8] = version;
        for (offset, byte) in bytes.iter_mut().enumerate().skip(9) {
            *byte = ((row * 17 + offset * 29 + usize::from(version) * 131) % 256) as u8;
        }
        match (self, write) {
            (Self::Set { key, value }, true) => {
                key.as_slice() == name.as_bytes() && value.as_slice() == bytes.as_slice()
            }
            (Self::Get { key, expected }, false) => {
                key.as_slice() == name.as_bytes() && expected.as_slice() == bytes.as_slice()
            }
            _ => false,
        }
    }
}

fn operations(plan: &Value, field: &str) -> io::Result<Vec<Operation>> {
    plan[field]
        .as_array()
        .ok_or_else(|| invalid("missing command array"))?
        .iter()
        .map(|pair| {
            let pair = pair
                .as_array()
                .filter(|pair| pair.len() == 2)
                .ok_or_else(|| invalid("command must contain frame/reply pair"))?;
            let frame = hex(pair[0]
                .as_str()
                .ok_or_else(|| invalid("frame is not hex text"))?)?;
            let reply = hex(pair[1]
                .as_str()
                .ok_or_else(|| invalid("reply is not hex text"))?)?;
            Operation::parse(&frame, &reply)
        })
        .collect()
}

fn verify_program(
    plan: &Value,
    seed: &[Operation],
    queries: &[Operation],
    post: &[Operation],
) -> io::Result<usize> {
    let contract = &plan["ordinary_contract"];
    let rows = contract["rows"]
        .as_u64()
        .and_then(|rows| usize::try_from(rows).ok())
        .filter(|rows| (1..=1_048_576).contains(rows))
        .ok_or_else(|| invalid("invalid ordinary row count"))?;
    if contract["schema"] != "ordinary-kv-v1" || contract["value_bytes"] != 32 {
        return Err(invalid("unknown ordinary fixture contract"));
    }
    if seed.len() != rows * 2 || post.len() != rows {
        return Err(invalid(
            "seed/post must independently cover the complete key set",
        ));
    }
    for row in 0..rows {
        if !seed[row * 2].matches(row, 0, true)
            || !seed[row * 2 + 1].matches(row, 0, false)
            || !post[row].matches(row, 0, false)
        {
            return Err(invalid(
                "seed/post differs from key-specific independent fixture",
            ));
        }
    }
    match contract["workload"].as_str() {
        Some("get") if queries.len() == rows => {
            for (row, query) in queries.iter().enumerate() {
                if !query.matches(row, 0, false) {
                    return Err(invalid("GET cycle does not cover all keys in order"));
                }
            }
        }
        Some("mixed") if queries.len() == rows * 4 => {
            for (phase, version) in [1, 0].into_iter().enumerate() {
                for row in 0..rows {
                    let offset = phase * rows * 2 + row * 2;
                    if !queries[offset].matches(row, version, true)
                        || !queries[offset + 1].matches(row, version, false)
                    {
                        return Err(invalid(
                            "mixed cycle must change and read every key in both phases",
                        ));
                    }
                }
            }
        }
        _ => return Err(invalid("unknown workload or incomplete query cycle")),
    }
    Ok(rows)
}

// Same bounded logarithmic histogram and report format as service_driver.rs.
struct Histogram {
    bins: Vec<u64>,
    count: u64,
}

impl Histogram {
    fn new() -> Self {
        let mut bins = vec![0; 64 * 1024];
        for bin in &mut bins {
            *bin = std::hint::black_box(0);
        }
        Self { bins, count: 0 }
    }
    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.count += 1;
    }
    fn upper(index: usize) -> u64 {
        let shift = (index / 1024).saturating_sub(1);
        let base = (index - shift * 1024) as u64;
        (base << shift) | ((1_u64 << shift) - 1)
    }
    fn p99(&self) -> u64 {
        let mut rank = (self.count * 99).div_ceil(100);
        for (index, &count) in self.bins.iter().enumerate() {
            if rank <= count {
                return Self::upper(index);
            }
            rank -= count;
        }
        unreachable!()
    }
    fn raw(&self) -> Vec<(usize, u64)> {
        self.bins
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect()
    }
}

fn barrier(event: Value) -> io::Result<()> {
    println!("{event}");
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 {
        return Err(invalid("usage: ordinary_driver plan.json duration_ms"));
    }
    let millis: u64 = args[2]
        .parse()
        .ok()
        .filter(|millis| *millis > 0)
        .ok_or_else(|| invalid("duration must be positive milliseconds"))?;
    let plan: Value = serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let seed = operations(&plan, "seed")?;
    let queries = operations(&plan, "queries")?;
    let post = operations(&plan, "post")?;
    let rows = verify_program(&plan, &seed, &queries, &post)?;
    let store = ByteStore::new(16);
    let native = Native::new(&store);
    for operation in &seed {
        operation.run(&native)?;
    }
    for _ in 0..8 {
        for operation in &queries {
            operation.run(&native)?;
        }
    }
    let mut histogram = Histogram::new();
    barrier(json!({
        "event": "ready", "label": plan["label"], "queries": queries.len(),
        "preflight_verified_ops": queries.len() * 8, "seed_verified_ops": seed.len(),
        "oracle": plan["oracle"], "verified_fields": plan["verified_fields"],
        "ordinary_contract": plan["ordinary_contract"], "program_verified": true,
        "latency_unit": "one Native SET/owned GET, including complete response verification and GET drop",
        "histogram_bins": histogram.bins.len(), "timer_check_interval_commands": queries.len(),
    }))?;
    let duration = Duration::from_millis(millis);
    let started = Instant::now();
    let mut ops = 0_u64;
    loop {
        for operation in &queries {
            let one = Instant::now();
            operation.run(&native)?;
            histogram.add(one.elapsed().as_nanos() as u64);
            ops += 1;
        }
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    barrier(json!({
        "event": "measured", "label": plan["label"], "ops": ops, "elapsed_ns": elapsed_ns,
        "p99_ns": histogram.p99(), "histogram": histogram.raw(), "verified": true,
        "cycles": ops / queries.len() as u64, "timer_check_interval_commands": queries.len(),
    }))?;
    for operation in &post {
        operation.run(&native)?;
    }
    println!(
        "{}",
        json!({
            "event": "done", "verified": true, "operations": ops,
            "whole_dataset_verified": true, "post_verified_commands": rows,
        })
    );
    std::hint::black_box(&store);
    Ok(())
}
