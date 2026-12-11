//! Session G: identical public workloads across Native, EmbeddedCommands and TCP.
//! Compile three ways: no cfg, --cfg embedded_commands, or --cfg wire_only.
//! The controller owns process-clock sampling and CPU affinity at the barriers.
#[cfg(not(wire_only))]
use nazo_state::{
    ByteStore, DurableStore, FixedClock, WriteStore,
    native::{
        Native, NativeBackend,
        probabilistic::{Sketch, TopK},
        timeseries::{Duplicate, SeriesOptions, SeriesWrite},
    },
};
use std::{
    io::{self, BufRead, BufReader, Cursor, Read, Write},
    net::TcpStream,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const KEY_TS: &[u8] = b"g:series";
const KEY_TOPK: &[u8] = b"g:topk";
const KEY_KV: &[u8] = b"g:kv";
const KEY_HLL: &[u8] = b"g:hll";
const VALUE_X: &[u8] = b"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
const VALUE_Y: &[u8] = b"yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy";
const DURABLE_TAIL: &[u8] = b"session-g-final-ack-value-17";
const OWNER: &[u8] = b"heavy-owner";
const INTRUDER: &[u8] = b"collision-item";
const INITIAL_COUNT: u32 = 100_000;
type Sample = (u64, f64);

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).map_or(default, |v| v.parse().expect("integer setting"))
}
fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x100_0000_01b3)
}
fn bytes_checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| mix(h, u64::from(b)))
}
fn samples_checksum(samples: &[Sample]) -> u64 {
    samples.iter().fold(0xcbf2_9ce4_8422_2325, |h, &(t, v)| mix(mix(h, t), v.to_bits()))
}

enum Op {
    Delete(&'static [u8], bool),
    KvSet(&'static [u8]),
    KvGet(&'static [u8]),
    HllAdd { items: Arc<Vec<Vec<u8>>>, changed: bool },
    HllCount(u64),
    HllBytes(Option<Arc<Vec<u8>>>),
    TsCreate,
    TsAdd(Sample),
    TsRange(Arc<Vec<Sample>>),
    TsAggregate { width: u64, expected: Arc<Vec<Sample>> },
    TopKCreate { width: u32, depth: u32, decay: f64 },
    TopKAdd { item: &'static [u8], amount: u32, evicted: Option<&'static [u8]> },
    TopKCount { owner: u32, intruder: u32 },
    TopKSnapshot(PathBuf),
}
struct Step {
    op: Op,
    argv: Vec<Vec<u8>>,
    frame: Vec<u8>,
}
impl Step {
    fn new(op: Op) -> Self {
        let argv: Vec<Vec<u8>> = match &op {
            Op::Delete(key, _) => vec![b"DEL".to_vec(), key.to_vec()],
            Op::KvSet(value) => vec![b"SET".to_vec(), KEY_KV.to_vec(), value.to_vec()],
            Op::KvGet(_) => vec![b"GET".to_vec(), KEY_KV.to_vec()],
            Op::HllAdd { items, .. } => [vec![b"PFADD".to_vec(), KEY_HLL.to_vec()], items.as_ref().clone()].concat(),
            Op::HllCount(_) => vec![b"PFCOUNT".to_vec(), KEY_HLL.to_vec()],
            Op::HllBytes(_) => vec![b"GET".to_vec(), KEY_HLL.to_vec()],
            Op::TsCreate => [b"TS.CREATE".as_slice(), KEY_TS, b"ENCODING", b"COMPRESSED", b"CHUNK_SIZE", b"4096", b"DUPLICATE_POLICY", b"LAST"].iter().map(|v| v.to_vec()).collect(),
            Op::TsAdd((t, v)) => vec![b"TS.ADD".to_vec(), KEY_TS.to_vec(), t.to_string().into_bytes(), if v.is_nan() { b"nan".to_vec() } else { v.to_string().into_bytes() }],
            Op::TsRange(_) => [b"TS.RANGE".as_slice(), KEY_TS, b"-", b"+"].iter().map(|v| v.to_vec()).collect(),
            Op::TsAggregate { width, .. } => vec![b"TS.RANGE".to_vec(), KEY_TS.to_vec(), b"-".to_vec(), b"+".to_vec(), b"AGGREGATION".to_vec(), b"twa".to_vec(), width.to_string().into_bytes()],
            Op::TopKCreate { width, depth, decay } => vec![b"TOPK.RESERVE".to_vec(), KEY_TOPK.to_vec(), b"1".to_vec(), width.to_string().into_bytes(), depth.to_string().into_bytes(), decay.to_string().into_bytes()],
            Op::TopKAdd { item, amount, .. } => vec![b"TOPK.INCRBY".to_vec(), KEY_TOPK.to_vec(), item.to_vec(), amount.to_string().into_bytes()],
            Op::TopKCount { .. } => [b"TOPK.COUNT".as_slice(), KEY_TOPK, OWNER, INTRUDER].iter().map(|v| v.to_vec()).collect(),
            Op::TopKSnapshot(_) => vec![b"DUMP".to_vec(), KEY_TOPK.to_vec()],
        };
        let mut frame = format!("*{}\r\n", argv.len()).into_bytes();
        for arg in &argv {
            write!(&mut frame, "${}\r\n", arg.len()).unwrap();
            frame.extend_from_slice(arg);
            frame.extend_from_slice(b"\r\n");
        }
        Self { op, argv, frame }
    }
}

#[derive(Debug)]
enum Resp {
    Simple(Vec<u8>),
    Bulk(Vec<u8>),
    Integer(i64),
    Nil,
    Array(Vec<Resp>),
}
fn read_resp(reader: &mut impl BufRead) -> io::Result<Resp> {
    let mut prefix = [0];
    reader.read_exact(&mut prefix)?;
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\r\n") { return Err(invalid("incomplete RESP line")); }
    line.truncate(line.len() - 2);
    let integer = || -> io::Result<i64> {
        std::str::from_utf8(&line).map_err(|_| invalid("non-UTF8 RESP integer"))?
            .parse().map_err(|_| invalid("invalid RESP integer"))
    };
    match prefix[0] {
        b'+' => Ok(Resp::Simple(line)),
        b'-' => Err(invalid(format!("server error: {}", String::from_utf8_lossy(&line)))),
        b':' => Ok(Resp::Integer(integer()?)),
        b'$' => {
            let n = integer()?;
            if n == -1 { return Ok(Resp::Nil); }
            let n = usize::try_from(n).map_err(|_| invalid("negative bulk length"))?;
            if n > 256 * 1024 * 1024 { return Err(invalid("reply too large")); }
            let mut value = vec![0; n];
            reader.read_exact(&mut value)?;
            let mut end = [0; 2];
            reader.read_exact(&mut end)?;
            if end != *b"\r\n" { return Err(invalid("bulk terminator")); }
            Ok(Resp::Bulk(value))
        }
        b'*' => {
            let n = integer()?;
            if n == -1 { return Ok(Resp::Nil); }
            let n = usize::try_from(n).map_err(|_| invalid("negative array length"))?;
            if n > 1_000_000 { return Err(invalid("array too large")); }
            let rows = (0..n).map(|_| read_resp(reader)).collect::<io::Result<Vec<_>>>()?;
            Ok(Resp::Array(rows))
        }
        _ => Err(invalid("unexpected RESP2 tag")),
    }
}
fn validate_rows(rows: &[Sample], expected: &[Sample]) -> io::Result<u64> {
    if rows.len() != expected.len() || !rows.iter().zip(expected).all(|(a, b)| a.0 == b.0 && a.1.to_bits() == b.1.to_bits()) {
        return Err(invalid(format!("sample mismatch: actual {} expected {}", rows.len(), expected.len())));
    }
    Ok(samples_checksum(rows))
}
fn validate_reply(op: &Op, reply: Resp) -> io::Result<u64> {
    match (op, reply) {
        (Op::Delete(_, existed), Resp::Integer(n)) if n == i64::from(*existed) => Ok(n as u64),
        (Op::TsCreate | Op::TopKCreate { .. } | Op::KvSet(_), Resp::Simple(v)) if v == b"OK" => Ok(bytes_checksum(&v)),
        (Op::KvGet(expected), Resp::Bulk(v)) if v == *expected => Ok(bytes_checksum(&v)),
        (Op::HllAdd { changed, .. }, Resp::Integer(n)) if n == i64::from(*changed) => Ok(n as u64),
        (Op::HllCount(expected), Resp::Integer(n)) if n >= 0 && n as u64 == *expected => Ok(*expected),
        (Op::HllBytes(Some(expected)), Resp::Bulk(value)) if value == **expected => Ok(bytes_checksum(&value)),
        (Op::HllBytes(None), Resp::Nil) => Ok(0),
        (Op::TsAdd((timestamp, _)), Resp::Integer(n)) if n >= 0 && n as u64 == *timestamp => Ok(*timestamp),
        (Op::TopKAdd { evicted: None, .. }, Resp::Array(rows)) if matches!(rows.as_slice(), [Resp::Nil]) => Ok(0),
        (Op::TopKAdd { evicted: Some(expected), .. }, Resp::Array(rows)) if matches!(rows.as_slice(), [Resp::Bulk(actual)] if actual.as_slice() == *expected) => Ok(bytes_checksum(expected)),
        (Op::TopKCount { owner, intruder }, Resp::Array(rows)) => {
            if !matches!(rows.as_slice(), [Resp::Integer(a), Resp::Integer(b)] if *a == i64::from(*owner) && *b == i64::from(*intruder)) {
                return Err(invalid(format!("TopK counts mismatch: {rows:?}")));
            }
            Ok(mix(u64::from(*owner), u64::from(*intruder)))
        }
        (Op::TopKSnapshot(path), Resp::Bulk(value)) => {
            std::fs::write(path, &value)?;
            Ok(bytes_checksum(&value))
        }
        (Op::TsRange(expected) | Op::TsAggregate { expected, .. }, Resp::Array(rows)) => {
            let rows = rows.into_iter().map(|r| {
                let Resp::Array(mut parts) = r else { return Err(invalid("sample array")); };
                if parts.len() != 2 { return Err(invalid("sample arity")); }
                let value = match parts.pop() {
                    Some(Resp::Bulk(value) | Resp::Simple(value)) => value,
                    other => return Err(invalid(format!("sample value: {other:?}"))),
                };
                let Some(Resp::Integer(timestamp)) = parts.pop() else { return Err(invalid("sample timestamp")); };
                if timestamp < 0 { return Err(invalid("negative timestamp")); }
                let value = std::str::from_utf8(&value).map_err(|_| invalid("sample number UTF8"))?
                    .parse::<f64>().map_err(|_| invalid("sample number"))?;
                Ok((timestamp as u64, value))
            }).collect::<io::Result<Vec<_>>>()?;
            validate_rows(&rows, expected)
        }
        (_, reply) => Err(invalid(format!("unexpected reply: {reply:?}"))),
    }
}

#[cfg(not(wire_only))]
fn native_step<B: NativeBackend>(db: &Native<B>, step: &Step) -> io::Result<u64> {
    match &step.op {
        Op::Delete(key, expected) => {
            if db.del(key)? != *expected { return Err(invalid("native DEL mismatch")); }
            Ok(u64::from(*expected))
        }
        Op::KvSet(value) => { db.set(KEY_KV, value)?; Ok(bytes_checksum(b"OK")) },
        Op::KvGet(expected) => {
            let value = db.get(KEY_KV)?.ok_or_else(|| invalid("missing KV"))?;
            if value != *expected { return Err(invalid("KV value mismatch")); }
            Ok(bytes_checksum(&value))
        }
        Op::HllAdd { items, changed } => {
            let mut elements = [&[][..]; 14];
            if items.len() > elements.len() { return Err(invalid("HLL PFADD chunk limit")); }
            for (dest, value) in elements.iter_mut().zip(items.iter()) { *dest = value; }
            let actual = db.pfadd(KEY_HLL, &elements[..items.len()])?;
            if actual != *changed { return Err(invalid("native PFADD mismatch")); }
            Ok(u64::from(actual))
        }
        Op::HllCount(expected) => {
            let actual = db.pfcount(KEY_HLL)?;
            if actual != *expected { return Err(invalid("native PFCOUNT frozen estimate mismatch")); }
            Ok(actual)
        }
        Op::HllBytes(expected) => {
            let actual = db.get(KEY_HLL)?;
            if actual.as_deref() != expected.as_ref().map(|v| v.as_slice()) { return Err(invalid("native HLL encoding mismatch")); }
            Ok(actual.as_deref().map_or(0, bytes_checksum))
        }
        Op::TsCreate => {
            db.ts_configure(KEY_TS, &SeriesOptions { chunk_size: Some(4096), compressed: Some(true), duplicate: Some(Duplicate::Last), ..Default::default() }, true)?;
            Ok(bytes_checksum(b"OK"))
        }
        Op::TsAdd(sample) => {
            let got = db.ts_add(KEY_TS, *sample, &SeriesOptions::default(), None, SeriesWrite::Add)?;
            if got != sample.0 { return Err(invalid("native TS.ADD mismatch")); }
            Ok(got)
        }
        Op::TsRange(expected) => db.ts_read_samples(KEY_TS, |series| {
            let rows = series.samples().collect::<io::Result<Vec<_>>>()?;
            validate_rows(&rows, expected)
        }),
        Op::TsAggregate { width, expected } => db.ts_read_samples(KEY_TS, |series| {
            let rows = series.samples().collect::<io::Result<Vec<_>>>()?;
            let actual = twa_buckets(&rows, *width, nazo_state::native::timeseries::aggregate::weighted_average);
            validate_rows(&actual, expected)
        }),
        Op::TopKCreate { width, depth, decay } => {
            let mut topk = TopK::new(1, *width, *depth, *decay)?;
            topk.set_seed(0x0123_4567_89ab_cdef);
            db.sketch_create(KEY_TOPK, Sketch::TopK(topk))?;
            Ok(bytes_checksum(b"OK"))
        }
        Op::TopKAdd { item, amount, evicted } => db.sketch_update(KEY_TOPK, b'K', || Err(invalid("missing TopK")), |sketch| {
            let Sketch::TopK(topk) = sketch else { return Err(invalid("wrong TopK kind")); };
            // Seed once at creation, then persist and advance the real random state.
            // Resetting the seed on every collision command would repeatedly encode
            // identical bytes and could exercise an unrelated same-value fast path.
            let got = topk.add(item, *amount);
            if got.as_deref() != *evicted { return Err(invalid("unexpected TopK eviction")); }
            Ok(got.as_deref().map_or(0, bytes_checksum))
        }),
        Op::TopKCount { owner, intruder } => db.sketch_read(KEY_TOPK, b'K', |sketch| {
            let Some(Sketch::TopK(topk)) = sketch else { return Err(invalid("missing TopK")); };
            if topk.count(OWNER) != *owner || topk.count(INTRUDER) != *intruder { return Err(invalid("native TopK counts mismatch")); }
            Ok(mix(u64::from(*owner), u64::from(*intruder)))
        }),
        Op::TopKSnapshot(path) => db.sketch_read(KEY_TOPK, b'K', |sketch| {
            let value = sketch.ok_or_else(|| invalid("missing TopK"))?.encode()?;
            std::fs::write(path, &value)?;
            Ok(bytes_checksum(&value))
        }),
    }
}

struct Plan {
    setup: Vec<Step>,
    batch: Vec<Step>,
    samples: Arc<Vec<Sample>>,
    topk: bool,
    kv: bool,
    hll: Option<HllState>,
    matched: bool,
    initial_count: u32,
    increment: u32,
    primary_commands: usize,
}
struct HllState {
    count: u64,
    encoded: Option<Arc<Vec<u8>>>,
    elements: usize,
}
fn make_samples(count: usize, irregular: bool) -> Vec<Sample> {
    let mut random = 0x6a09_e667_f3bc_c909_u64;
    let mut timestamp = 1;
    (0..count).map(|i| {
        if !irregular { return (i as u64 * 1000 + 1, (i % 17) as f64 / 8.); }
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        timestamp += 1 + random % 91;
        let exponent = (1013 + i % 21) as u64;
        let value = f64::from_bits((random & (1 << 63)) | (exponent << 52) | (random & ((1 << 52) - 1)));
        (timestamp, value)
    }).collect()
}
// Frozen pre-candidate oracle. It runs only while preparing expected query results.
fn materialized_twa(rows: &[Sample], begin: usize, end: usize, lo: u64, hi: u64) -> f64 {
    let mut points = Vec::new();
    if let Some(s) = rows[..begin].iter().rev().find(|s| !s.1.is_nan()) { points.push(*s); }
    points.extend(rows[begin..end].iter().copied().filter(|s| !s.1.is_nan()));
    if let Some(s) = rows[end..].iter().find(|s| !s.1.is_nan()) { points.push(*s); }
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return f64::NAN; };
    if first.0 == last.0 || hi <= first.0 { return first.1; }
    if lo >= last.0 { return last.1; }
    let (lo, hi) = (lo.max(first.0), hi.min(last.0));
    let mut area = 0.;
    for pair in points.windows(2) {
        let [(a, v), (b, w)] = *pair else { unreachable!() };
        let (left, right) = (lo.max(a), hi.min(b));
        if right < left { continue; }
        let at = |time: u64| v + (w - v) * (time - a) as f64 / (b - a) as f64;
        if lo == hi { return at(left); }
        area += (at(left) + at(right)) * 0.5 * (right - left) as f64;
    }
    area / (hi - lo) as f64
}
fn twa_buckets(rows: &[Sample], width: u64, weighted: impl Fn(&[Sample], usize, usize, u64, u64) -> f64) -> Vec<Sample> {
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return vec![]; };
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let begin = i;
        let slot = rows[i].0 / width * width;
        while i < rows.len() && rows[i].0 / width * width == slot { i += 1; }
        if rows[begin..i].iter().any(|s| !s.1.is_nan()) {
            out.push((slot, weighted(rows, begin, i, first.0.max(slot), last.0.min(slot + width))));
        }
    }
    out
}
fn plan(workload: &str) -> io::Result<Plan> {
    if workload.starts_with("hll-") { return hll_plan(workload); }
    if workload == "kv-get" || workload == "kv-set" {
        let setup = vec![Step::new(Op::Delete(KEY_KV, false)), Step::new(Op::KvSet(VALUE_X))];
        let batch = if workload == "kv-get" { vec![Step::new(Op::KvGet(VALUE_X))] }
            else { vec![Step::new(Op::KvSet(VALUE_Y)), Step::new(Op::KvSet(VALUE_X))] };
        let primary_commands = batch.len();
        return Ok(Plan { setup, batch, samples: Arc::new(vec![]), topk: false, kv: true, hll: None, matched: false, initial_count: 0, increment: 0, primary_commands });
    }
    if workload.starts_with("ts-") {
        let append = workload.starts_with("ts-append-");
        let points = setting("POINTS", if append { 128 } else { 1024 });
        if points == 0 || points > 100_000 { return Err(invalid("POINTS must be 1..=100000")); }
        let mut raw_samples = make_samples(points, workload.ends_with("irregular"));
        if workload == "ts-twa-trailing-nan" {
            for sample in raw_samples.iter_mut().skip((points / 4).max(1)) { sample.1 = f64::NAN; }
        }
        let samples = Arc::new(raw_samples);
        let mut setup = vec![Step::new(Op::Delete(KEY_TS, false)), Step::new(Op::TsCreate)];
        setup.extend(samples.iter().map(|s| Step::new(Op::TsAdd(*s))));
        let mut batch = vec![];
        let primary_commands;
        if workload.starts_with("ts-twa-") {
            let width = if workload == "ts-twa-trailing-nan" { samples.last().unwrap().0 + 1 }
                else if workload.ends_with("irregular") { 736 } else { 16_000 };
            let expected = Arc::new(twa_buckets(&samples, width, materialized_twa));
            batch.push(Step::new(Op::TsAggregate { width, expected }));
            primary_commands = 1;
        } else if workload.starts_with("ts-range-") {
            batch.push(Step::new(Op::TsRange(samples.clone())));
            primary_commands = 1;
        } else if workload.starts_with("ts-upsert-") {
            for i in 0..8.min(points) {
                let sample = samples[(i * 313) % points];
                let alternate = if sample.1 == 0. { 0.125 } else { -sample.1 };
                batch.push(Step::new(Op::TsAdd((sample.0, alternate))));
                batch.push(Step::new(Op::TsAdd(sample)));
            }
            primary_commands = batch.len();
        } else if append {
            // Finite append lifecycle; reset and creation are timed and reported as commands.
            batch.push(Step::new(Op::Delete(KEY_TS, true)));
            batch.push(Step::new(Op::TsCreate));
            batch.extend(samples.iter().map(|s| Step::new(Op::TsAdd(*s))));
            primary_commands = points;
        } else { return Err(invalid("unknown TimeSeries workload")); }
        Ok(Plan { setup, batch, samples, topk: false, kv: false, hll: None, matched: false, initial_count: 0, increment: 0, primary_commands })
    } else {
        let increment = u32::try_from(setting("INCREMENT", 1024)).map_err(|_| invalid("invalid increment"))?;
        if !(1..=100_000).contains(&increment) { return Err(invalid("INCREMENT must be 1..=100000")); }
        let (width, decay, amount, matched, certain) = match workload {
            "topk-collision-high" => (1, 0.9_f64, increment, false, false),
            "topk-collision-small" => (1, 0.9_f64, 1, false, false),
            "topk-matched" => (256, 0.9_f64, 1, true, false),
            "topk-decay-one" => (1, 1.0_f64, increment, false, true),
            _ => return Err(invalid("unknown workload")),
        };
        if !matched && !certain {
            // Same arithmetic as the established algorithm, used only to justify this deterministic oracle.
            let n = INITIAL_COUNT;
            let probability = decay.powf(255.).powf(f64::from(n / 255)) * decay.powf(f64::from(n % 255));
            if probability != 0. { return Err(invalid("collision oracle requires exact underflow to zero")); }
        }
        let initial_count = if certain { amount } else { INITIAL_COUNT };
        let setup = vec![Step::new(Op::Delete(KEY_TOPK, false)), Step::new(Op::TopKCreate { width, depth: 4, decay }), Step::new(Op::TopKAdd { item: OWNER, amount: initial_count, evicted: None })];
        // At count > 1, the first full decay leaves count=1 below the heap floor.
        // At count=1 it reaches the floor and the public reply names the eviction.
        let first_eviction = (certain && amount == 1).then_some(OWNER);
        let second_eviction = (certain && amount == 1).then_some(INTRUDER);
        let mut batch = vec![Step::new(Op::TopKAdd { item: if matched { OWNER } else { INTRUDER }, amount, evicted: first_eviction })];
        if certain { batch.push(Step::new(Op::TopKAdd { item: OWNER, amount: initial_count, evicted: second_eviction })); }
        let primary_commands = batch.len();
        Ok(Plan { setup, batch, samples: Arc::new(vec![]), topk: true, kv: false, hll: None, matched, initial_count, increment: amount, primary_commands })
    }
}
fn final_check(plan: &Plan, batches_including_warmup: u64, run: &mut impl FnMut(&Step) -> io::Result<u64>) -> io::Result<u64> {
    if let Some(hll) = &plan.hll {
        // Inspect the persisted cache bytes before PFCOUNT can refresh them.
        // Reopen must not silently repair a missing acknowledged cache write.
        let bytes = run(&Step::new(Op::HllBytes(hll.encoded.clone())))?;
        let count = run(&Step::new(Op::HllCount(hll.count)))?;
        return Ok(mix(count, bytes));
    }
    if plan.kv { return run(&Step::new(Op::KvGet(VALUE_X))); }
    if plan.topk {
        let owner = if plan.matched {
            plan.initial_count.checked_add(u32::try_from(batches_including_warmup).map_err(|_| invalid("too many matched updates"))?).ok_or_else(|| invalid("TopK matched counter overflow"))?
        } else { plan.initial_count };
        run(&Step::new(Op::TopKCount { owner, intruder: 0 }))
    } else { run(&Step::new(Op::TsRange(plan.samples.clone()))) }
}

fn hll_plan(workload: &str) -> io::Result<Plan> {
    let elements = match workload {
        "hll-cached-dense" | "hll-pfadd-existing" => 4096,
        "hll-cached-sparse" => 128,
        "hll-refresh" => 1,
        "hll-missing" => 0,
        _ => return Err(invalid("unknown HLL workload")),
    };
    let items: Vec<Vec<u8>> = (0..elements).map(|i| format!("session-g-hll-item-{i}").into_bytes()).collect();
    let mut setup = vec![Step::new(Op::Delete(KEY_HLL, false))];
    let mut oracle = frozen_hll::HyperLogLog::new();
    for (index, chunk) in items.chunks(14).enumerate() {
        let mut changed = index == 0;
        for item in chunk { changed |= oracle.add(item); }
        oracle.observe_encoding();
        setup.push(Step::new(Op::HllAdd { items: Arc::new(chunk.to_vec()), changed }));
    }
    let (count, encoded) = if elements == 0 { (0, None) } else {
        // Public PFADD builds the actual object. These independent expected
        // bytes and estimates come from frozen 3207 algorithms, never from the
        // candidate reply and never from the input's exact cardinality.
        setup.push(Step::new(Op::HllBytes(Some(Arc::new(oracle.encoded())))));
        let count = oracle.cache_count();
        let bytes = Arc::new(oracle.encoded());
        let expected_dense = elements == 4096;
        if (bytes[4] == 0) != expected_dense { return Err(invalid("HLL fixture encoding differs from declared cohort")); }
        setup.push(Step::new(Op::HllCount(count)));
        setup.push(Step::new(Op::HllBytes(Some(bytes.clone()))));
        (count, Some(bytes))
    };
    let batch = match workload {
        "hll-refresh" => vec![
            Step::new(Op::Delete(KEY_HLL, true)),
            Step::new(Op::HllAdd { items: Arc::new(items), changed: true }),
            Step::new(Op::HllCount(count)),
        ],
        "hll-pfadd-existing" => vec![Step::new(Op::HllAdd { items: Arc::new(vec![items[0].clone()]), changed: false })],
        _ => vec![Step::new(Op::HllCount(count))],
    };
    Ok(Plan { setup, batch, samples: Arc::new(vec![]), topk: false, kv: false,
        hll: Some(HllState { count, encoded, elements }), matched: false,
        initial_count: 0, increment: 0, primary_commands: 1 })
}

struct Latencies { bins: Vec<u64>, count: u64 }
impl Latencies {
    fn new() -> Self {
        let mut bins = vec![u64::MAX; 64 * 1024];
        std::hint::black_box(&bins);
        bins.fill(0);
        Self { bins, count: 0 }
    }
    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.count += 1;
    }
    fn upper(bin: usize) -> u64 {
        let shift = (bin / 1024).saturating_sub(1);
        let base = (bin - shift * 1024) as u64;
        (base << shift) | ((1_u64 << shift) - 1)
    }
    fn percentile_us(&self, percentage: u64) -> f64 {
        let mut rank = (self.count * percentage).div_ceil(100);
        for (i, count) in self.bins.iter().enumerate() {
            if rank <= *count { return Self::upper(i) as f64 / 1000.; }
            rank -= count;
        }
        unreachable!()
    }
}
fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{phase}\"}}");
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 { return Err(invalid("controller closed barrier")); }
    Ok(())
}
fn persistence_control(setup: bool, native_encoding: bool, run: &mut impl FnMut(&Step) -> io::Result<u64>) -> io::Result<()> {
    let samples = Arc::new(make_samples(17, true).into_iter().map(|(t, v)| ((1_u64 << 53) + t, v)).collect::<Vec<_>>());
    if setup {
        for key in [KEY_TS, KEY_TOPK, KEY_KV] { run(&Step::new(Op::Delete(key, false)))?; }
        run(&Step::new(Op::TsCreate))?;
        run(&Step::new(Op::KvSet(VALUE_X)))?;
        run(&Step::new(Op::TopKCreate { width: 1, depth: 4, decay: 0.9 }))?;
        run(&Step::new(Op::TopKAdd { item: OWNER, amount: INITIAL_COUNT, evicted: None }))?;
        for sample in samples.iter() { run(&Step::new(Op::TsAdd(*sample)))?; }
        for amount in [3, 5, 7, 11, 13] {
            run(&Step::new(Op::TopKAdd { item: OWNER, amount, evicted: None }))?;
            run(&Step::new(Op::TopKAdd { item: INTRUDER, amount: 3, evicted: None }))?;
        }
        run(&Step::new(Op::KvSet(VALUE_Y)))?;
        run(&Step::new(Op::KvSet(DURABLE_TAIL)))?;
    }
    let series = run(&Step::new(Op::TsRange(samples)))?;
    let kv = run(&Step::new(Op::KvGet(DURABLE_TAIL)))?;
    let counts = run(&Step::new(Op::TopKCount { owner: INITIAL_COUNT + 39, intruder: 0 }))?;
    let path = std::env::var_os("SNAPSHOT_PATH").map(PathBuf::from).ok_or_else(|| invalid("SNAPSHOT_PATH is required for persistence control"))?;
    let snapshot = run(&Step::new(Op::TopKSnapshot(path)))?;
    let encoding = if native_encoding { "native-sketch-including-rng" } else { "rdb-dump-no-rng-claim" };
    println!("{{\"durability_control\":true,\"setup\":{setup},\"not_performance\":true,\"series_samples_verified\":17,\"topk_count_verified\":100039,\"kv_tail_verified\":true,\"visible_checksum\":{},\"snapshot_checksum\":{snapshot},\"snapshot_format\":\"{encoding}\"}}", mix(mix(series, kv), counts));
    Ok(())
}
fn measure(workload: &str, milliseconds: u64, verify: Option<u64>, native_encoding: bool, mut run: impl FnMut(&Step) -> io::Result<u64>) -> io::Result<()> {
    if workload == "durability-setup" || workload == "durability-verify" {
        return persistence_control(workload == "durability-setup", native_encoding, &mut run);
    }
    let plan = plan(workload)?;
    if let Some(total) = verify {
        let checksum = final_check(&plan, total, &mut run)?;
        println!("{{\"reopen_verified\":true,\"final_checksum\":{checksum}}}");
        return Ok(());
    }
    for step in &plan.setup { run(step)?; }
    let warmup = setting("WARMUP_BATCHES", 4) as u64;
    for _ in 0..warmup { for step in &plan.batch { run(step)?; } }
    final_check(&plan, warmup, &mut run)?;
    let mut histogram = Latencies::new();
    let minimum = setting("MIN_SAMPLES", 1000) as u64;
    let maximum = setting("MAX_SAMPLES", 1_000_000) as u64;
    let hard_limit = Duration::from_millis(setting("MAX_MS", 60_000) as u64);
    let requested = Duration::from_millis(milliseconds);
    let mut checksum = 0xcbf2_9ce4_8422_2325_u64;
    barrier("ready")?;
    let start = Instant::now();
    while (start.elapsed() < requested || histogram.count < minimum) && histogram.count < maximum && start.elapsed() < hard_limit {
        let before = Instant::now();
        for step in &plan.batch { checksum = mix(checksum, run(step)?); }
        histogram.add(before.elapsed().as_nanos() as u64);
    }
    let seconds = start.elapsed().as_secs_f64();
    barrier("measured")?;
    let final_checksum = final_check(&plan, warmup + histogram.count, &mut run)?;
    if let Ok(path) = std::env::var("HISTOGRAM") {
        let mut output = String::new();
        for (i, count) in histogram.bins.iter().enumerate().filter(|(_, n)| **n != 0) {
            use std::fmt::Write as _;
            writeln!(&mut output, "{} {count}", Latencies::upper(i)).unwrap();
        }
        std::fs::write(path, output)?;
    }
    let commands = histogram.count * plan.batch.len() as u64;
    let primary = histogram.count * plan.primary_commands as u64;
    let hll_elements = plan.hll.as_ref().map_or(0, |h| h.elements);
    let hll_expected_count = plan.hll.as_ref().map_or(0, |h| h.count);
    let hll_encoding = plan.hll.as_ref().map_or("none", |h| h.encoded.as_ref().map_or("missing", |v| if v[4] == 0 { "dense" } else { "sparse" }));
    println!("{{\"workload\":\"{workload}\",\"seconds\":{seconds},\"samples\":{},\"commands\":{commands},\"primary_commands\":{primary},\"commands_per_second\":{},\"primary_commands_per_second\":{},\"p50_us\":{},\"p99_us\":{},\"minimum_samples_met\":{},\"time_target_met\":{},\"final_state_verified\":true,\"final_checksum\":{final_checksum},\"checksum\":{checksum},\"completed_batches\":{},\"batch_commands\":{},\"points\":{},\"increment\":{},\"initial_count\":{},\"hll_elements\":{hll_elements},\"hll_expected_count\":{hll_expected_count},\"hll_encoding\":\"{hll_encoding}\",\"debug_assertions\":{}}}", histogram.count, commands as f64 / seconds, primary as f64 / seconds, histogram.percentile_us(50), histogram.percentile_us(99), histogram.count >= minimum, seconds >= milliseconds as f64 / 1000., warmup + histogram.count, plan.batch.len(), plan.samples.len(), plan.increment, plan.initial_count, cfg!(debug_assertions));
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 5 { return Err(invalid("usage: driver memory|write|sync|tcp directory|port workload milliseconds [verify_completed_batches]")); }
    let mode = args[1].as_str();
    let target = &args[2];
    let workload = &args[3];
    let ms = args[4].parse().map_err(|_| invalid("invalid milliseconds"))?;
    let verify = args.get(5).map(|v| v.parse().map_err(|_| invalid("invalid verify batches"))).transpose()?;
    if mode == "tcp" {
        let port: u16 = target.parse().map_err(|_| invalid("invalid port"))?;
        let socket = TcpStream::connect(("127.0.0.1", port))?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(60)))?;
        socket.set_write_timeout(Some(Duration::from_secs(60)))?;
        let mut socket = BufReader::new(socket);
        return measure(workload, ms, verify, false, |step| {
            socket.get_mut().write_all(&step.frame)?;
            validate_reply(&step.op, read_resp(&mut socket)?)
        });
    }
    #[cfg(not(wire_only))]
    {
        let shards = nazo_state::default_shard_count();
        #[cfg(embedded_commands)]
        fn commands(runtime: nazo_state_server::EmbeddedCommands<'_>, workload: &str, ms: u64, verify: Option<u64>) -> io::Result<()> {
            let mut connection = runtime.connect(nazo_state_server::resp_codec::RespVersion::Resp2);
            measure(workload, ms, verify, false, |step| {
                let mut argv = [&[][..]; 16];
                if step.argv.len() > argv.len() { return Err(invalid("argv limit")); }
                for (dest, arg) in argv.iter_mut().zip(&step.argv) { *dest = arg; }
                let reply = connection.command(&argv[..step.argv.len()])?;
                let mut cursor = Cursor::new(reply);
                let parsed = read_resp(&mut cursor)?;
                if cursor.position() as usize != cursor.get_ref().len() { return Err(invalid("extra embedded response bytes")); }
                validate_reply(&step.op, parsed)
            })
        }
        macro_rules! run_store {
            ($store:expr, $constructor:ident) => {{
                let store = $store;
                #[cfg(embedded_commands)]
                { return commands(nazo_state_server::EmbeddedCommands::$constructor(&store), workload, ms, verify); }
                #[cfg(not(embedded_commands))]
                { let db = Native::new(&store); return measure(workload, ms, verify, true, |step| native_step(&db, step)); }
            }};
        }
        match mode {
            "memory" => run_store!(ByteStore::new(shards), memory),
            "write" => run_store!(WriteStore::open_with_shards_and_clock(target, shards, FixedClock::new())?, write),
            "sync" => run_store!(DurableStore::open_with_shards_and_clock(target, shards, FixedClock::new())?, sync),
            _ => {}
        }
    }
    Err(invalid("unsupported surface"))
}

// Frozen 3207c15d75d926846fde6d3e368d4de81a4dca3d HLL add/hash,
// estimate and encoded algorithms. Fixture generation runs outside timing.
// Only the normal public-PFADD lifecycle is modeled here; corrupt/noncanonical
// decoding is covered by the independent frozen unit-test oracle.
mod frozen_hll {
    const REGISTERS: usize = 16384;
    pub struct HyperLogLog {
        registers: Vec<u8>,
        dense: bool,
        header: [u8; 16],
    }
    impl HyperLogLog {
        pub fn new() -> Self {
            let mut header = [0; 16];
            header[..4].copy_from_slice(b"HYLL");
            header[4] = 1;
            header[15] = 128;
            Self { registers: vec![0; REGISTERS], dense: false, header }
        }
        pub fn observe_encoding(&mut self) {
            // Each real PFADD reopens the previous encoded representation;
            // once it becomes dense it remains dense on subsequent commands.
            self.dense = self.encoded()[4] == 0;
        }
        pub fn cache_count(&mut self) -> u64 {
            let count = self.estimate();
            self.header[8..16].copy_from_slice(&count.to_le_bytes());
            count
        }
        pub fn add(&mut self, value: &[u8]) -> bool {
            let hash = murmur(value);
            let index = (hash & 16383) as usize;
            let count = ((hash >> 14) | (1 << 50)).trailing_zeros() as u8 + 1;
            if count <= self.registers[index] {
                return false;
            }
            self.registers[index] = count;
            self.header[15] |= 128;
            self.dense |= count > 32;
            true
        }
        pub fn estimate(&self) -> u64 {
            let mut histogram = [0usize; 64];
            for &value in &self.registers {
                histogram[usize::from(value)] += 1
            }
            let m = REGISTERS as f64;
            let mut z = m * tau((m - histogram[51] as f64) / m);
            for count in histogram[1..=50].iter().rev() {
                z = (z + *count as f64) * 0.5
            }
            z += m * sigma(histogram[0] as f64 / m);
            (std::f64::consts::LOG2_E * 0.5 * m * m / z).round() as u64
        }
        pub fn encoded(&self) -> Vec<u8> {
            let mut sparse = Vec::new();
            if !self.dense {
                let mut i = 0;
                while i < REGISTERS {
                    let value = self.registers[i];
                    let length = self.registers[i..]
                        .iter()
                        .take_while(|&&b| b == value)
                        .count();
                    if value == 0 {
                        if length <= 64 {
                            sparse.push((length - 1) as u8)
                        } else {
                            sparse.extend([0x40 | ((length - 1) >> 8) as u8, (length - 1) as u8]);
                        }
                    } else {
                        let mut n = length;
                        while n > 0 {
                            let group = n.min(4);
                            sparse.push(0x80 | ((value - 1) << 2) | (group - 1) as u8);
                            n -= group
                        }
                    }
                    i += length;
                }
            }
            let mut out = self.header.to_vec();
            if !self.dense && sparse.len() + 16 <= 3000 {
                out[4] = 1;
                out.extend(sparse)
            } else {
                out[4] = 0;
                out.resize(12304, 0);
                for (i, &value) in self.registers.iter().enumerate() {
                    let bit = i * 6;
                    let byte = 16 + bit / 8;
                    let shift = bit % 8;
                    let packed = u16::from(value) << shift;
                    out[byte] |= packed as u8;
                    if byte + 1 < out.len() {
                        out[byte + 1] |= (packed >> 8) as u8
                    }
                }
            }
            out
        }
    }
    fn murmur(value: &[u8]) -> u64 {
        const M: u64 = 0xc6a4a7935bd1e995;
        let mut h = 0xadc83b19 ^ ((value.len() as u64).wrapping_mul(M));
        let (chunks, tail) = value.as_chunks::<8>();
        for chunk in chunks {
            let mut k = u64::from_le_bytes(*chunk).wrapping_mul(M);
            k ^= k >> 47;
            k = k.wrapping_mul(M);
            h ^= k;
            h = h.wrapping_mul(M);
        }
        let bits = tail
            .iter()
            .enumerate()
            .fold(0u64, |n, (i, &b)| n | (u64::from(b) << (8 * i)));
        if !tail.is_empty() {
            h ^= bits;
            h = h.wrapping_mul(M)
        }
        h ^= h >> 47;
        h = h.wrapping_mul(M);
        h ^ (h >> 47)
    }
    fn sigma(mut x: f64) -> f64 {
        if x == 1. {
            return f64::INFINITY;
        }
        let mut z = x;
        let mut multiplier = 1.;
        loop {
            x *= x;
            let old = z;
            z += x * multiplier;
            multiplier *= 2.;
            if z == old {
                return z;
            }
        }
    }
    fn tau(mut x: f64) -> f64 {
        if x == 0. || x == 1. {
            return 0.;
        }
        let mut z = 1. - x;
        let mut multiplier = 1.;
        loop {
            x = x.sqrt();
            let old = z;
            multiplier *= 0.5;
            z -= (1. - x).powi(2) * multiplier;
            if z == old {
                return z / 3.;
            }
        }
    }
}
