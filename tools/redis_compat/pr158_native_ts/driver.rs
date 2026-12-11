//! Dependency-free client for a frozen, publicly observable RESP2 query.
//! Histogram and ready/measured barriers follow pr158_performance/driver.rs.
use std::{
    env, fs,
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

struct Latencies {
    bins: Vec<u64>,
    count: u64,
}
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
    fn percentile_us(&self, percent: u64) -> f64 {
        let mut rank = (self.count * percent).div_ceil(100);
        for (bin, count) in self.bins.iter().enumerate() {
            if rank <= *count {
                return Self::upper(bin) as f64 / 1000.0;
            }
            rank -= count;
        }
        unreachable!("at least one completed request")
    }
    fn save(&self, path: &str) -> io::Result<()> {
        let mut data = Vec::new();
        for (bin, count) in self.bins.iter().enumerate() {
            if *count != 0 {
                writeln!(&mut data, "{} {count}", Self::upper(bin))?;
            }
        }
        fs::write(path, data)
    }
}

fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{phase}\"}}");
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn exchange(
    socket: &mut TcpStream,
    request: &[u8],
    expected: &[u8],
    reply: &mut [u8],
) -> io::Result<()> {
    socket.write_all(request)?;
    // Expected length and bytes come from an untimed, complete RESP decoder.
    // Any short/error response fails the bounded read; it is never counted as
    // a faster successful operation. Every successful response is compared.
    let mut received = 0;
    while received < reply.len() {
        match socket.read(&mut reply[received..]) {
            Ok(0) => {
                return Err(io::Error::other(format!(
                    "truncated reply: received={received}, prefix={:?}",
                    &reply[..received.min(256)]
                )));
            }
            Ok(count) => received += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{error}; received={received}, prefix={:?}",
                        &reply[..received.min(256)]
                    ),
                ));
            }
        }
        if reply[0] == b'-' && reply[..received].windows(2).any(|word| word == b"\r\n") {
            return Err(io::Error::other(format!(
                "unexpected public error response: {:?}",
                &reply[..received.min(1024)]
            )));
        }
    }
    if reply != expected {
        let first = reply.iter().zip(expected).position(|(a, b)| a != b);
        return Err(io::Error::other(format!(
            "exact reply mismatch at {first:?}"
        )));
    }
    Ok(())
}

fn number(args: &[String], index: usize) -> io::Result<u64> {
    args[index]
        .parse()
        .map_err(|_| io::Error::other("invalid integer argument"))
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 11 {
        return Err(io::Error::other(
            "usage: driver PORT REQUEST EXPECTED SAMPLE_MS WARMUP_MS MAX_MS MIN_SAMPLES MAX_SAMPLES HISTOGRAM IO_TIMEOUT_MS",
        ));
    }
    let port: u16 = args[1]
        .parse()
        .map_err(|_| io::Error::other("invalid port"))?;
    let request = fs::read(&args[2])?;
    let expected = fs::read(&args[3])?;
    if request.is_empty() || expected.is_empty() {
        return Err(io::Error::other("empty request or oracle"));
    }
    let duration = Duration::from_millis(number(&args, 4)?);
    let warmup = Duration::from_millis(number(&args, 5)?);
    let maximum = Duration::from_millis(number(&args, 6)?);
    let minimum = number(&args, 7)?;
    let cap = number(&args, 8)?;
    if duration.is_zero() || maximum < duration || minimum == 0 || cap < minimum {
        return Err(io::Error::other("invalid duration/sample bounds"));
    }
    let timeout = Duration::from_millis(number(&args, 10)?);
    let mut socket = TcpStream::connect(("127.0.0.1", port))?;
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    let mut reply = vec![0; expected.len()];
    let mut latencies = Latencies::new();
    let warm = Instant::now();
    let mut warmup_requests = 0_u64;
    loop {
        exchange(&mut socket, &request, &expected, &mut reply)?;
        warmup_requests += 1;
        if warm.elapsed() >= warmup {
            break;
        }
    }
    barrier("ready")?;
    let began = Instant::now();
    while (began.elapsed() < duration || latencies.count < minimum)
        && began.elapsed() < maximum
        && latencies.count < cap
    {
        let start = Instant::now();
        exchange(&mut socket, &request, &expected, &mut reply)?;
        latencies.add(start.elapsed().as_nanos() as u64);
    }
    let seconds = began.elapsed().as_secs_f64();
    barrier("measured")?;
    exchange(&mut socket, &request, &expected, &mut reply)?;
    latencies.save(&args[9])?;
    let checksum = reply.iter().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    println!(
        concat!(
            "{{\"seconds\":{},\"requests\":{},\"requests_per_second\":{},",
            "\"p50_us\":{},\"p99_us\":{},\"request_bytes\":{},\"response_bytes\":{},",
            "\"request_bytes_per_op\":{},\"response_bytes_per_op\":{},",
            "\"minimum_samples_met\":{},\"time_target_met\":{},",
            "\"warmup_requests\":{},\"verified_responses\":{},",
            "\"final_response_verified\":true,\"response_checksum_fnv1a64\":\"{:016x}\",",
            "\"debug_assertions\":{}}}"
        ),
        seconds,
        latencies.count,
        latencies.count as f64 / seconds,
        latencies.percentile_us(50),
        latencies.percentile_us(99),
        latencies.count * request.len() as u64,
        latencies.count * expected.len() as u64,
        request.len(),
        expected.len(),
        latencies.count >= minimum,
        seconds >= duration.as_secs_f64(),
        warmup_requests,
        latencies.count,
        checksum,
        cfg!(debug_assertions),
    );
    Ok(())
}
