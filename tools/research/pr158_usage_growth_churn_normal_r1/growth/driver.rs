//! Fixed-work ordinary Memory GROW/CHURN experiment. No product implementation changes.
#[cfg(not(wire_only))]
use nazo_state::{ByteStore, native::Native};
use std::{
    fs::{self, OpenOptions},
    io::{self, BufWriter, Read, Write},
    net::TcpStream,
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};

// These blocks are exact slices of the frozen ordinary driver, with recorded pins.
include!("original_blocks.rs");

const PIPELINE: usize = 16;
const EPOCHS: usize = 3;
const MAX_KEYS: usize = 1_000_000;
const PERMUTATION_STRIDE: usize = 65_537;
const PERMUTATION_OFFSET: usize = 104_729;
const TRACE_INITIAL: u64 = 0xcbf2_9ce4_8422_2325;
const TRACE_MULTIPLIER: u64 = 0x100_0000_01b3;

#[derive(Clone, Copy)]
enum Scenario {
    Grow,
    Churn,
}
impl Scenario {
    fn name(self) -> &'static str {
        match self {
            Self::Grow => "grow",
            Self::Churn => "churn",
        }
    }
}

struct Config {
    scenario: Scenario,
    keys: usize,
    histograms: PathBuf,
}

enum Op {
    Set(Vec<u8>, &'static [u8]),
    Get(Vec<u8>, &'static [u8]),
    Delete(Vec<u8>),
    Missing(Vec<u8>),
}

#[derive(Default)]
struct Batch {
    req: Vec<u8>,
    rep: Vec<u8>,
    ops: Vec<Op>,
}
impl Batch {
    fn clear(&mut self) {
        self.req.clear();
        self.rep.clear();
        self.ops.clear();
    }

    fn add(&mut self, id: usize, op: Op, trace: &mut u64) {
        let mut args: Vec<&[u8]> = vec![];
        let out = &mut self.rep;
        let tag = match &op {
            Op::Set(k, v) => {
                args.extend_from_slice(&[b"SET", k, v]);
                out.extend(b"+OK\r\n");
                1
            }
            Op::Get(k, v) => {
                args.extend_from_slice(&[b"GET", k]);
                bulk(out, v);
                2
            }
            Op::Delete(k) => {
                args.extend_from_slice(&[b"DEL", k]);
                out.extend(b":1\r\n");
                3
            }
            Op::Missing(k) => {
                args.extend_from_slice(&[b"GET", k]);
                out.extend(b"$-1\r\n");
                4
            }
        };
        write!(&mut self.req, "*{}\r\n", args.len()).unwrap();
        for arg in args {
            bulk(&mut self.req, arg);
        }
        self.ops.push(op);
        // An order-sensitive logical-event fingerprint, not a cryptographic hash.
        // Key/value generation is separately fixed by the source and the original val(id).
        *trace = (*trace ^ ((id as u64) << 3 | tag)).wrapping_mul(TRACE_MULTIPLIER);
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Grow,
    Prepare,
    VerifyPrepared,
    Churn,
    VerifyFinal,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Grow => "grow",
            Self::Prepare => "prepare",
            Self::VerifyPrepared => "verify_prepared",
            Self::Churn => "churn",
            Self::VerifyFinal => "verify_final",
        }
    }

    fn commands(self, config: &Config) -> usize {
        match self {
            Self::Grow | Self::Prepare | Self::VerifyPrepared => config.keys,
            Self::Churn => config.keys * EPOCHS * 2,
            Self::VerifyFinal => match config.scenario {
                Scenario::Grow => config.keys,
                Scenario::Churn => config.keys * (EPOCHS + 1),
            },
        }
    }
}

fn fill_batch(batch: &mut Batch, config: &Config, phase: Phase, first: usize, trace: &mut u64) {
    batch.clear();
    match phase {
        Phase::Grow | Phase::Prepare => {
            for id in first..first + PIPELINE {
                batch.add(id, Op::Set(key(id), val(id)), trace);
            }
        }
        Phase::Churn => {
            let epoch = first / (2 * config.keys);
            let position = (first / 2) % config.keys;
            for i in position..position + PIPELINE / 2 {
                let permuted = (i * PERMUTATION_STRIDE + epoch * PERMUTATION_OFFSET) % config.keys;
                let old = epoch * config.keys + permuted;
                let new = (epoch + 1) * config.keys + i;
                // Retain this exact per-key order: one existing deletion, then one unique insertion.
                batch.add(old, Op::Delete(key(old)), trace);
                batch.add(new, Op::Set(key(new), val(new)), trace);
            }
        }
        Phase::VerifyPrepared | Phase::VerifyFinal => {
            let first_live = if matches!(phase, Phase::VerifyFinal)
                && matches!(config.scenario, Scenario::Churn)
            {
                EPOCHS * config.keys
            } else {
                0
            };
            for id in first..first + PIPELINE {
                batch.add(
                    id,
                    if id < first_live {
                        Op::Missing(key(id))
                    } else {
                        Op::Get(key(id), val(id))
                    },
                    trace,
                );
            }
        }
    }
    assert_eq!(batch.ops.len(), PIPELINE);
    assert!(batch.req.len() <= 64 * 1024 && batch.rep.len() <= 64 * 1024);
}

fn write_histogram(config: &Config, phase: Phase, samples: &Latencies) -> io::Result<()> {
    let path = config
        .histograms
        .join(format!("{}.histogram", phase.name()));
    let mut out = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
    for (bin, count) in samples.bins.iter().enumerate() {
        if *count != 0 {
            let shift = (bin / 1024).saturating_sub(1);
            let base = (bin - shift * 1024) as u64;
            let ns = (base << shift) | ((1_u64 << shift) - 1);
            writeln!(out, "{ns} {count}")?;
        }
    }
    out.flush()
}

fn await_ack() -> io::Result<()> {
    if io::stdin().read_line(&mut String::new())? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn phase(
    config: &Config,
    which: Phase,
    samples: &mut Latencies,
    batch: &mut Batch,
    run: &mut impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<usize> {
    let commands = which.commands(config);
    samples.bins.fill(0);
    samples.batches = 0;
    let mut trace = TRACE_INITIAL;
    let mut request_bytes = 0_u64;
    let mut reply_bytes = 0_u64;
    let mut call_ns = 0_u128;
    let mut max_call_ns = 0_u64;
    barrier(&format!("ready:{}", which.name()))?;
    let started = Instant::now();
    for first in (0..commands).step_by(PIPELINE) {
        // Generation, allocation, fingerprinting and reply checks remain in full-stage timing.
        fill_batch(batch, config, which, first, &mut trace);
        let call_started = Instant::now();
        run(batch)?;
        let ns = u64::try_from(call_started.elapsed().as_nanos()).expect("bounded call duration");
        samples.add(ns);
        call_ns += ns as u128;
        max_call_ns = max_call_ns.max(ns);
        request_bytes += batch.req.len() as u64;
        reply_bytes += batch.rep.len() as u64;
    }
    batch.clear();
    let seconds = started.elapsed().as_secs_f64();
    assert_eq!(samples.batches as usize * PIPELINE, commands);
    assert_eq!(samples.bins.iter().sum::<u64>(), samples.batches);
    barrier(&format!("measured:{}", which.name()))?;
    // Disk output is after the measured barrier and remains visible in process-lifetime CPU/wall.
    write_histogram(config, which, samples)?;
    println!(
        "{{\"kind\":\"phase_result\",\"stage\":\"{}\",\"seconds\":{},\"commands\":{},\"batches\":{},\"commands_per_second\":{},\"batch_p50_us\":{},\"batch_p99_us\":{},\"batch_call_ns_sum\":{},\"batch_call_ns_max\":{},\"request_bytes\":{},\"reply_bytes\":{},\"sequence_fingerprint\":\"{trace:016x}\",\"replies_verified\":true}}",
        which.name(),
        seconds,
        commands,
        samples.batches,
        commands as f64 / seconds,
        samples.percentile_us(50),
        samples.percentile_us(99),
        call_ns,
        max_call_ns,
        request_bytes,
        reply_bytes,
    );
    io::stdout().flush()?;
    // Keep one output line per acknowledgement. The original selector-based
    // reader must never be asked to discover an already buffered second line.
    await_ack()?;
    Ok(commands)
}

fn measure(
    config: &Config,
    construct_started: Instant,
    mut run: impl FnMut(&Batch) -> io::Result<()>,
) -> io::Result<()> {
    // One fixed pre-touched histogram and one bounded reusable batch, independent of key count.
    let mut samples = Latencies::new();
    let mut batch = Batch::default();
    assert_eq!(x().len(), 32);
    assert_eq!(y().len(), 32);
    let construct_ns = construct_started.elapsed().as_nanos();
    barrier("constructed")?;
    println!("{{\"kind\":\"construct_result\",\"wall_ns\":{construct_ns}}}");
    io::stdout().flush()?;
    await_ack()?;
    let phases: &[Phase] = match config.scenario {
        Scenario::Grow => &[Phase::Grow, Phase::VerifyFinal],
        Scenario::Churn => &[
            Phase::Prepare,
            Phase::VerifyPrepared,
            Phase::Churn,
            Phase::VerifyFinal,
        ],
    };
    let mut total = 0;
    for which in phases {
        total += phase(config, *which, &mut samples, &mut batch, &mut run)?;
    }
    barrier("complete")?;
    println!(
        "{{\"kind\":\"complete\",\"scenario\":\"{}\",\"keys\":{},\"pipeline\":{},\"epochs\":{},\"all_phase_commands\":{},\"final_state_verified\":true,\"debug_assertions\":{}}}",
        config.scenario.name(),
        config.keys,
        PIPELINE,
        if matches!(config.scenario, Scenario::Churn) {
            EPOCHS
        } else {
            0
        },
        total,
        cfg!(debug_assertions),
    );
    io::stdout().flush()
}

#[cfg(not(wire_only))]
fn native(db: Native<ByteStore>, config: &Config, construct_started: Instant) -> io::Result<()> {
    measure(config, construct_started, |batch| {
        for op in &batch.ops {
            match op {
                Op::Set(k, v) => db.set(k, v)?,
                Op::Get(k, v) => assert_eq!(db.get(k)?.as_deref(), Some(*v)),
                Op::Delete(k) => assert!(db.del(k)?),
                Op::Missing(k) => assert!(db.get(k)?.is_none()),
            }
        }
        Ok(())
    })
}

// Socket setup, request write, exact reply read and byte comparison are preserved
// from the ordinary tcp adapter; only the fixed-work measure signature differs.
fn tcp(port: u16, config: &Config, construct_started: Instant) -> io::Result<()> {
    let mut sock = TcpStream::connect(("127.0.0.1", port))?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(30)))?;
    sock.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reply = vec![];
    measure(config, construct_started, |b| {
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

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "usage: driver <memory|tcp> <-|PORT> <grow|churn> KEYS HISTOGRAM_DIRECTORY"
    );
    let scenario = match args[3].as_str() {
        "grow" => Scenario::Grow,
        "churn" => Scenario::Churn,
        _ => panic!("only fixed grow/churn scenarios are supported"),
    };
    let keys = args[4].parse().expect("integer key count");
    assert!((PIPELINE..=MAX_KEYS).contains(&keys) && keys.is_multiple_of(PIPELINE));
    assert_eq!(gcd(PERMUTATION_STRIDE, keys), 1);
    assert_eq!(setting("KEY_BYTES", 8), 8);
    assert_eq!(setting("VALUE_BYTES", 32), 32);
    assert!(std::env::var("OWNER").unwrap_or_default().is_empty());
    let histograms = PathBuf::from(&args[5]);
    assert!(histograms.is_dir() && fs::read_dir(&histograms)?.next().is_none());
    let config = Config {
        scenario,
        keys,
        histograms,
    };
    barrier("before_construct")?;
    let construct_started = Instant::now();
    match args[1].as_str() {
        "tcp" => tcp(
            args[2].parse().expect("loopback port"),
            &config,
            construct_started,
        ),
        #[cfg(not(wire_only))]
        "memory" => {
            assert_eq!(args[2], "-");
            native(
                Native::new(ByteStore::new(nazo_state::default_shard_count())),
                &config,
                construct_started,
            )
        }
        _ => panic!("only new Memory Native or loopback TCP is supported"),
    }
}
