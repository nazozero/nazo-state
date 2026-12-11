//! A standalone, std-only TCP batch measurement process.
//!
//! Arguments: PORT REQUEST_FILE RESPONSE_FILE DURATION_MS WARMUP_BATCHES
//!            MAX_BATCHES COMMANDS_PER_BATCH
//!
//! The connection starts in RESP2. This process does not create fixtures,
//! negotiate a protocol, select a database, or interpret benchmark commands.
//! Request and expected response bytes belong to the outer experiment.
//!
//! Successful stdout has exactly two JSON lines. After warmup, `ready` waits
//! for one stdin newline. `finished` contains the measurements and waits for a
//! second newline so the parent can sample the live service before teardown.
//! Diagnostics go only to stderr. No external Rust dependency is required;
//! Linux process CPU time uses the same OS clock as native_probe.rs.

use std::{
    convert::TryFrom,
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

struct Config {
    port: u16,
    request: PathBuf,
    response: PathBuf,
    duration_ms: u64,
    warmup_batches: u64,
    max_batches: u64,
    commands_per_batch: u64,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

impl Config {
    fn parse() -> io::Result<Self> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if args.len() != 7 {
            return Err(invalid(
                "usage: wire-probe PORT REQUEST_FILE RESPONSE_FILE DURATION_MS \
                 WARMUP_BATCHES MAX_BATCHES COMMANDS_PER_BATCH",
            ));
        }
        let number = |index: usize, name: &str| {
            args[index]
                .to_str()
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(|| invalid(format!("invalid {name}")))
        };
        let port = u16::try_from(number(0, "port")?).map_err(|_| invalid("port out of range"))?;
        let config = Self {
            port,
            request: PathBuf::from(&args[1]),
            response: PathBuf::from(&args[2]),
            duration_ms: number(3, "duration-ms")?,
            warmup_batches: number(4, "warmup-batches")?,
            max_batches: number(5, "max-batches")?,
            commands_per_batch: number(6, "commands-per-batch")?,
        };
        if config.port == 0
            || config.duration_ms == 0
            || config.max_batches == 0
            || config.commands_per_batch == 0
            || config
                .max_batches
                .checked_mul(config.commands_per_batch)
                .is_none()
        {
            return Err(invalid("nonzero bounds and a representable command count are required"));
        }
        Ok(config)
    }
}

// Preserve the fixed histogram geometry from
// tools/redis_compat/pr158_performance/driver.rs. Nearest-rank upper bounds:
// every duration below 2048 ns is exact; larger bins retain eleven significant
// bits. Quantization width is less than 1/1024 of the represented duration.
struct Latencies {
    bins: Vec<u64>,
    batches: u64,
    minimum: u64,
    maximum: u64,
}

impl Latencies {
    fn new() -> Self {
        let mut bins = vec![u64::MAX; 64 * 1024];
        std::hint::black_box(&bins);
        bins.fill(0);
        Self {
            bins,
            batches: 0,
            minimum: u64::MAX,
            maximum: 0,
        }
    }

    fn add(&mut self, ns: u64) {
        let shift = (u64::BITS - ns.leading_zeros()).saturating_sub(11);
        self.bins[shift as usize * 1024 + (ns >> shift) as usize] += 1;
        self.batches += 1;
        self.minimum = self.minimum.min(ns);
        self.maximum = self.maximum.max(ns);
    }

    fn upper_ns(index: usize) -> u64 {
        let shift = (index / 1024).saturating_sub(1);
        let base = (index - shift * 1024) as u64;
        (base << shift) | ((1_u64 << shift) - 1)
    }

    fn percentile_upper_us(&self, percent: u64) -> f64 {
        let mut rank = (u128::from(self.batches) * u128::from(percent)).div_ceil(100);
        for (index, count) in self.bins.iter().enumerate() {
            if rank <= u128::from(*count) {
                return Self::upper_ns(index) as f64 / 1000.0;
            }
            rank -= u128::from(*count);
        }
        unreachable!("a nonempty histogram contains its nearest rank")
    }

    fn write_nonempty_bins(&self, out: &mut String) {
        out.push('[');
        let mut comma = false;
        for (index, count) in self.bins.iter().enumerate() {
            if *count == 0 {
                continue;
            }
            if comma {
                out.push(',');
            }
            write!(out, "[{},{}]", Self::upper_ns(index), count).unwrap();
            comma = true;
        }
        out.push(']');
    }
}

#[cfg(target_os = "linux")]
fn cpu_ns() -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        sec: std::ffi::c_long,
        nsec: std::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: std::ffi::c_int, value: *mut Timespec) -> std::ffi::c_int;
    }
    let mut value = Timespec { sec: 0, nsec: 0 };
    // CLOCK_PROCESS_CPUTIME_ID on Linux, including every thread in this driver.
    if unsafe { clock_gettime(2, &mut value) } != 0
        || value.sec < 0
        || !(0..1_000_000_000).contains(&value.nsec)
    {
        return None;
    }
    (value.sec as u64)
        .checked_mul(1_000_000_000)?
        .checked_add(value.nsec as u64)
}

#[cfg(not(target_os = "linux"))]
fn cpu_ns() -> Option<u64> {
    None
}

fn ns(duration: Duration) -> u64 {
    duration.as_nanos().min(u128::from(u64::MAX)) as u64
}

fn wait_for_newline(line: &mut String) -> io::Result<()> {
    line.clear();
    if io::stdin().read_line(line)? == 0 || !line.ends_with('\n') {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "missing barrier newline"));
    }
    Ok(())
}

fn exchange(
    stream: &mut TcpStream,
    request: &[u8],
    expected: &[u8],
    receive: &mut [u8],
) -> io::Result<()> {
    stream.write_all(request)?;
    stream.read_exact(receive)?;
    if receive != expected {
        let first = receive
            .iter()
            .zip(expected)
            .position(|(actual, expected)| actual != expected)
            .expect("equal-length nonidentical buffers have a mismatch");
        let end = (first + 64).min(expected.len());
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "response differs at byte {first}; actual={:02x?}; expected={:02x?}",
                &receive[first..end],
                &expected[first..end],
            ),
        ));
    }
    Ok(())
}

fn run() -> io::Result<()> {
    let config = Config::parse()?;
    let request = fs::read(&config.request)?;
    let expected = fs::read(&config.response)?;
    if request.is_empty() || expected.is_empty() {
        return Err(invalid("request and expected response must both be nonempty"));
    }
    let mut receive = vec![u8::MAX; expected.len()];
    std::hint::black_box(&receive);
    receive.fill(0);
    let mut latencies = Latencies::new();
    let mut barrier_line = String::with_capacity(64);
    let address = SocketAddr::from(([127, 0, 0, 1], config.port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(30))?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let warmup_start = Instant::now();
    for batch in 0..config.warmup_batches {
        exchange(&mut stream, &request, &expected, &mut receive)
            .map_err(|error| io::Error::new(error.kind(), format!("warmup batch {batch}: {error}")))?;
    }
    let warmup_ns = ns(warmup_start.elapsed());
    println!(
        "{{\"phase\":\"ready\",\"protocol\":2,\"request_bytes\":{},\"response_bytes\":{},\
         \"duration_ms\":{},\"warmup_batches\":{},\"warmup_ns\":{},\"max_batches\":{},\
         \"commands_per_batch\":{},\"histogram_bins\":{},\"debug_assertions\":{}}}",
        request.len(),
        expected.len(),
        config.duration_ms,
        config.warmup_batches,
        warmup_ns,
        config.max_batches,
        config.commands_per_batch,
        latencies.bins.len(),
        cfg!(debug_assertions),
    );
    io::stdout().flush()?;
    wait_for_newline(&mut barrier_line)?;

    let duration = Duration::from_millis(config.duration_ms);
    let cpu_before = cpu_ns();
    let started = Instant::now();
    while latencies.batches < config.max_batches {
        let batch_started = Instant::now();
        exchange(&mut stream, &request, &expected, &mut receive).map_err(|error| {
            io::Error::new(error.kind(), format!("measured batch {}: {error}", latencies.batches))
        })?;
        latencies.add(ns(batch_started.elapsed()));
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed = started.elapsed();
    let elapsed_ns = ns(elapsed);
    let client_cpu_ns = cpu_ns()
        .zip(cpu_before)
        .and_then(|(after, before)| after.checked_sub(before));
    let commands = latencies.batches * config.commands_per_batch;
    let seconds = elapsed.as_secs_f64();
    let met_duration = elapsed >= duration;
    let p50 = latencies.percentile_upper_us(50);
    let p99 = latencies.percentile_upper_us(99);
    let mut output = format!(
        "{{\"phase\":\"finished\",\"protocol\":2,\"commands\":{commands},\
         \"batches\":{},\"sample_count\":{},\"commands_per_batch\":{},\
         \"seconds\":{seconds},\"elapsed_ns\":{elapsed_ns},\
         \"commands_per_second\":{},\"batch_p50_upper_us\":{p50},\
         \"batch_p99_upper_us\":{p99},\"latency_bound\":\"histogram_upper\",\
         \"nearest_rank_percentiles\":true,\"histogram_relative_width_lt\":{},\
         \"batch_min_ns\":{},\"batch_max_ns\":{},\"client_cpu_ns\":{},\
         \"client_cpu_ns_per_command\":{},\"all_response_bytes_verified\":true,\
         \"response_bytes_per_batch\":{},\"request_bytes_per_batch\":{},\
         \"response_bytes_verified\":{},\"warmup_response_bytes_verified\":{},\
         \"duration_target_met\":{met_duration},\"batch_cap\":{},\
         \"batch_cap_reached\":{},\"stop_reason\":\"{}\",\
         \"p99_resolution_limited\":{},\"minimum_batches_enforced\":false,\
         \"warmup_batches\":{},\"warmup_ns\":{warmup_ns},\
         \"debug_assertions\":{},\"histogram_upper_ns\":",
        latencies.batches,
        latencies.batches,
        config.commands_per_batch,
        commands as f64 / seconds,
        1.0 / 1024.0,
        latencies.minimum,
        latencies.maximum,
        client_cpu_ns.map_or_else(|| "null".to_owned(), |value| value.to_string()),
        client_cpu_ns.map_or_else(|| "null".to_owned(), |value| {
            (value as f64 / commands as f64).to_string()
        }),
        expected.len(),
        request.len(),
        (expected.len() as u128) * u128::from(latencies.batches),
        (expected.len() as u128) * u128::from(config.warmup_batches),
        config.max_batches,
        latencies.batches == config.max_batches,
        if met_duration { "duration" } else { "batch_cap" },
        latencies.batches < 100,
        config.warmup_batches,
        cfg!(debug_assertions),
    );
    latencies.write_nonempty_bins(&mut output);
    output.push('}');
    println!("{output}");
    io::stdout().flush()?;
    wait_for_newline(&mut barrier_line)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("wire-probe: {error}");
        std::process::exit(1);
    }
}
