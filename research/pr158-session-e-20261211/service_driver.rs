//! The same prepared RESP requests run through EmbeddedCommands or TCP.
//! Every response is checked byte for byte inside the measured interval.
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2));
    text.as_bytes()
        .chunks_exact(2)
        .map(|part| {
            let nibble = |b| match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                _ => panic!("invalid hex"),
            };
            (nibble(part[0]) << 4) | nibble(part[1])
        })
        .collect()
}

fn frames(plan: &Value, field: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
    plan[field]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| {
            (
                hex(pair[0].as_str().unwrap()),
                hex(pair[1].as_str().unwrap()),
            )
        })
        .collect()
}

fn barrier(value: Value) -> io::Result<()> {
    println!("{value}");
    io::stdout().flush()?;
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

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
            .filter(|(_, n)| *n != 0)
            .collect()
    }
}

fn bench(
    plan: &Value,
    millis: u64,
    mut request: impl FnMut(&[u8], &[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let seed = frames(plan, "seed");
    let queries = frames(plan, "queries");
    let post = frames(plan, "post");
    assert!(!queries.is_empty());
    for (frame, expected) in &seed {
        request(frame, expected)?;
    }
    for _ in 0..8 {
        for (frame, expected) in &queries {
            request(frame, expected)?;
        }
    }
    let mut histogram = Histogram::new();
    barrier(
        json!({"event":"ready", "label":plan["label"], "queries":queries.len(),
        "preflight_verified_ops": queries.len() * 8,
        "oracle":plan["oracle"], "verified_fields":plan["verified_fields"],
        "latency_unit":"one complete request and verified reply",
        "histogram_bins":histogram.bins.len()}),
    )?;
    let started = Instant::now();
    let duration = Duration::from_millis(millis);
    let mut ops = 0u64;
    loop {
        for (frame, expected) in &queries {
            let one = Instant::now();
            request(std::hint::black_box(frame), expected)?;
            histogram.add(one.elapsed().as_nanos() as u64);
            ops += 1;
        }
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed_ns = started.elapsed().as_nanos() as u64;
    // This barrier keeps the process alive for external CPU/RSS/PSS sampling.
    // Histograms are emitted after the timing interval, before the external
    // process-clock sample; this small reporting cost is included in CPU/op.
    barrier(json!({"event":"measured", "label":plan["label"], "ops":ops,
        "elapsed_ns":elapsed_ns, "p99_ns":histogram.p99(),
        "histogram":histogram.raw(), "verified":true}))?;
    for (frame, expected) in &post {
        request(frame, expected)?;
    }
    println!("{}", json!({"event":"done", "verified":true}));
    Ok(())
}

fn embedded(runtime: EmbeddedCommands<'_>, plan: &Value, millis: u64) -> io::Result<()> {
    let mut connection = runtime.connect(RespVersion::Resp2);
    bench(plan, millis, |frame, expected| {
        let actual = connection.request(frame)?;
        if actual != expected {
            return Err(io::Error::other(format!(
                "reply mismatch: expected {:?}, got {:?}",
                String::from_utf8_lossy(expected),
                String::from_utf8_lossy(&actual)
            )));
        }
        Ok(())
    })
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        5,
        "driver tcp|embedded|write|sync address-or-directory plan.json duration_ms"
    );
    let plan: Value = serde_json::from_slice(&std::fs::read(&args[3])?)?;
    let millis = args[4].parse().unwrap();
    match args[1].as_str() {
        "tcp" => {
            let mut stream = TcpStream::connect(&args[2])?;
            stream.set_nodelay(true)?;
            stream.set_read_timeout(Some(Duration::from_secs(10)))?;
            stream.set_write_timeout(Some(Duration::from_secs(10)))?;
            let mut actual = Vec::new();
            bench(&plan, millis, |frame, expected| {
                stream.write_all(frame)?;
                actual.resize(expected.len(), 0);
                stream.read_exact(&mut actual)?;
                if actual != expected {
                    return Err(io::Error::other(format!(
                        "reply mismatch: expected {:?}, got {:?}",
                        String::from_utf8_lossy(expected),
                        String::from_utf8_lossy(&actual)
                    )));
                }
                Ok(())
            })
        }
        "embedded" => embedded(EmbeddedCommands::memory(&ByteStore::new(16)), &plan, millis),
        "write" => embedded(
            EmbeddedCommands::write(&WriteStore::open(&args[2])?),
            &plan,
            millis,
        ),
        "sync" => embedded(
            EmbeddedCommands::sync(&DurableStore::open(&args[2])?),
            &plan,
            millis,
        ),
        _ => panic!("unknown surface"),
    }
}
