//! Supplemental diagnostics for the exact 6f3 -> 7529 TopK Cow comparison.
//!
//! Both arms compile these same bytes against their respective native library.
//! Wide-borrowed measures a real Native open/add/full encoded Put per batch;
//! direct-owned measures one add on a retained, fully owned TopK. Neither scope
//! substitutes for the common service/persistence/TCP cells. The controller's
//! process CPU includes the clock, histogram and loop, and P99 is the latency of
//! one closed-loop operation, not request scheduling or pure algorithm CPU.
//!
//! Full initial snapshots (*.initial), warmup verification and its frozen-parent
//! replay precede ready. Histogram output, final snapshots and a fresh, complete
//! parent replay follow finish. Those checks and their file I/O are not timed.
//! Failed warmup comparisons additionally preserve both *.warmup snapshots.
#![forbid(unsafe_code)]

use nazo_state::{
    ByteStore,
    native::{
        Native, NativeBackend,
        probabilistic::{Sketch, TopK, TopKMember, hash32},
    },
};
use std::{
    borrow::Cow,
    env,
    fs::OpenOptions,
    hint::black_box,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "cow_oracle.rs"]
mod oracle;

const K: u32 = 1;
const DEPTH: u32 = 4;
const DECAY: f64 = f64::from_bits(0x3fec_cccc_cccc_cccd);
const COUNT: u32 = 100_000;
const AMOUNT: u32 = 1;
const SEED: u64 = 0x0123_4567_89ab_cdef;
const OWNER: &[u8] = b"heavy-owner";
const INTRUDER: &[u8] = b"collision-item";
const KEY: &[u8] = b"g:cow:topk";
const RANDOM_INCREMENT: u64 = 0x9e37_79b9_7f4a_7c15;
const MAXIMUM_SAMPLES: u64 = 100_000_000;
const MAXIMUM_MS: u64 = 15_000;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Check the original expression, without a zero-probability RNG shortcut.
/// Every later actual and oracle add still runs all four original RNG draws.
fn check_fixture() -> io::Result<()> {
    let decay = black_box(DECAY);
    let count = black_box(COUNT);
    let likelihood = if count < 256 {
        decay.powf(f64::from(count))
    } else {
        decay.powf(255.).powf(f64::from(count / 255)) * decay.powf(f64::from(count % 255))
    };
    if likelihood.to_bits() != 0.0_f64.to_bits() {
        return Err(invalid(
            "fixture's original powf expression is not exact +0",
        ));
    }
    if hash32(OWNER, 1919) == hash32(INTRUDER, 1919)
        || oracle::hash32(OWNER, 1919) == oracle::hash32(INTRUDER, 1919)
    {
        return Err(invalid("fixture owner and intruder fingerprints coincide"));
    }
    for item in [OWNER, INTRUDER] {
        for seed in (0..DEPTH).chain(std::iter::once(1919)) {
            if hash32(item, seed) != oracle::hash32(item, seed) {
                return Err(invalid(
                    "production and frozen-parent fixture hashes differ",
                ));
            }
        }
    }
    Ok(())
}

fn bucket_fixture(width: u32, fingerprint: u32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * DEPTH as usize * 8);
    for _ in 0..width * DEPTH {
        bytes.extend_from_slice(&fingerprint.to_le_bytes());
        bytes.extend_from_slice(&COUNT.to_le_bytes());
    }
    bytes
}

fn actual_fixture(width: u32, seed: u64) -> io::Result<TopK<'static>> {
    let fingerprint = hash32(OWNER, 1919);
    let mut value = TopK::from_parts(
        K,
        width,
        DEPTH,
        DECAY,
        Cow::Owned(bucket_fixture(width, fingerprint)),
        vec![TopKMember {
            item: Some(Cow::Owned(OWNER.to_vec())),
            fingerprint,
            count: COUNT,
        }],
    )?;
    value.set_seed(seed);
    Ok(value)
}

fn expected_fixture(width: u32, seed: u64) -> io::Result<oracle::TopK<'static>> {
    // This constructor uses only frozen-parent hashing, types and encoding.
    // No production result supplies the oracle's buckets, heap or RNG state.
    let fingerprint = oracle::hash32(OWNER, 1919);
    let mut value = oracle::TopK::from_parts(
        K,
        width,
        DEPTH,
        DECAY,
        Cow::Owned(bucket_fixture(width, fingerprint)),
        vec![oracle::TopKMember {
            item: Some(Cow::Owned(OWNER.to_vec())),
            fingerprint,
            count: COUNT,
        }],
    )?;
    value.set_seed(seed);
    Ok(value)
}

trait State: Sized {
    const WIDTH: u32;
    const WORKLOAD: &'static str;
    const OPERATION: &'static str;
    fn new(seed: u64) -> io::Result<Self>;
    fn step(&mut self) -> io::Result<Option<Vec<u8>>>;
    fn encoded(&self) -> io::Result<Vec<u8>>;
}

struct NativeState {
    db: Native<ByteStore>,
}

impl State for NativeState {
    const WIDTH: u32 = 256;
    const WORKLOAD: &'static str = "topk-cow-wide-borrowed";
    const OPERATION: &'static str = "native_sketch_update";

    fn new(seed: u64) -> io::Result<Self> {
        let db = Native::new(ByteStore::new(1));
        db.sketch_create(KEY, Sketch::TopK(actual_fixture(Self::WIDTH, seed)?))?;
        Ok(Self { db })
    }

    fn step(&mut self) -> io::Result<Option<Vec<u8>>> {
        // sketch_update opens stored bytes afresh and completes encoded Put.
        // It does not retain the decoded TopK between operations.
        self.db.sketch_update(
            KEY,
            b'K',
            || Err(invalid("native fixture disappeared")),
            |sketch| match sketch {
                Sketch::TopK(value) => Ok(value.add(black_box(INTRUDER), black_box(AMOUNT))),
                _ => Err(invalid("native fixture has the wrong type")),
            },
        )
    }

    fn encoded(&self) -> io::Result<Vec<u8>> {
        // Native::read decodes strings. The backend method returns the actual
        // stored tagged bytes, and is used only outside the measured interval.
        self.db
            .backend()
            .native_read(KEY, |bytes| bytes.map(<[u8]>::to_vec))?
            .ok_or_else(|| invalid("native fixture is missing from raw storage"))
    }
}

struct OwnedState {
    sketch: Sketch<'static>,
}

impl State for OwnedState {
    const WIDTH: u32 = 1;
    const WORKLOAD: &'static str = "topk-cow-direct-owned";
    const OPERATION: &'static str = "direct_owned_topk_add";

    fn new(seed: u64) -> io::Result<Self> {
        Ok(Self {
            sketch: Sketch::TopK(actual_fixture(Self::WIDTH, seed)?),
        })
    }

    fn step(&mut self) -> io::Result<Option<Vec<u8>>> {
        // Both buckets and heap item bytes were constructed as Cow::Owned.
        // No Native, encoding, persistence or TCP operation occurs here.
        match &mut self.sketch {
            Sketch::TopK(value) => Ok(value.add(black_box(INTRUDER), black_box(AMOUNT))),
            _ => Err(invalid("owned fixture has the wrong type")),
        }
    }

    fn encoded(&self) -> io::Result<Vec<u8>> {
        self.sketch.encode()
    }
}

fn rng_state(bytes: &[u8]) -> io::Result<u64> {
    // ff K + k/width/depth (3*u32) + decay (u64) precede the full RNG state.
    let raw: [u8; 8] = bytes
        .get(22..30)
        .ok_or_else(|| invalid("encoded TopK is too short for RNG state"))?
        .try_into()
        .map_err(|_| invalid("invalid encoded RNG state length"))?;
    Ok(u64::from_le_bytes(raw))
}

fn compare_state(
    phase: &str,
    actual: &[u8],
    expected: &[u8],
    seed: u64,
    completed: u64,
) -> io::Result<()> {
    if actual != expected {
        let offset = actual
            .iter()
            .zip(expected)
            .position(|(a, b)| a != b)
            .unwrap_or(actual.len().min(expected.len()));
        return Err(invalid(format!(
            "{phase}: complete encoded state differs at offset {offset} (lengths {}/{})",
            actual.len(),
            expected.len()
        )));
    }
    // This is an additional assertion, never a substitute for full replay.
    let draws = completed
        .wrapping_mul(u64::from(DEPTH))
        .wrapping_mul(u64::from(AMOUNT));
    let expected_random = seed.wrapping_add(RANDOM_INCREMENT.wrapping_mul(draws));
    if rng_state(actual)? != expected_random || rng_state(expected)? != expected_random {
        return Err(invalid(format!(
            "{phase}: complete RNG progression differs"
        )));
    }
    Ok(())
}

fn self_test_scope<S: State>(seed: u64) -> io::Result<u64> {
    let mut actual = S::new(seed)?;
    let mut expected = expected_fixture(S::WIDTH, seed)?;
    let mut checks = 0;
    for completed in 0..=32 {
        compare_state(
            S::WORKLOAD,
            &actual.encoded()?,
            &oracle::encoded(&expected)?,
            seed,
            completed,
        )?;
        checks += 1;
        if completed != 32 {
            let actual_reply = actual.step()?;
            let expected_reply = expected.add(black_box(INTRUDER), black_box(AMOUNT));
            if actual_reply != expected_reply || expected_reply.is_some() {
                return Err(invalid("self-test collision unexpectedly evicted a member"));
            }
        }
    }
    Ok(checks)
}

fn self_test() -> io::Result<()> {
    let mut checks = 0;
    for seed in [0, 1, SEED, u64::MAX] {
        checks += self_test_scope::<NativeState>(seed)?;
        checks += self_test_scope::<OwnedState>(seed)?;
    }
    if checks != 264 {
        return Err(invalid(
            "self-test did not complete 264 full state comparisons",
        ));
    }
    println!(
        "{{\"supplement_correctness\":true,\"complete_state_checks\":264,\"not_performance\":true}}"
    );
    Ok(())
}

// Same pre-touched logarithmic histogram and upper bounds as the common driver.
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
    fn percentile_us(&self, percentage: u64) -> f64 {
        let mut rank = (self.count * percentage).div_ceil(100);
        for (i, count) in self.bins.iter().enumerate() {
            if rank <= *count {
                return Self::upper(i) as f64 / 1000.;
            }
            rank -= count;
        }
        unreachable!()
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        let mut output =
            BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?);
        for (i, count) in self.bins.iter().enumerate().filter(|(_, n)| **n != 0) {
            writeln!(&mut output, "{} {count}", Self::upper(i))?;
        }
        output.flush()
    }
}

fn barrier(phase: &str) -> io::Result<()> {
    println!("{{\"phase\":\"{phase}\"}}");
    io::stdout().flush()?;
    let mut token = String::new();
    if io::stdin().read_line(&mut token)? == 0 {
        return Err(invalid("controller closed barrier"));
    }
    let expected = match phase {
        "ready" => "run",
        "measured" => "finish",
        _ => return Err(invalid("unknown controller barrier")),
    };
    if token.trim() != expected {
        return Err(invalid("controller sent the wrong barrier token"));
    }
    Ok(())
}

fn setting(name: &str, default: u64) -> io::Result<u64> {
    match env::var(name) {
        Ok(raw) => raw
            .parse()
            .map_err(|_| invalid(format!("invalid integer setting {name}"))),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(invalid(format!("invalid setting encoding {name}"))),
    }
}

fn suffix(path: &Path, ending: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(ending);
    value.into()
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

fn write_pair(
    actual_path: &Path,
    actual: &[u8],
    expected_path: &Path,
    expected: &[u8],
) -> io::Result<()> {
    // Attempt both files even when the first write fails; never overwrite a
    // previous success, partial file or counterexample.
    let actual_result = write_new(actual_path, actual);
    let expected_result = write_new(expected_path, expected);
    actual_result.and(expected_result)
}

struct Outputs {
    histogram: PathBuf,
    actual: PathBuf,
    expected: PathBuf,
}
impl Outputs {
    fn from_env() -> io::Result<Self> {
        let required = |name| {
            env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| invalid(format!("missing output path {name}")))
        };
        let result = Self {
            histogram: required("HISTOGRAM")?,
            actual: required("FINAL_ACTUAL")?,
            expected: required("FINAL_EXPECTED")?,
        };
        let paths = [
            result.histogram.clone(),
            result.actual.clone(),
            result.expected.clone(),
            suffix(&result.actual, ".initial"),
            suffix(&result.expected, ".initial"),
            suffix(&result.actual, ".warmup"),
            suffix(&result.expected, ".warmup"),
        ];
        for (i, path) in paths.iter().enumerate() {
            if path.exists() || paths[..i].contains(path) {
                return Err(invalid(
                    "output paths must be distinct and previously unused",
                ));
            }
        }
        Ok(result)
    }
}

fn measure<S: State>(milliseconds: u64) -> io::Result<()> {
    let minimum = setting("MIN_SAMPLES", 1000)?;
    let maximum = setting("MAX_SAMPLES", MAXIMUM_SAMPLES)?;
    let max_ms = setting("MAX_MS", MAXIMUM_MS)?;
    let warmup = setting("WARMUP_BATCHES", 4)?;
    if minimum == 0
        || maximum < minimum
        || maximum > MAXIMUM_SAMPLES
        || max_ms == 0
        || max_ms > MAXIMUM_MS
        || milliseconds == 0
        || milliseconds > max_ms
        || warmup > maximum
        || warmup.checked_add(maximum).is_none()
    {
        return Err(invalid("invalid sample/time bounds"));
    }
    let outputs = Outputs::from_env()?;
    let mut actual = S::new(SEED)?;
    {
        let mut expected = expected_fixture(S::WIDTH, SEED)?;
        let initial_actual = actual.encoded()?;
        let initial_expected = oracle::encoded(&expected)?;
        write_pair(
            &suffix(&outputs.actual, ".initial"),
            &initial_actual,
            &suffix(&outputs.expected, ".initial"),
            &initial_expected,
        )?;
        compare_state("initial", &initial_actual, &initial_expected, SEED, 0)?;
        let mut replies_valid = true;
        for _ in 0..warmup {
            let actual_reply = actual.step()?;
            let expected_reply = expected.add(black_box(INTRUDER), black_box(AMOUNT));
            replies_valid &= actual_reply == expected_reply && expected_reply.is_none();
        }
        let warm_actual = actual.encoded()?;
        let warm_expected = oracle::encoded(&expected)?;
        let verified = compare_state("warmup", &warm_actual, &warm_expected, SEED, warmup)
            .and_then(|()| {
                if replies_valid {
                    Ok(())
                } else {
                    Err(invalid("warmup collision unexpectedly evicted a member"))
                }
            });
        if let Err(error) = verified {
            write_pair(
                &suffix(&outputs.actual, ".warmup"),
                &warm_actual,
                &suffix(&outputs.expected, ".warmup"),
                &warm_expected,
            )?;
            return Err(error);
        }
    }

    let mut histogram = Latencies::new();
    let requested = Duration::from_millis(milliseconds);
    let hard_limit = Duration::from_millis(max_ms);
    let mut unexpected_eviction = false;
    let mut operation_error = None;
    barrier("ready")?;
    let start = Instant::now();
    while (start.elapsed() < requested || histogram.count < minimum)
        && histogram.count < maximum
        && start.elapsed() < hard_limit
    {
        let before = Instant::now();
        let reply = black_box(actual.step());
        let elapsed_ns = before.elapsed().as_nanos() as u64;
        match reply {
            Ok(evicted) => {
                unexpected_eviction |= evicted.is_some();
                histogram.add(elapsed_ns);
            }
            Err(error) => {
                operation_error = Some(error);
                break;
            }
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    barrier("measured")?;

    // Final encoding, file I/O and a new full parent replay start only after
    // the controller sampled the process and sent finish. Save actual first
    // so it survives even a later oracle timeout. Both complete byte files are
    // attempted before checking equality, RNG progression or reply failures.
    let completed = warmup + histogram.count;
    let final_actual = actual.encoded()?;
    let actual_write = write_new(&outputs.actual, &final_actual);
    let mut expected = expected_fixture(S::WIDTH, SEED)?;
    let mut oracle_eviction = false;
    for _ in 0..completed {
        oracle_eviction |=
            black_box(expected.add(black_box(INTRUDER), black_box(AMOUNT))).is_some();
    }
    let final_expected = oracle::encoded(&expected)?;
    let expected_write = write_new(&outputs.expected, &final_expected);
    let histogram_write = histogram.save(&outputs.histogram);
    actual_write?;
    expected_write?;
    histogram_write?;
    if let Some(error) = operation_error {
        return Err(invalid(format!("measured operation failed: {error}")));
    }
    compare_state("final", &final_actual, &final_expected, SEED, completed)?;
    if unexpected_eviction || oracle_eviction {
        return Err(invalid("collision unexpectedly evicted a member"));
    }
    if histogram.count == 0 {
        return Err(invalid("no measured operations completed"));
    }

    println!(
        concat!(
            "{{\"workload\":\"{}\",\"operation\":\"{}\",\"seconds\":{},",
            "\"samples\":{},\"commands\":{},\"primary_commands\":{},",
            "\"completed_batches\":{},\"batch_commands\":1,",
            "\"p50_us\":{},\"p99_us\":{},\"minimum_samples_met\":{},",
            "\"time_target_met\":{},\"final_state_verified\":true,",
            "\"final_encoded_bytes\":{},\"debug_assertions\":{},",
            "\"fixture_k\":{},\"fixture_width\":{},\"fixture_depth\":{},",
            "\"fixture_decay_bits\":{},\"fixture_count\":{},",
            "\"fixture_amount\":{},\"fixture_seed\":{}}}"
        ),
        S::WORKLOAD,
        S::OPERATION,
        seconds,
        histogram.count,
        histogram.count,
        histogram.count,
        completed,
        histogram.percentile_us(50),
        histogram.percentile_us(99),
        histogram.count >= minimum,
        seconds >= milliseconds as f64 / 1000.,
        final_actual.len(),
        cfg!(debug_assertions),
        K,
        S::WIDTH,
        DEPTH,
        DECAY.to_bits(),
        COUNT,
        AMOUNT,
        SEED
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    check_fixture()?;
    if args.len() == 2 && args[1] == "self-test" {
        return self_test();
    }
    if args.len() != 3 {
        return Err(invalid(
            "usage: cow_mechanism self-test | WORKLOAD MILLISECONDS",
        ));
    }
    let milliseconds = args[2]
        .parse()
        .map_err(|_| invalid("invalid milliseconds"))?;
    match args[1].as_str() {
        NativeState::WORKLOAD => measure::<NativeState>(milliseconds),
        OwnedState::WORKLOAD => measure::<OwnedState>(milliseconds),
        _ => Err(invalid("unknown supplemental workload")),
    }
}
