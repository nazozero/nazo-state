//! Closed-loop TCP capacity driver, independent of the existing single-client driver.
//! CLI: address plan.json clients pipeline duration_ms
//! Supported cells: clients=1|8, pipeline=1|16. Plans contain a nonempty read-only cycle.
//! Each command's latency starts before its whole pipeline batch is written and
//! ends after its own complete response has been read and compared byte for byte.
//! This includes pipeline queueing; it is not an open-loop arrival-latency measure.
//! Build/linking, server startup and external CPU/RSS/PSS collection belong to the
//! coordinating harness. This source needs only std and the existing serde_json.

use serde_json::{Value, json};
use std::{
    any::Any,
    fs::File,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WARM_CYCLES: usize = 8;
const HISTOGRAM_BINS: usize = 64 * 1024;
const MAX_PLAN_BYTES: usize = 64 * 1024 * 1024;
const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_BATCH_BYTES: usize = 64 * 1024 * 1024;
const MAX_PLAN_ITEMS: usize = 100_000;
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const PHASE_TIMEOUT: Duration = Duration::from_secs(60);
const SEED_TIMEOUT: Duration = Duration::from_secs(120);
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

#[derive(Clone, Copy, Debug)]
struct Location {
    phase: &'static str,
    client: Option<usize>,
    batch: u64,
    slot: Option<usize>,
    query: Option<usize>,
}
impl Location {
    fn phase(phase: &'static str) -> Self {
        Self {
            phase,
            client: None,
            batch: 0,
            slot: None,
            query: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Failure {
    location: Location,
    operation: &'static str,
    detail: String,
    progress: Option<(usize, usize)>,
    mismatch: Option<usize>,
    expected_excerpt: Option<String>,
    actual_excerpt: Option<String>,
}
type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    fn new(location: Location, operation: &'static str, detail: impl ToString) -> Self {
        Self {
            location,
            operation,
            detail: detail.to_string(),
            progress: None,
            mismatch: None,
            expected_excerpt: None,
            actual_excerpt: None,
        }
    }
    fn progress(mut self, completed: usize, expected: usize) -> Self {
        self.progress = Some((completed, expected));
        self
    }
    fn value(&self) -> Value {
        json!({
            "phase": self.location.phase, "client": self.location.client,
            "batch": self.location.batch, "pipeline_slot": self.location.slot,
            "plan_item_or_query": self.location.query, "operation": self.operation,
            "detail": self.detail, "transfer_progress_bytes": self.progress,
            "first_mismatch_offset": self.mismatch,
            "expected_excerpt_hex": self.expected_excerpt, "actual_excerpt_hex": self.actual_excerpt,
        })
    }
}

fn require(condition: bool, at: Location, operation: &'static str, detail: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Failure::new(at, operation, detail))
    }
}

fn ns(duration: Duration) -> u64 {
    duration.as_nanos().min(u128::from(u64::MAX)) as u64
}

fn preview(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 15) as usize] as char);
    }
    out
}

fn hash_part(hash: &mut u64, bytes: &[u8]) {
    // Length framing makes the complete cycle identity unambiguous. This is an
    // identity summary, not a cryptographic hash or the response verifier.
    for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *hash = (*hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
}

fn digest(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    hash_part(&mut hash, bytes);
    hash
}

fn hex(text: &str, at: Location) -> Result<Vec<u8>> {
    require(
        text.len().is_multiple_of(2) && text.len() <= MAX_FRAME_BYTES * 2,
        at,
        "plan-hex",
        "hex frame is odd-length or exceeds the per-frame bound",
    )?;
    let nibble = |byte| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    };
    text.as_bytes()
        .chunks_exact(2)
        .map(|part| {
            nibble(part[0])
                .zip(nibble(part[1]))
                .map(|(high, low)| high * 16 + low)
                .ok_or_else(|| Failure::new(at, "plan-hex", "invalid hex digit"))
        })
        .collect()
}

fn line<'a>(bytes: &'a [u8], cursor: &mut usize, at: Location) -> Result<&'a [u8]> {
    let remaining = bytes
        .get(*cursor..)
        .ok_or_else(|| Failure::new(at, "plan-resp", "cursor outside frame"))?;
    let length = remaining
        .windows(2)
        .position(|pair| pair == b"\r\n")
        .ok_or_else(|| Failure::new(at, "plan-resp", "missing CRLF"))?;
    let result = &remaining[..length];
    *cursor += length + 2;
    Ok(result)
}

fn unsigned(bytes: &[u8], at: Location) -> Result<usize> {
    require(!bytes.is_empty(), at, "plan-resp", "empty integer")?;
    bytes.iter().try_fold(0usize, |value, byte| {
        if !byte.is_ascii_digit() {
            return Err(Failure::new(
                at,
                "plan-resp",
                "expected unsigned decimal integer",
            ));
        }
        value
            .checked_mul(10)
            .and_then(|value| value.checked_add(usize::from(byte - b'0')))
            .ok_or_else(|| Failure::new(at, "plan-resp", "integer overflow"))
    })
}

fn bulk_argument<'a>(bytes: &'a [u8], cursor: &mut usize, at: Location) -> Result<&'a [u8]> {
    require(
        bytes.get(*cursor) == Some(&b'$'),
        at,
        "plan-resp",
        "expected bulk argument",
    )?;
    *cursor += 1;
    let length = unsigned(line(bytes, cursor, at)?, at)?;
    let end = cursor
        .checked_add(length)
        .ok_or_else(|| Failure::new(at, "plan-resp", "bulk length overflow"))?;
    let after = end
        .checked_add(2)
        .ok_or_else(|| Failure::new(at, "plan-resp", "bulk length overflow"))?;
    require(
        bytes.get(end..after) == Some(b"\r\n"),
        at,
        "plan-resp",
        "truncated bulk argument",
    )?;
    let argument = &bytes[*cursor..end];
    *cursor = after;
    Ok(argument)
}

fn command_name(bytes: &[u8], at: Location) -> Result<&[u8]> {
    require(
        bytes.first() == Some(&b'*'),
        at,
        "plan-resp",
        "request must be a RESP2 argument array",
    )?;
    let mut cursor = 1;
    let count = unsigned(line(bytes, &mut cursor, at)?, at)?;
    require(
        (1..=65_536).contains(&count),
        at,
        "plan-resp",
        "invalid argument count",
    )?;
    let command = bulk_argument(bytes, &mut cursor, at)?;
    require(!command.is_empty(), at, "plan-resp", "empty command name")?;
    for _ in 1..count {
        bulk_argument(bytes, &mut cursor, at)?;
    }
    require(
        cursor == bytes.len(),
        at,
        "plan-resp",
        "request contains trailing bytes or more than one command",
    )?;
    Ok(command)
}

fn response_value(bytes: &[u8], cursor: &mut usize, depth: usize, at: Location) -> Result<()> {
    require(
        depth <= 64,
        at,
        "plan-response",
        "expected response nesting exceeds 64",
    )?;
    let marker = *bytes.get(*cursor).ok_or_else(|| {
        Failure::new(at, "plan-response", "empty or incomplete expected response")
    })?;
    *cursor += 1;
    match marker {
        b'+' | b'-' => {
            line(bytes, cursor, at)?;
        }
        b':' => {
            let value = std::str::from_utf8(line(bytes, cursor, at)?)
                .map_err(|error| Failure::new(at, "plan-response", error))?;
            value
                .parse::<i64>()
                .map_err(|error| Failure::new(at, "plan-response", error))?;
        }
        b'$' | b'*' => {
            let raw = line(bytes, cursor, at)?;
            if raw == b"-1" {
                return Ok(());
            }
            let count = unsigned(raw, at)?;
            if marker == b'*' {
                require(
                    count <= MAX_FRAME_BYTES / 3,
                    at,
                    "plan-response",
                    "array count exceeds frame bound",
                )?;
                for _ in 0..count {
                    response_value(bytes, cursor, depth + 1, at)?;
                }
            } else {
                let end = cursor
                    .checked_add(count)
                    .ok_or_else(|| Failure::new(at, "plan-response", "bulk length overflow"))?;
                let after = end
                    .checked_add(2)
                    .ok_or_else(|| Failure::new(at, "plan-response", "bulk length overflow"))?;
                require(
                    bytes.get(end..after) == Some(b"\r\n"),
                    at,
                    "plan-response",
                    "incomplete expected bulk response",
                )?;
                *cursor = after;
            }
        }
        _ => {
            return Err(Failure::new(
                at,
                "plan-response",
                "expected one complete RESP2 response",
            ));
        }
    }
    Ok(())
}

struct Pair {
    request: Vec<u8>,
    expected: Vec<u8>,
    response_digest: u64,
}

fn pairs(plan: &Value, field: &'static str, read_only: bool) -> Result<Vec<Pair>> {
    let at = Location::phase(field);
    let items = plan[field]
        .as_array()
        .ok_or_else(|| Failure::new(at, "plan", "missing plan array"))?;
    require(
        items.len() <= MAX_PLAN_ITEMS,
        at,
        "plan",
        "too many plan items",
    )?;
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let at = Location {
                query: Some(index),
                ..at
            };
            let item = item
                .as_array()
                .filter(|item| item.len() == 2)
                .ok_or_else(|| Failure::new(at, "plan", "expected [request_hex, response_hex]"))?;
            let get = |index: usize| {
                item[index]
                    .as_str()
                    .ok_or_else(|| Failure::new(at, "plan", "hex frame must be a string"))
            };
            let request = hex(get(0)?, at)?;
            let expected = hex(get(1)?, at)?;
            let command = command_name(&request, at)?;
            if read_only
                && ![b"FT.SEARCH".as_slice(), b"JSON.GET", b"VSIM", b"GET"]
                    .iter()
                    .any(|allowed| command.eq_ignore_ascii_case(allowed))
            {
                return Err(Failure::new(
                    at,
                    "plan-read-only",
                    format!(
                        "command {} is not in the read-only whitelist",
                        String::from_utf8_lossy(command)
                    ),
                ));
            }
            let mut cursor = 0;
            response_value(&expected, &mut cursor, 0, at)?;
            require(
                cursor == expected.len(),
                at,
                "plan-response",
                "expected response has trailing frames/bytes",
            )?;
            Ok(Pair {
                response_digest: digest(&expected),
                request,
                expected,
            })
        })
        .collect()
}

struct Plan {
    label: String,
    oracle: Value,
    verified_fields: Value,
    seed: Vec<Pair>,
    queries: Arc<[Pair]>,
    post: Vec<Pair>,
}

fn load_plan(path: &str) -> Result<Plan> {
    let at = Location::phase("plan");
    let file = File::open(path).map_err(|error| Failure::new(at, "open", error))?;
    let mut bytes = Vec::new();
    file.take(MAX_PLAN_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Failure::new(at, "read", error))?;
    require(
        bytes.len() <= MAX_PLAN_BYTES,
        at,
        "plan",
        "plan exceeds 64 MiB",
    )?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| Failure::new(at, "json", error))?;
    // Validate the complete timed/post workload before any seed connection.
    let queries = pairs(&value, "queries", true)?;
    require(
        !queries.is_empty(),
        at,
        "plan",
        "a nonempty fixed query cycle is required",
    )?;
    let post = pairs(&value, "post", true)?;
    let seed = pairs(&value, "seed", false)?;
    Ok(Plan {
        label: value["label"]
            .as_str()
            .unwrap_or("read-only-tcp")
            .to_owned(),
        oracle: value["oracle"].clone(),
        verified_fields: value["verified_fields"].clone(),
        seed,
        queries: queries.into(),
        post,
    })
}

fn zero_bytes(length: usize, at: Location) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|error| Failure::new(at, "allocate", error))?;
    bytes.resize(length, 0);
    Ok(bytes)
}

struct Histogram {
    bins: Vec<u64>,
    count: u64,
}
impl Histogram {
    fn new(at: Location) -> Result<Self> {
        let mut bins = Vec::new();
        bins.try_reserve_exact(HISTOGRAM_BINS)
            .map_err(|error| Failure::new(at, "histogram", error))?;
        bins.resize(HISTOGRAM_BINS, 0);
        for bin in &mut bins {
            *bin = std::hint::black_box(0);
        }
        Ok(Self { bins, count: 0 })
    }
    fn add(&mut self, value: u64) {
        let shift = (u64::BITS - value.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (value >> shift) as usize] += 1;
        self.count += 1;
    }
    fn upper(index: usize) -> u64 {
        let shift = (index / 1024).saturating_sub(1);
        let base = (index - shift * 1024) as u64;
        (base << shift) | ((1_u64 << shift) - 1)
    }
    fn p99(&self) -> Option<u64> {
        if self.count == 0 {
            return None;
        }
        let mut rank = (u128::from(self.count) * 99).div_ceil(100) as u64;
        for (index, &count) in self.bins.iter().enumerate() {
            if rank <= count {
                return Some(Self::upper(index));
            }
            rank -= count;
        }
        None
    }
    fn raw(&self) -> Vec<(usize, u64)> {
        self.bins
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count != 0)
            .collect()
    }
    fn merge(&mut self, rows: &[(usize, u64)], at: Location) -> Result<()> {
        for &(index, count) in rows {
            require(
                index < self.bins.len() && count != 0,
                at,
                "histogram",
                "invalid worker bucket",
            )?;
            self.bins[index] = self.bins[index]
                .checked_add(count)
                .ok_or_else(|| Failure::new(at, "histogram", "bucket count overflow"))?;
            self.count = self
                .count
                .checked_add(count)
                .ok_or_else(|| Failure::new(at, "histogram", "operation count overflow"))?;
        }
        Ok(())
    }
}

fn connect(address: SocketAddr, at: Location) -> Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, IO_TIMEOUT)
        .map_err(|error| Failure::new(at, "connect", error))?;
    stream
        .set_nodelay(true)
        .map_err(|error| Failure::new(at, "TCP_NODELAY", error))?;
    stream
        .set_read_timeout(Some(IO_TIMEOUT))
        .map_err(|error| Failure::new(at, "read-timeout", error))?;
    stream
        .set_write_timeout(Some(IO_TIMEOUT))
        .map_err(|error| Failure::new(at, "write-timeout", error))?;
    Ok(stream)
}

fn io_ready(
    abort: &AtomicBool,
    deadline: Instant,
    at: Location,
    operation: &'static str,
) -> Result<()> {
    if abort.load(Ordering::Relaxed) {
        return Err(Failure::new(
            at,
            operation,
            "cancelled by the coordinating thread",
        ));
    }
    require(
        Instant::now() < deadline,
        at,
        operation,
        "absolute I/O deadline exceeded",
    )
}

fn write_all(
    stream: &mut TcpStream,
    bytes: &[u8],
    abort: &AtomicBool,
    deadline: Instant,
    at: Location,
) -> Result<()> {
    let mut done = 0;
    while done < bytes.len() {
        io_ready(abort, deadline, at, "write")
            .map_err(|error| error.progress(done, bytes.len()))?;
        match stream.write(&bytes[done..]) {
            Ok(0) => {
                return Err(
                    Failure::new(at, "write", "zero-length write").progress(done, bytes.len())
                );
            }
            Ok(length) => done += length,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(
                    Failure::new(at, "write", format!("{:?}: {error}", error.kind()))
                        .progress(done, bytes.len()),
                );
            }
        }
    }
    Ok(())
}

fn read_exact(
    stream: &mut TcpStream,
    bytes: &mut [u8],
    abort: &AtomicBool,
    deadline: Instant,
    at: Location,
) -> Result<()> {
    let mut done = 0;
    while done < bytes.len() {
        let result = io_ready(abort, deadline, at, "read").and_then(|()| {
            match stream.read(&mut bytes[done..]) {
                Ok(0) => Err(Failure::new(at, "read", "unexpected EOF")),
                Ok(length) => Ok(length),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(0),
                Err(error) => Err(Failure::new(
                    at,
                    "read",
                    format!("{:?}: {error}", error.kind()),
                )),
            }
        });
        match result {
            Ok(length) => done += length,
            Err(mut error) => {
                error.progress = Some((done, bytes.len()));
                error.actual_excerpt = Some(preview(&bytes[..done.min(64)]));
                return Err(error);
            }
        }
    }
    Ok(())
}

fn verify(actual: &[u8], expected: &[u8], at: Location) -> Result<()> {
    if actual == expected {
        return Ok(());
    }
    let offset = actual
        .iter()
        .zip(expected)
        .position(|(a, b)| a != b)
        .unwrap_or(actual.len().min(expected.len()));
    let start = offset.saturating_sub(16);
    let mut error = Failure::new(
        at,
        "verify",
        "response differs from the complete expected RESP frame",
    )
    .progress(actual.len(), expected.len());
    error.mismatch = Some(offset);
    error.expected_excerpt = Some(preview(
        &expected[start.min(expected.len())..(offset + 32).min(expected.len())],
    ));
    error.actual_excerpt = Some(preview(
        &actual[start.min(actual.len())..(offset + 32).min(actual.len())],
    ));
    Err(error)
}

#[derive(Default)]
struct Counts {
    ops: u64,
    query_counts: Vec<u64>,
    sent_batches: u64,
    completed_batches: u64,
    first_write: Option<Instant>,
    checksum: u64,
}
impl Counts {
    fn new(query_count: usize) -> Self {
        Self {
            query_counts: vec![0; query_count],
            ..Self::default()
        }
    }
}

fn warm_commands(query_count: usize, pipeline: usize) -> usize {
    let (mut a, mut b) = (query_count, pipeline);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let alignment = query_count / a * pipeline;
    (query_count * WARM_CYCLES).div_ceil(alignment) * alignment
}

struct Buffers {
    stream: TcpStream,
    request: Vec<u8>,
    response: Vec<u8>,
    histogram: Histogram,
    next_query: usize,
}

impl Buffers {
    fn batch(
        &mut self,
        queries: &[Pair],
        pipeline: usize,
        counts: &mut Counts,
        abort: &AtomicBool,
        at: Location,
        end: Option<Instant>,
        phase_end: Option<Instant>,
    ) -> Result<bool> {
        self.request.clear();
        let first = self.next_query;
        let query_count = queries.len();
        for slot in 0..pipeline {
            self.request
                .extend_from_slice(&queries[(first + slot) % query_count].request);
        }
        let sent = Instant::now();
        if end.is_some_and(|end| sent >= end) {
            return Ok(false);
        }
        counts.first_write.get_or_insert(sent);
        let at = Location {
            batch: counts.sent_batches,
            query: Some(first),
            ..at
        };
        counts.sent_batches += 1;
        let deadline = phase_end.map_or(sent + IO_TIMEOUT, |end| end.min(sent + IO_TIMEOUT));
        write_all(&mut self.stream, &self.request, abort, deadline, at)?;
        for slot in 0..pipeline {
            let query = (first + slot) % query_count;
            let at = Location {
                slot: Some(slot),
                query: Some(query),
                ..at
            };
            let expected = &queries[query].expected;
            let actual = &mut self.response[..expected.len()];
            read_exact(&mut self.stream, actual, abort, deadline, at)?;
            verify(actual, expected, at)?;
            let latency = ns(sent.elapsed());
            if end.is_some() {
                self.histogram.add(latency);
            }
            counts.ops += 1;
            counts.query_counts[query] += 1;
            // The actual full bytes have just matched. Reuse their known digest
            // instead of adding a second O(response size) pass to every command.
            counts.checksum = counts
                .checksum
                .rotate_left(7)
                .wrapping_add(queries[query].response_digest)
                .wrapping_add(query as u64);
        }
        self.next_query = (first + pipeline) % query_count;
        counts.completed_batches += 1;
        Ok(true)
    }
}

struct Ready {
    client: usize,
    warm_counts: Counts,
    request_capacity: usize,
    response_capacity: usize,
    cycle_start_query: usize,
}
impl Ready {
    fn value(&self) -> Value {
        json!({
            "client": self.client, "preflight_verified_ops": self.warm_counts.ops,
            "preflight_query_counts": self.warm_counts.query_counts,
            "preflight_checksum": format!("{:016x}", self.warm_counts.checksum),
            "cycle_start_query": self.cycle_start_query,
            "request_buffer_capacity": self.request_capacity,
            "response_buffer_capacity": self.response_capacity,
            "histogram_bytes": HISTOGRAM_BINS * std::mem::size_of::<u64>(),
        })
    }
}

struct Finished {
    client: usize,
    counts: Counts,
    finished: Instant,
    histogram: Vec<(usize, u64)>,
    p99: Option<u64>,
    error: Option<Failure>,
}
impl Finished {
    fn value(&self, start: Instant) -> Value {
        json!({
            "client": self.client, "ops": self.counts.ops,
            "query_counts": self.counts.query_counts,
            "sent_batches": self.counts.sent_batches, "completed_batches": self.counts.completed_batches,
            "first_write_offset_ns": self.counts.first_write.map(|at| ns(at.duration_since(start))),
            "finished_offset_ns": ns(self.finished.duration_since(start)),
            "checksum": format!("{:016x}", self.counts.checksum),
            "histogram": self.histogram, "p99_ns": self.p99,
            "verified": self.error.is_none(), "error": self.error.as_ref().map(Failure::value),
        })
    }
}

enum Control {
    Start { start: Instant, end: Instant },
    Release,
}
enum Event {
    Ready(Ready),
    Finished(Finished),
    Fatal(Failure),
}

type Sockets = Arc<Mutex<Vec<TcpStream>>>;

fn worker(
    client: usize,
    address: SocketAddr,
    pipeline: usize,
    queries: Arc<[Pair]>,
    commands: Receiver<Control>,
    events: &Sender<Event>,
    abort: Arc<AtomicBool>,
    sockets: Sockets,
) -> Result<()> {
    let warm = Location {
        client: Some(client),
        ..Location::phase("warmup")
    };
    io_ready(&abort, Instant::now() + PHASE_TIMEOUT, warm, "start")?;
    let stream = connect(address, warm)?;
    let shutdown = stream
        .try_clone()
        .map_err(|error| Failure::new(warm, "clone-socket", error))?;
    sockets
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .push(shutdown);
    io_ready(&abort, Instant::now() + PHASE_TIMEOUT, warm, "start")?;
    let query_count = queries.len();
    let request_capacity = (0..query_count)
        .map(|first| {
            (0..pipeline)
                .map(|slot| queries[(first + slot) % query_count].request.len())
                .sum::<usize>()
        })
        .max()
        .unwrap_or(0);
    require(
        request_capacity <= MAX_BATCH_BYTES,
        warm,
        "allocate",
        "pipeline request exceeds 64 MiB",
    )?;
    let response_capacity = queries
        .iter()
        .map(|pair| pair.expected.len())
        .max()
        .unwrap_or(0);
    let mut state = Buffers {
        stream,
        request: zero_bytes(request_capacity, warm)?,
        response: zero_bytes(response_capacity, warm)?,
        histogram: Histogram::new(warm)?,
        next_query: client % query_count,
    };
    state.request.clear();
    let mut warm_counts = Counts::new(query_count);
    let warm_end = Instant::now() + PHASE_TIMEOUT;
    let warm_ops = warm_commands(query_count, pipeline) as u64;
    while warm_counts.ops < warm_ops {
        state.batch(
            &queries,
            pipeline,
            &mut warm_counts,
            &abort,
            warm,
            None,
            Some(warm_end),
        )?;
    }
    events
        .send(Event::Ready(Ready {
            client,
            warm_counts,
            request_capacity: state.request.capacity(),
            response_capacity: state.response.capacity(),
            cycle_start_query: client % query_count,
        }))
        .map_err(|error| Failure::new(warm, "ready-channel", error))?;
    let (start, end) = match commands.recv() {
        Ok(Control::Start { start, end }) => (start, end),
        Ok(Control::Release) | Err(_) => return Ok(()),
    };
    let at = Location {
        client: Some(client),
        ..Location::phase("measurement")
    };
    let mut counts = Counts::new(query_count);
    let mut failure = None;
    loop {
        match state.batch(&queries, pipeline, &mut counts, &abort, at, Some(end), None) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    let finished = Instant::now();
    let report = Finished {
        client,
        counts,
        finished,
        histogram: state.histogram.raw(),
        p99: state.histogram.p99(),
        error: failure,
    };
    events
        .send(Event::Finished(report))
        .map_err(|error| Failure::new(at, "finished-channel", error))?;
    match commands.recv() {
        Ok(Control::Release) | Err(_) => {}
        Ok(Control::Start { .. }) => {
            return Err(Failure::new(at, "release-channel", "duplicate Start"));
        }
    }
    // These resources intentionally survive the measured JSON/stdin barrier.
    std::hint::black_box((
        &state.stream,
        &state.request,
        &state.response,
        &state.histogram,
    ));
    std::hint::black_box(start);
    Ok(())
}

fn panic_text(payload: Box<dyn Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else {
        "worker panicked with a non-string payload".to_owned()
    }
}

struct Workers {
    controls: Vec<Sender<Control>>,
    handles: Vec<JoinHandle<Result<()>>>,
    abort: Arc<AtomicBool>,
    sockets: Sockets,
}
impl Workers {
    fn new() -> Self {
        Self {
            controls: Vec::new(),
            handles: Vec::new(),
            abort: Arc::new(AtomicBool::new(false)),
            sockets: Arc::new(Mutex::new(Vec::new())),
        }
    }
    fn spawn(
        &mut self,
        client: usize,
        address: SocketAddr,
        pipeline: usize,
        queries: Arc<[Pair]>,
        events: Sender<Event>,
    ) -> Result<()> {
        let (send, receive) = mpsc::channel();
        let abort = Arc::clone(&self.abort);
        let sockets = Arc::clone(&self.sockets);
        let handle = thread::Builder::new()
            .name(format!("tcp-capacity-{client}"))
            .spawn(move || {
                let result = catch_unwind(AssertUnwindSafe(|| {
                    worker(
                        client, address, pipeline, queries, receive, &events, abort, sockets,
                    )
                }));
                let result = result.unwrap_or_else(|payload| {
                    Err(Failure::new(
                        Location {
                            client: Some(client),
                            ..Location::phase("worker")
                        },
                        "panic",
                        panic_text(payload),
                    ))
                });
                if let Err(error) = &result {
                    let _ = events.send(Event::Fatal(error.clone()));
                }
                result
            })
            .map_err(|error| {
                Failure::new(
                    Location {
                        client: Some(client),
                        ..Location::phase("startup")
                    },
                    "spawn",
                    error,
                )
            })?;
        self.controls.push(send);
        self.handles.push(handle);
        Ok(())
    }
    fn cancel_io(&self) {
        self.abort.store(true, Ordering::Relaxed);
        for stream in self
            .sockets
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
    fn stop(&mut self) -> Vec<Failure> {
        self.abort.store(true, Ordering::Relaxed);
        for control in &self.controls {
            let _ = control.send(Control::Release);
        }
        self.cancel_io();
        let mut failures = Vec::new();
        for handle in self.handles.drain(..) {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => failures.push(error),
                Err(payload) => failures.push(Failure::new(
                    Location::phase("join"),
                    "panic",
                    panic_text(payload),
                )),
            }
        }
        self.sockets
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        failures
    }
}
impl Drop for Workers {
    fn drop(&mut self) {
        // Covers partial spawn, warmup failure, both stdin EOFs, stdout errors,
        // event timeouts and unwinding. Cleanup never waits for a fixed quorum.
        let _ = self.stop();
    }
}

fn emit(value: Value, phase: &'static str) -> Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{value}")
        .and_then(|()| output.flush())
        .map_err(|error| Failure::new(Location::phase(phase), "stdout", error))
}

fn resume(phase: &'static str) -> Result<()> {
    // A bounded barrier token; EOF is an error and releases all workers via Drop.
    let mut input = io::stdin().lock();
    let mut byte = [0u8; 1];
    input
        .read_exact(&mut byte)
        .map_err(|error| Failure::new(Location::phase(phase), "stdin", error))?;
    if byte[0] == b'\r' {
        input
            .read_exact(&mut byte)
            .map_err(|error| Failure::new(Location::phase(phase), "stdin", error))?;
    }
    require(
        byte[0] == b'\n',
        Location::phase(phase),
        "stdin",
        "expected one newline barrier token",
    )
}

fn event(
    receiver: &Receiver<Event>,
    deadline: Instant,
    phase: &'static str,
    missing: &[usize],
) -> Result<Event> {
    receiver
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|error| {
            Failure::new(
                Location::phase(phase),
                "event-channel",
                format!("waiting for client IDs {missing:?}: {error}"),
            )
        })
}

fn control_exchange(
    stream: &mut TcpStream,
    pair: &Pair,
    buffer: &mut [u8],
    phase: &'static str,
    index: usize,
    deadline: Instant,
) -> Result<()> {
    let at = Location {
        query: Some(index),
        ..Location::phase(phase)
    };
    let cancel = AtomicBool::new(false);
    let deadline = deadline.min(Instant::now() + IO_TIMEOUT);
    write_all(stream, &pair.request, &cancel, deadline, at)?;
    let actual = &mut buffer[..pair.expected.len()];
    read_exact(stream, actual, &cancel, deadline, at)?;
    verify(actual, &pair.expected, at)
}

fn run() -> Result<()> {
    let at = Location::phase("arguments");
    let args: Vec<_> = std::env::args().collect();
    require(
        args.len() == 6,
        at,
        "usage",
        "tcp_pipeline_driver address plan.json clients pipeline duration_ms",
    )?;
    let address: SocketAddr = args[1]
        .parse::<SocketAddr>()
        .map_err(|error| Failure::new(at, "address", error))?;
    let clients: usize = args[3]
        .parse::<usize>()
        .map_err(|error| Failure::new(at, "clients", error))?;
    let pipeline: usize = args[4]
        .parse::<usize>()
        .map_err(|error| Failure::new(at, "pipeline", error))?;
    let millis: u64 = args[5]
        .parse::<u64>()
        .map_err(|error| Failure::new(at, "duration", error))?;
    require(
        matches!(clients, 1 | 8),
        at,
        "clients",
        "clients must be 1 or 8",
    )?;
    require(
        matches!(pipeline, 1 | 16),
        at,
        "pipeline",
        "pipeline must be 1 or 16",
    )?;
    require(
        (1..=3_600_000).contains(&millis),
        at,
        "duration",
        "duration_ms must be in 1..=3600000",
    )?;
    let Plan {
        label,
        oracle,
        verified_fields,
        seed,
        queries,
        post,
    } = load_plan(&args[2])?;
    let mut query_hash = FNV_OFFSET;
    for pair in queries.iter() {
        hash_part(&mut query_hash, &pair.request);
    }
    let query_digest = format!("{query_hash:016x}");
    let query_digests: Vec<_> = queries
        .iter()
        .map(|pair| format!("{:016x}", digest(&pair.request)))
        .collect();
    let response_digests: Vec<_> = queries
        .iter()
        .map(|pair| format!("{:016x}", pair.response_digest))
        .collect();
    let response_lengths: Vec<_> = queries.iter().map(|pair| pair.expected.len()).collect();
    let query_count = queries.len();
    let response_counts = vec![1usize; query_count];
    let warm_ops = warm_commands(query_count, pipeline) as u64;
    let mut seed_hash = FNV_OFFSET;
    for pair in &seed {
        hash_part(&mut seed_hash, &pair.request);
        hash_part(&mut seed_hash, &pair.expected);
    }
    let seed_count = seed.len();
    let control_capacity = seed
        .iter()
        .chain(&post)
        .map(|pair| pair.expected.len())
        .max()
        .unwrap_or(0);
    let mut control_buffer = zero_bytes(control_capacity, Location::phase("control"))?;
    let mut control = connect(address, Location::phase("seed"))?;
    let seed_end = Instant::now() + SEED_TIMEOUT;
    for (index, pair) in seed.into_iter().enumerate() {
        control_exchange(
            &mut control,
            &pair,
            &mut control_buffer,
            "seed",
            index,
            seed_end,
        )?;
    }
    // Seed vectors and the parsed JSON tree are now dropped; allocator RSS may
    // retain their pages. The immutable query cycle is shared by all workers.
    let mut aggregate = Histogram::new(Location::phase("aggregate"))?;
    let (send, receive) = mpsc::channel();
    let mut workers = Workers::new();
    for client in 0..clients {
        workers.spawn(
            client,
            address,
            pipeline,
            Arc::clone(&queries),
            send.clone(),
        )?;
    }
    drop(send);
    let ready_end = Instant::now() + PHASE_TIMEOUT;
    let mut ready: Vec<Option<Ready>> = (0..clients).map(|_| None).collect();
    while ready.iter().any(Option::is_none) {
        let missing: Vec<_> = ready
            .iter()
            .enumerate()
            .filter_map(|(id, item)| item.is_none().then_some(id))
            .collect();
        match event(&receive, ready_end, "warmup", &missing)? {
            Event::Ready(item) => {
                let client = item.client;
                require(
                    client < clients && ready[client].is_none(),
                    Location::phase("warmup"),
                    "ready",
                    "duplicate/invalid worker ID",
                )?;
                require(
                    item.warm_counts.ops == warm_ops
                        && item.warm_counts.query_counts.len() == query_count
                        && item
                            .warm_counts
                            .query_counts
                            .iter()
                            .all(|count| *count == warm_ops / query_count as u64),
                    Location::phase("warmup"),
                    "ready",
                    "warmup did not cover complete aligned query cycles",
                )?;
                ready[client] = Some(item);
            }
            Event::Fatal(error) => return Err(error),
            Event::Finished(_) => {
                return Err(Failure::new(
                    Location::phase("warmup"),
                    "event",
                    "worker finished before Start",
                ));
            }
        }
    }
    let ready_rows: Vec<_> = ready.iter().flatten().map(Ready::value).collect();
    emit(
        json!({
            "event": "ready", "label": label, "surface": "tcp", "clients": clients, "pipeline": pipeline,
            "worker_connections": clients, "control_connections": 1,
            "queries": query_count, "seed_verified_ops": seed_count,
            "preflight_verified_ops": clients as u64 * warm_ops,
            "preflight_complete_cycles_per_client": warm_ops / query_count as u64,
            "oracle": oracle, "verified_fields": verified_fields,
            "query_digest": query_digest, "query_digests": query_digests,
            "response_digests": response_digests, "response_counts": response_counts,
            "response_count_unit": "complete RESP2 frames per query",
            "response_lengths": response_lengths, "seed_digest": format!("{seed_hash:016x}"),
            "digest_algorithm": "FNV-1a-64 with u64 little-endian length framing; full bytes are the verifier",
            "latency_unit": "one command: before its whole batch write to its own response read and byte verification",
            "latency_preparation": "batch assembly precedes the latency clock but is included in total elapsed and process CPU",
            "load_model": "closed-loop fixed pipeline; no new batch after the common deadline",
            "cycle": "fixed queries, rotated by client ID; complete in-flight batches are drained",
            "histogram_bins": HISTOGRAM_BINS, "workers": ready_rows, "verified": true,
            "client_memory": "bounded shared queries, one batch/response buffer and fixed histogram per worker; no samples grow with duration",
            "plan_bounds_bytes": {"file": MAX_PLAN_BYTES, "frame": MAX_FRAME_BYTES, "batch": MAX_BATCH_BYTES},
            "read_only_scope": "queries and post; the separate control connection executes seed once before worker startup",
            "barriers": "newline starts measurement; second newline releases retained worker sockets/buffers",
            "timeouts": {"socket_ms": IO_TIMEOUT.as_millis(), "phase_ms": PHASE_TIMEOUT.as_millis(),
                         "io": "absolute batch deadline checked between syscalls; fixed socket timeout bounds a blocked syscall"},
        }),
        "ready",
    )?;
    resume("ready")?;
    let start = Instant::now();
    let end = start + Duration::from_millis(millis);
    for (client, channel) in workers.controls.iter().enumerate() {
        channel
            .send(Control::Start { start, end })
            .map_err(|error| {
                Failure::new(
                    Location {
                        client: Some(client),
                        ..Location::phase("start")
                    },
                    "start-channel",
                    error,
                )
            })?;
    }
    let mut reports: Vec<Option<Finished>> = (0..clients).map(|_| None).collect();
    let mut primary_error = None;
    while reports.iter().any(Option::is_none) {
        let missing: Vec<_> = reports
            .iter()
            .enumerate()
            .filter_map(|(id, item)| item.is_none().then_some(id))
            .collect();
        match event(&receive, end + PHASE_TIMEOUT, "measurement", &missing)? {
            Event::Finished(item) => {
                let client = item.client;
                require(
                    client < clients && reports[client].is_none(),
                    Location::phase("measurement"),
                    "finished",
                    "duplicate/invalid worker ID",
                )?;
                if let Some(error) = &item.error {
                    primary_error.get_or_insert_with(|| error.clone());
                    workers.cancel_io();
                }
                reports[client] = Some(item);
            }
            Event::Fatal(error) => return Err(error),
            Event::Ready(_) => {
                return Err(Failure::new(
                    Location::phase("measurement"),
                    "event",
                    "duplicate Ready after Start",
                ));
            }
        }
    }
    let reports: Vec<_> = reports.into_iter().flatten().collect();
    let mut total_ops = 0u64;
    let mut query_counts = vec![0u64; query_count];
    let mut finished = start;
    let mut errors = Vec::new();
    let mut all_clients_participated = true;
    for report in &reports {
        let at = Location {
            client: Some(report.client),
            ..Location::phase("aggregate")
        };
        let samples: u64 = report.histogram.iter().map(|(_, count)| *count).sum();
        require(
            samples == report.counts.ops
                && report.counts.query_counts.len() == query_count
                && report.counts.query_counts.iter().sum::<u64>() == report.counts.ops,
            at,
            "counts",
            "worker operations, per-query counts and histogram disagree",
        )?;
        if report.error.is_none() {
            require(
                report.counts.sent_batches == report.counts.completed_batches
                    && report.counts.completed_batches.checked_mul(pipeline as u64)
                        == Some(report.counts.ops),
                at,
                "counts",
                "successful worker did not drain every sent pipeline batch",
            )?;
        }
        aggregate.merge(&report.histogram, at)?;
        total_ops = total_ops
            .checked_add(report.counts.ops)
            .ok_or_else(|| Failure::new(at, "counts", "total operation count overflow"))?;
        for (all, local) in query_counts.iter_mut().zip(&report.counts.query_counts) {
            *all = all
                .checked_add(*local)
                .ok_or_else(|| Failure::new(at, "counts", "per-query count overflow"))?;
        }
        finished = finished.max(report.finished);
        all_clients_participated &= report.counts.ops != 0;
        if let Some(error) = &report.error {
            errors.push(error.value());
        }
    }
    require(
        aggregate.count == total_ops,
        Location::phase("aggregate"),
        "histogram",
        "global bucket count differs from total operations",
    )?;
    let elapsed_ns = ns(finished.duration_since(start));
    let verified =
        errors.is_empty() && all_clients_participated && total_ops != 0 && elapsed_ns != 0;
    let worker_rows: Vec<_> = reports.iter().map(|report| report.value(start)).collect();
    // Timing ends when the last worker completes its measurement loop, before summaries.
    // The external post-report CPU sample also includes bounded reporting work.
    emit(
        json!({
            "event": "measured", "label": label, "clients": clients, "pipeline": pipeline,
            "ops": total_ops, "elapsed_ns": elapsed_ns,
            "ops_per_second": if elapsed_ns == 0 { 0.0 } else { total_ops as f64 * 1e9 / elapsed_ns as f64 },
            "query_counts": query_counts, "histogram": aggregate.raw(), "p99_ns": aggregate.p99(),
            "workers": worker_rows, "verified": verified, "all_replies_verified": verified,
            "all_clients_participated": all_clients_participated,
            "errors": errors, "primary_error": primary_error.as_ref().map(Failure::value),
            "query_digest": query_digest, "query_digests": query_digests,
            "response_digests": response_digests, "response_counts": response_counts,
            "response_lengths": response_lengths,
            "load_model": "closed-loop; latency includes pipeline queueing and full reply validation",
            "elapsed_scope": "common Start before broadcast through the last completed worker, including final in-flight batch",
            "cpu_sampling_scope": "external before-Start/after-report interval also includes coordination and reporting",
            "memory_sampling_scope": "worker connections, request/response buffers and histograms retained until second newline",
        }),
        "measured",
    )?;
    resume("measured")?;
    let join_errors = workers.stop();
    if let Some(error) = join_errors.into_iter().next() {
        return Err(error);
    }
    require(
        verified,
        Location::phase("measurement"),
        "verification",
        "measurement failed or at least one client completed no commands; inspect measured errors/counts",
    )?;
    let post_end = Instant::now() + PHASE_TIMEOUT;
    for (index, pair) in post.iter().enumerate() {
        control_exchange(
            &mut control,
            pair,
            &mut control_buffer,
            "post",
            index,
            post_end,
        )?;
    }
    emit(
        json!({
            "event": "done", "label": label, "verified": true, "post_verified_ops": post.len(),
            "query_digest": query_digest, "response_digests": response_digests,
        }),
        "done",
    )
}

fn main() {
    if let Err(error) = run() {
        let detail = error.value();
        let _ = emit(
            json!({"event": "error", "verified": false, "error": detail}),
            "error",
        );
        let _ = emit(
            json!({"event": "done", "verified": false, "error": error.value()}),
            "done",
        );
        std::process::exit(1);
    }
}
