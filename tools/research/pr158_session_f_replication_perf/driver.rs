//! Completed-prefix windows with an independently checkable measured generation.
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    net::TcpStream,
    path::Path,
    time::{Duration, Instant},
};
const KEYS: usize = 64;
const WIDTH: usize = 32;
const PIPELINE: usize = 16;
const WINDOW: usize = 32;
const MIN_WINDOWS: u64 = 1000;
const MAX_SECONDS: f64 = 600.0;
const REQUEST_BOUND: u64 = 128 * 1024;
const OFFSET_BOUND: i64 = 512 * 1024;
fn fail(message: &str) -> io::Error {
    io::Error::other(message)
}
fn key(index: usize) -> Vec<u8> {
    format!("f-repl:k{index:07}").into_bytes()
}
fn wire(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    write!(out, "*{}\r\n", args.len()).unwrap();
    for arg in args {
        write!(out, "${}\r\n", arg.len()).unwrap();
        out.extend_from_slice(arg);
        out.extend_from_slice(b"\r\n");
    }
    out
}
fn value(mut number: u64) -> [u8; WIDTH] {
    let mut out = [b'0'; WIDTH];
    let mut at = WIDTH;
    while number > 0 {
        at -= 1;
        out[at] += (number % 10) as u8;
        number /= 10;
    }
    out
}
fn expected_state(generation: u64) -> [u64; KEYS] {
    std::array::from_fn(|key| {
        if generation <= key as u64 {
            0
        } else {
            generation - (generation - 1 - key as u64) % KEYS as u64
        }
    })
}
#[derive(Clone, Copy)]
enum Slot {
    Set(usize, usize),
    Get(usize, usize),
}
struct Batch {
    request: Vec<u8>,
    reply: Vec<u8>,
    slots: Vec<Slot>,
}
impl Batch {
    fn prepare(&mut self, state: &mut [u64; KEYS], generation: &mut u64) -> io::Result<()> {
        for slot in &self.slots {
            match *slot {
                Slot::Set(key, at) => {
                    *generation = generation
                        .checked_add(1)
                        .ok_or_else(|| fail("generation overflow"))?;
                    state[key] = *generation;
                    self.request[at..at + WIDTH].copy_from_slice(&value(*generation));
                }
                Slot::Get(key, at) => {
                    self.reply[at..at + WIDTH].copy_from_slice(&value(state[key]))
                }
            }
        }
        Ok(())
    }
}
fn batches(workload: &str) -> io::Result<Vec<Batch>> {
    let stride = match workload {
        "set" => 1,
        "mixed50" => 2,
        "get" => 0,
        _ => return Err(fail("invalid workload")),
    };
    let commands = KEYS * stride.max(1);
    let mut batches = Vec::new();
    for start in (0..commands).step_by(PIPELINE) {
        let mut batch = Batch {
            request: Vec::new(),
            reply: Vec::new(),
            slots: Vec::new(),
        };
        for sequence in start..start + PIPELINE {
            let write = stride > 0 && sequence % stride == 0;
            let index = if stride == 0 {
                sequence % KEYS
            } else {
                (sequence / stride + sequence % stride * 17) % KEYS
            };
            if write {
                batch
                    .request
                    .extend(wire(&[b"SET", &key(index), &value(0)]));
                batch
                    .slots
                    .push(Slot::Set(index, batch.request.len() - WIDTH - 2));
                batch.reply.extend_from_slice(b"+OK\r\n");
            } else {
                batch.request.extend(wire(&[b"GET", &key(index)]));
                batch.reply.extend_from_slice(b"$32\r\n");
                let at = batch.reply.len();
                batch.reply.extend_from_slice(&value(0));
                batch.reply.extend_from_slice(b"\r\n");
                batch.slots.push(Slot::Get(index, at));
            }
        }
        if batch.request.len() as u64 * WINDOW as u64 > REQUEST_BOUND {
            return Err(fail("data request bound"));
        }
        batches.push(batch);
    }
    Ok(batches)
}
struct Histogram {
    bins: Vec<u64>,
    count: u64,
}
impl Histogram {
    fn new() -> Self {
        let mut bins = vec![u64::MAX; 65536];
        std::hint::black_box(&bins);
        bins.fill(0);
        Self { bins, count: 0 }
    }
    fn add(&mut self, ns: u64) {
        let shift = (64 - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.count += 1;
    }
    fn rows(&self) -> Vec<(u64, u64)> {
        self.bins
            .iter()
            .enumerate()
            .filter_map(|(index, count)| {
                if *count == 0 {
                    return None;
                }
                let shift = (index / 1024).saturating_sub(1);
                Some((
                    (((index - shift * 1024) as u64) << shift) | ((1_u64 << shift) - 1),
                    *count,
                ))
            })
            .collect()
    }
    fn p99(&self) -> String {
        if self.count == 0 {
            return "null".into();
        }
        let mut rank = (self.count * 99).div_ceil(100);
        for (upper, count) in self.rows() {
            if rank <= count {
                return (upper as f64 / 1000.0).to_string();
            }
            rank -= count;
        }
        unreachable!()
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        let mut file = File::create(path)?;
        for (upper, count) in self.rows() {
            writeln!(file, "{upper} {count}")?;
        }
        Ok(())
    }
}
struct Channel {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    sent: u64,
    received: u64,
}
impl Channel {
    fn open(port: u16) -> io::Result<Self> {
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(6)))?;
        stream.set_write_timeout(Some(Duration::from_secs(6)))?;
        Ok(Self {
            reader: BufReader::new(stream.try_clone()?),
            stream,
            sent: 0,
            received: 0,
        })
    }
    fn send(&mut self, request: &[u8]) -> io::Result<()> {
        self.stream.write_all(request)?;
        self.sent += request.len() as u64;
        Ok(())
    }
    fn exact(&mut self, request: &[u8], expected: &[u8], scratch: &mut Vec<u8>) -> io::Result<()> {
        self.send(request)?;
        scratch.resize(expected.len(), 0);
        self.reader.read_exact(scratch)?;
        self.received += scratch.len() as u64;
        if scratch != expected {
            return Err(fail("exact data/WAIT reply mismatch"));
        }
        Ok(())
    }
    fn offset(&mut self, name: &str) -> io::Result<i64> {
        self.send(&wire(&[b"INFO", b"replication"]))?;
        let mut header = String::new();
        self.reader.read_line(&mut header)?;
        let size: usize = header
            .strip_prefix('$')
            .and_then(|h| h.strip_suffix("\r\n"))
            .ok_or_else(|| fail("INFO bulk header"))?
            .parse()
            .map_err(io::Error::other)?;
        if size > 65536 {
            return Err(fail("INFO size bound"));
        }
        let mut body = vec![0; size + 2];
        self.reader.read_exact(&mut body)?;
        self.received += (header.len() + body.len()) as u64;
        if &body[size..] != b"\r\n" {
            return Err(fail("INFO bulk terminator"));
        }
        std::str::from_utf8(&body[..size])
            .map_err(io::Error::other)?
            .lines()
            .find_map(|line| {
                line.split_once(':')
                    .filter(|(k, _)| *k == name)
                    .map(|(_, v)| v)
            })
            .ok_or_else(|| fail("INFO offset missing"))?
            .parse()
            .map_err(io::Error::other)
    }
    fn reset_count(&mut self) {
        self.sent = 0;
        self.received = 0;
    }
}
fn barrier(name: &str, expected: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{name}\"}}");
    io::stdout().flush()?;
    let mut command = String::new();
    io::stdin().read_line(&mut command)?;
    if command.trim_end() != expected {
        return Err(fail("controller barrier mismatch"));
    }
    Ok(())
}
fn final_bytes(generation: u64) -> (Vec<u8>, Vec<u8>) {
    let mut request = Vec::new();
    let mut reply = Vec::new();
    for (index, generation) in expected_state(generation).iter().enumerate() {
        request.extend(wire(&[b"GET", &key(index)]));
        reply.extend_from_slice(b"$32\r\n");
        reply.extend_from_slice(&value(*generation));
        reply.extend_from_slice(b"\r\n");
    }
    (request, reply)
}
fn verify(port: u16, generation: u64, out: &Path, label: &str) -> io::Result<()> {
    let (request, expected) = final_bytes(generation);
    let mut actual = Vec::new();
    let checked = Channel::open(port)?.exact(&request, &expected, &mut actual);
    fs::write(out.join(format!("{label}.request.bin")), request)?;
    fs::write(out.join(format!("{label}.expected.bin")), expected)?;
    fs::write(out.join(format!("{label}.response.bin")), actual)?;
    checked
}
fn observer_sent(observers: &[Channel]) -> u64 {
    observers.iter().map(|c| c.sent).sum()
}
fn run(
    primary: u16,
    replica: Option<u16>,
    workload: &str,
    mode: &str,
    out: &Path,
) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let min_seconds = match mode {
        "memory" => 5.0,
        "sync" => 10.0,
        _ => return Err(fail("invalid mode")),
    };
    let mut work = batches(workload)?;
    let mut writer = Channel::open(primary)?;
    let mut scratch = Vec::with_capacity(4096);
    let mut seed = Vec::new();
    for index in 0..KEYS {
        seed.extend(wire(&[b"SET", &key(index), &value(0)]));
    }
    writer.exact(&seed, &b"+OK\r\n".repeat(KEYS), &mut scratch)?;
    let wait_request = wire(&[b"WAIT", b"1", b"5000"]);
    if replica.is_some() {
        writer.exact(&wait_request, b":1\r\n", &mut scratch)?;
    }
    let mut phase = 0;
    let mut generation = 0_u64;
    let mut state = [0_u64; KEYS];
    for _ in 0..4 {
        work[phase].prepare(&mut state, &mut generation)?;
        writer.exact(&work[phase].request, &work[phase].reply, &mut scratch)?;
        if replica.is_some() {
            writer.exact(&wait_request, b":1\r\n", &mut scratch)?;
        }
        phase = (phase + 1) % work.len();
    }
    let mut observers = match replica {
        Some(port) => vec![Channel::open(primary)?, Channel::open(port)?],
        None => Vec::new(),
    };
    let mut previous = if observers.is_empty() {
        -1
    } else {
        observers[0].offset("master_repl_offset")?
    };
    writer.reset_count();
    for channel in &mut observers {
        channel.reset_count();
    }
    let mut local = Histogram::new();
    let mut wait = Histogram::new();
    let mut cycle = Histogram::new();
    let mut offsets = BufWriter::with_capacity(65536, File::create(out.join("offsets.csv"))?);
    writeln!(offsets, "window,before,target,applied,polls,request_bytes")?;
    let (mut data_requests, mut data_replies, mut local_ns, mut wait_ns) =
        (0_u64, 0_u64, 0_u128, 0_u128);
    let (mut query_count, mut largest_requests, mut largest_offset) = (0_u64, 0_u64, 0_i64);
    barrier("ready", "run")?;
    let started = Instant::now();
    let measured = (|| -> io::Result<()> {
        while (started.elapsed().as_secs_f64() < min_seconds || cycle.count < MIN_WINDOWS)
            && started.elapsed().as_secs_f64() < MAX_SECONDS
        {
            let window_started = Instant::now();
            let requests_start = writer.sent + observer_sent(&observers);
            for _ in 0..WINDOW {
                let batch = &mut work[phase];
                batch.prepare(&mut state, &mut generation)?;
                let sent = Instant::now();
                writer.exact(&batch.request, &batch.reply, &mut scratch)?;
                let elapsed = sent.elapsed().as_nanos();
                local.add(elapsed as u64);
                local_ns += elapsed;
                data_requests += batch.request.len() as u64;
                data_replies += batch.reply.len() as u64;
                phase = (phase + 1) % work.len();
            }
            let (target, applied, polls) = if observers.is_empty() {
                (-1, -1, 0)
            } else {
                let target = observers[0].offset("master_repl_offset")?;
                let delta = target
                    .checked_sub(previous)
                    .ok_or_else(|| fail("offset difference overflow"))?;
                if !(0..=OFFSET_BOUND).contains(&delta) {
                    return Err(fail(
                        "global replication window exceeds 512KiB or regressed",
                    ));
                }
                largest_offset = largest_offset.max(delta);
                let waiting = Instant::now();
                writer.exact(&wait_request, b":1\r\n", &mut scratch)?;
                let elapsed = waiting.elapsed().as_nanos();
                wait.add(elapsed as u64);
                wait_ns += elapsed;
                // INFO is a global cursor, not this writer's WAIT cursor.
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut polls = 0;
                let applied = loop {
                    let current = observers[1].offset("slave_repl_offset")?;
                    polls += 1;
                    if writer.sent + observer_sent(&observers) - requests_start > REQUEST_BOUND {
                        return Err(fail("data/WAIT/INFO request window exceeds 128KiB"));
                    }
                    if current >= target {
                        break current;
                    }
                    if Instant::now() >= deadline {
                        return Err(fail(
                            "global-prefix observation deadline after successful WAIT",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(1));
                };
                query_count += 1 + polls;
                (target, applied, polls)
            };
            let request_bytes = writer.sent + observer_sent(&observers) - requests_start;
            if request_bytes > REQUEST_BOUND {
                return Err(fail("request window bound"));
            }
            largest_requests = largest_requests.max(request_bytes);
            writeln!(
                offsets,
                "{},{previous},{target},{applied},{polls},{request_bytes}",
                cycle.count
            )?;
            previous = target;
            cycle.add(window_started.elapsed().as_nanos() as u64);
        }
        Ok(())
    })();
    offsets.flush()?;
    let seconds = started.elapsed().as_secs_f64();
    if let Err(error) = measured {
        local.save(&out.join("local.hist"))?;
        wait.save(&out.join("wait.hist"))?;
        cycle.save(&out.join("cycle.hist"))?;
        fs::write(
            out.join("failure.txt"),
            format!(
                "{error}\nwindows={} local={} generation={generation} seconds={seconds}\n",
                cycle.count, local.count
            ),
        )?;
        fs::write(out.join("last-response.bin"), &scratch)?;
        return Err(error);
    }
    barrier("measured", "finish")?;
    local.save(&out.join("local.hist"))?;
    wait.save(&out.join("wait.hist"))?;
    cycle.save(&out.join("cycle.hist"))?;
    if state != expected_state(generation) {
        return Err(fail(
            "closed-form generation differs from command preparation",
        ));
    }
    verify(primary, generation, out, "final-primary")?;
    if let Some(port) = replica {
        verify(port, generation, out, "final-replica")?;
    }
    let writes_per_batch = match workload {
        "set" => 16,
        "mixed50" => 8,
        _ => 0,
    };
    let commands = local.count * PIPELINE as u64;
    let reportable = cycle.count >= MIN_WINDOWS && seconds >= min_seconds && seconds <= MAX_SECONDS;
    let mut report: Vec<(&str, String)> = Vec::new();
    macro_rules! field {
        ($name:literal, $v:expr) => {
            report.push(($name, format!("{}", $v)))
        };
    }
    field!("seconds", seconds);
    field!("cycles", cycle.count);
    field!("data_commands", commands);
    field!("data_writes", local.count * writes_per_batch);
    field!("commands_per_second", commands as f64 / seconds);
    field!("final_generation", generation);
    field!("final_state", format!("{state:?}"));
    field!("reportable", reportable);
    field!("final_state_verified", true);
    field!("replica_verified", replica.is_some());
    field!("debug_assertions", cfg!(debug_assertions));
    field!("local_samples", local.count);
    field!("wait_samples", wait.count);
    field!("cycle_samples", cycle.count);
    field!("local_p99_us", local.p99());
    field!("wait_p99_us", wait.p99());
    field!("cycle_p99_us", cycle.p99());
    field!("local_total_ns", local_ns);
    field!("wait_total_ns", wait_ns);
    field!("data_request_bytes", data_requests);
    field!("data_response_bytes", data_replies);
    field!("wait_request_bytes", wait.count * wait_request.len() as u64);
    field!("wait_response_bytes", wait.count * 4);
    field!("observer_request_bytes", observer_sent(&observers));
    field!(
        "observer_response_bytes",
        observers.iter().map(|c| c.received).sum::<u64>()
    );
    field!("offset_queries", query_count);
    field!(
        "total_request_bytes",
        writer.sent + observer_sent(&observers)
    );
    field!("max_window_request_bytes", largest_requests);
    field!("max_offset_delta", largest_offset);
    field!("window_batches", WINDOW);
    field!("pipeline", PIPELINE);
    field!("keys", KEYS);
    field!("value_bytes", WIDTH);
    field!("min_windows", MIN_WINDOWS);
    field!("min_seconds", min_seconds);
    field!("max_seconds", MAX_SECONDS);
    let encoded = format!(
        "{{{}}}",
        report
            .iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    fs::write(out.join("driver-result.json"), &encoded)?;
    println!("{encoded}");
    io::stdout().flush()?;
    if reportable {
        Ok(())
    } else {
        Err(fail("frozen duration/window gate failed"))
    }
}
fn main() -> io::Result<()> {
    let a = std::env::args().collect::<Vec<_>>();
    match a.get(1).map(String::as_str) {
        Some("run") if a.len() == 8 && a[7] == "frozen-v2" => run(
            a[2].parse().map_err(io::Error::other)?,
            if a[3] == "none" {
                None
            } else {
                Some(a[3].parse().map_err(io::Error::other)?)
            },
            &a[4],
            &a[5],
            Path::new(&a[6]),
        ),
        Some("verify") if a.len() == 7 => {
            batches(&a[3])?;
            let generation: u64 = a[4].parse().map_err(io::Error::other)?;
            if a[3] == "get" && generation != 0 {
                return Err(fail("GET generation changed"));
            }
            verify(
                a[2].parse().map_err(io::Error::other)?,
                generation,
                Path::new(&a[5]),
                &a[6],
            )?;
            println!("{{\"reopen_verified\":true,\"generation\":{generation}}}");
            Ok(())
        }
        _ => Err(fail(
            "run PRIMARY REPLICA_OR_none WORKLOAD MODE DIRECTORY frozen-v2; verify PORT WORKLOAD GENERATION DIRECTORY LABEL",
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_binary_resp_is_exact() {
        assert_eq!(
            wire(&[b"SET", b"a\0b", b"x\r\ny"]),
            b"*3\r\n$3\r\nSET\r\n$3\r\na\0b\r\n$4\r\nx\r\ny\r\n"
        );
    }
    #[test]
    fn generation_encoding_matches_decimal_reference() {
        for n in [0, 1, 9, 10, 63, 64, 65, 512064, u64::MAX] {
            assert_eq!(value(n).as_slice(), format!("{n:032}").as_bytes());
        }
    }
    #[test]
    fn every_window_advances_every_key_past_warmup() {
        for name in ["set", "mixed50"] {
            let mut work = batches(name).unwrap();
            let mut state = [0; KEYS];
            let mut generation = 0;
            let mut phase = 0;
            for _ in 0..4 {
                work[phase].prepare(&mut state, &mut generation).unwrap();
                phase = (phase + 1) % work.len();
            }
            let warmup = state;
            for _ in 0..4 {
                let before = state;
                for _ in 0..WINDOW {
                    work[phase].prepare(&mut state, &mut generation).unwrap();
                    phase = (phase + 1) % work.len();
                }
                assert_eq!(state, expected_state(generation));
                assert!(state.iter().zip(before).all(|(a, b)| *a > b));
                assert!(state.iter().zip(warmup).all(|(a, b)| *a > b));
            }
        }
    }
    #[test]
    fn get_control_covers_every_key_without_generations() {
        let mut work = batches("get").unwrap();
        let mut state = [0; KEYS];
        let mut generation = 0;
        let mut request: Vec<u8> = Vec::new();
        for b in &mut work {
            b.prepare(&mut state, &mut generation).unwrap();
            request.extend_from_slice(&b.request);
        }
        assert_eq!(generation, 0);
        assert_eq!(request, final_bytes(0).0);
    }
    #[test]
    fn histogram_retains_counts_and_rank_boundary() {
        let mut h = Histogram::new();
        for _ in 0..990 {
            h.add(1000);
        }
        for _ in 0..10 {
            h.add(2000);
        }
        assert_eq!(h.p99(), "1");
        h.add(2000);
        assert_eq!(h.p99(), "2");
        assert_eq!(h.rows().iter().map(|(_, c)| c).sum::<u64>(), 1001);
    }
    #[test]
    fn request_windows_fit_without_changing_product_history() {
        for workload in ["set", "mixed50", "get"] {
            for batch in batches(workload).unwrap() {
                assert!(
                    batch.request.len() as u64 * WINDOW as u64
                        + wire(&[b"WAIT", b"1", b"5000"]).len() as u64
                        + 2 * (wire(&[b"INFO", b"replication"]).len() as u64)
                        < REQUEST_BOUND
                );
            }
        }
    }
}
