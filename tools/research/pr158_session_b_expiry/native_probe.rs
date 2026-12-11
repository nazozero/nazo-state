//! Native, closed-loop probes for PR #158, session B.
//!
//! Build against the exact already-built engine artifact, without changing its
//! features or adding Cargo dependencies. Use the same driver flags on both arms:
//!
//! rustc --edition=2024 -C opt-level=3 -C lto=off -C codegen-units=128 -C debuginfo=0 \
//!   -L dependency=ENGINE_TARGET/release/deps \
//!   --extern nazo_state=ENGINE_TARGET/release/deps/libnazo_state-HASH.rlib \
//!   tools/research/pr158_session_b/native_probe.rs -o native-probe
//!
//! Add --cfg allocation_probe to build a separate allocation-counting artifact.
//! Its timings are diagnostic only; they are not production-performance results.
//! Record engine/driver SHA256, rustc flags, actual engine features and affinity
//! externally. The label below is descriptive and does not prove binary identity.
//!
//! Example: native-probe --label PARENT_SHA --workload zpop-min --n 8 \
//!   --cardinality 4096 --duration-ms 400 --batch 8
//!
//! Every zpop cycle includes its ZADD restoration. Queue cycles include both
//! LPUSH and RPOP. Mixed50 cycles include SET and GET. Responses are checked
//! inside timing; complete final state is checked after timing. Setup and warmup
//! are separately reported. Batch size is explicit and must match between arms.
//! P99 is a whole-batch histogram upper bound (<= 1/128 relative bin width), not
//! per-command or open-loop P99. Batches, elapsed time and sample count are output.
//! Native CPU/RSS include this driver and its model. Histograms are fixed-size;
//! recording samples never allocates and does not make faster arms retain more.

use nazo_state::{ByteStore, native::Native};
use std::{
    hint::black_box,
    io,
    time::{Duration, Instant},
};

const KEY: &[u8] = b"probe:collection";
const MEMBER_BYTES: usize = 32;
const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

macro_rules! ensure {
    ($condition:expr, $message:expr) => {
        if !$condition {
            return Err(io::Error::other($message));
        }
    };
}

#[derive(Clone, Copy, Default)]
struct Allocations {
    alloc_calls: u64,
    realloc_calls: u64,
    dealloc_calls: u64,
    alloc_requested_bytes: u64,
    realloc_requested_bytes: u64,
    dealloc_layout_bytes: u64,
}

#[cfg(allocation_probe)]
mod allocation {
    use super::Allocations;
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        sync::atomic::{AtomicU64, Ordering::Relaxed},
    };

    static ALLOCS: AtomicU64 = AtomicU64::new(0);
    static REALLOCS: AtomicU64 = AtomicU64::new(0);
    static DEALLOCS: AtomicU64 = AtomicU64::new(0);
    static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
    static REALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
    static DEALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

    pub struct CountingSystem;

    unsafe impl GlobalAlloc for CountingSystem {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            ALLOCS.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Relaxed);
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            ALLOCS.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Relaxed);
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            REALLOCS.fetch_add(1, Relaxed);
            REALLOC_BYTES.fetch_add(size as u64, Relaxed);
            unsafe { System.realloc(ptr, layout, size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            DEALLOCS.fetch_add(1, Relaxed);
            DEALLOC_BYTES.fetch_add(layout.size() as u64, Relaxed);
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    pub fn snapshot() -> Allocations {
        Allocations {
            alloc_calls: ALLOCS.load(Relaxed),
            realloc_calls: REALLOCS.load(Relaxed),
            dealloc_calls: DEALLOCS.load(Relaxed),
            alloc_requested_bytes: ALLOC_BYTES.load(Relaxed),
            realloc_requested_bytes: REALLOC_BYTES.load(Relaxed),
            dealloc_layout_bytes: DEALLOC_BYTES.load(Relaxed),
        }
    }
}

#[cfg(allocation_probe)]
#[global_allocator]
static ALLOCATOR: allocation::CountingSystem = allocation::CountingSystem;

fn allocation_snapshot() -> Allocations {
    #[cfg(allocation_probe)]
    {
        allocation::snapshot()
    }
    #[cfg(not(allocation_probe))]
    {
        Allocations::default()
    }
}

impl Allocations {
    fn since(self, before: Self) -> Self {
        Self {
            alloc_calls: self.alloc_calls - before.alloc_calls,
            realloc_calls: self.realloc_calls - before.realloc_calls,
            dealloc_calls: self.dealloc_calls - before.dealloc_calls,
            alloc_requested_bytes: self.alloc_requested_bytes - before.alloc_requested_bytes,
            realloc_requested_bytes: self.realloc_requested_bytes - before.realloc_requested_bytes,
            dealloc_layout_bytes: self.dealloc_layout_bytes - before.dealloc_layout_bytes,
        }
    }

    fn json(self, cycles: u64) -> String {
        if !cfg!(allocation_probe) {
            return "null".to_owned();
        }
        format!(
            "{{\"alloc_calls\":{},\"realloc_calls\":{},\"dealloc_calls\":{},\
             \"alloc_requested_bytes\":{},\"realloc_requested_bytes\":{},\
             \"dealloc_layout_bytes\":{},\"alloc_calls_per_cycle\":{:.9},\
             \"realloc_calls_per_cycle\":{:.9},\"requested_bytes_per_cycle\":{:.9}}}",
            self.alloc_calls,
            self.realloc_calls,
            self.dealloc_calls,
            self.alloc_requested_bytes,
            self.realloc_requested_bytes,
            self.dealloc_layout_bytes,
            self.alloc_calls as f64 / cycles as f64,
            self.realloc_calls as f64 / cycles as f64,
            (self.alloc_requested_bytes + self.realloc_requested_bytes) as f64 / cycles as f64,
        )
    }
}

struct Config {
    label: String,
    workload: String,
    n: usize,
    cardinality: usize,
    duration_ms: u64,
    batch: usize,
    large_bytes: usize,
    shards: usize,
    warmup: usize,
}

const HELP: &str = "native-probe --label SHA --workload NAME [options]
Names: zpop-min, zpop-max, zpop-zero, range, range-skip-left,
       range-skip-right, lindex-front, lindex-back, lindex-middle,
       lindex-skip-left, lindex-skip-right, lindex-wrapped,
       queue8, get, set, mixed50, expiry-miss-ttl, expiry-miss-plain,
       expiry-hit-permanent, expiry-hit-ttl, expiry-mixed50, expiry-many
--n N                 pop count or range output count (default 1)
--cardinality N       collection/key count (default 64; queue8 always 8)
--duration-ms N       measured minimum time (default 400)
--batch N             complete cycles per latency sample (default 16)
--large-bytes N       wrapped element length (default 32768)
--shards N            ByteStore shard count (default 256)
--warmup N            complete warmup cycles (default 8)
All ordinary values/members are 32 bytes. Wrapped workloads require at least
8 elements. Skip ranges require 1 <= n <= cardinality - 3, so the traversal
really crosses the excluded large element. Use identical arguments for both
arms, including batch size. A slow final batch may exceed duration-ms.
";

fn number(value: &str, option: &str) -> io::Result<usize> {
    value.parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid {option}: {value}"),
        )
    })
}

fn parse() -> io::Result<Config> {
    let mut config = Config {
        label: String::new(),
        workload: String::new(),
        n: 1,
        cardinality: 64,
        duration_ms: 400,
        batch: 16,
        large_bytes: 32768,
        shards: 256,
        warmup: 8,
    };
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        if option == "--help" || option == "-h" {
            print!("{HELP}");
            std::process::exit(0);
        }
        let value = args.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("missing value for {option}"),
            )
        })?;
        match option.as_str() {
            "--label" => config.label = value,
            "--workload" => config.workload = value,
            "--n" => config.n = number(&value, &option)?,
            "--cardinality" => config.cardinality = number(&value, &option)?,
            "--duration-ms" => config.duration_ms = number(&value, &option)? as u64,
            "--batch" => config.batch = number(&value, &option)?,
            "--large-bytes" => config.large_bytes = number(&value, &option)?,
            "--shards" => config.shards = number(&value, &option)?,
            "--warmup" => config.warmup = number(&value, &option)?,
            _ => return Err(io::Error::other(format!("unknown option {option}"))),
        }
    }
    ensure!(!config.label.is_empty(), "--label is required");
    ensure!(!config.workload.is_empty(), "--workload is required");
    ensure!(
        (1..=1_000_000).contains(&config.cardinality),
        "invalid cardinality"
    );
    ensure!(config.n <= 1_000_000, "invalid n");
    ensure!((1..=65536).contains(&config.batch), "invalid batch size");
    ensure!(
        (1..=10000).contains(&config.duration_ms),
        "invalid duration-ms"
    );
    ensure!(
        (1024..=16 * 1024 * 1024).contains(&config.large_bytes),
        "invalid large-bytes"
    );
    ensure!(
        config.shards > 0 && config.shards.is_power_of_two(),
        "shards must be a power of two"
    );
    Ok(config)
}

#[cfg(target_os = "linux")]
fn cpu_nanos() -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        sec: std::ffi::c_long,
        nsec: std::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: std::ffi::c_int, value: *mut Timespec) -> std::ffi::c_int;
    }
    let mut time = Timespec { sec: 0, nsec: 0 };
    // CLOCK_PROCESS_CPUTIME_ID, Linux. This is process CPU, including the driver.
    if unsafe { clock_gettime(2, &mut time) } != 0 || time.sec < 0 || time.nsec < 0 {
        return None;
    }
    (time.sec as u64)
        .checked_mul(1_000_000_000)?
        .checked_add(time.nsec as u64)
}

#[cfg(not(target_os = "linux"))]
fn cpu_nanos() -> Option<u64> {
    None
}

#[derive(Clone, Copy, Default)]
struct Memory {
    rss_kib: Option<u64>,
    hwm_kib: Option<u64>,
}

fn memory() -> Memory {
    let Ok(text) = std::fs::read_to_string("/proc/self/status") else {
        return Memory::default();
    };
    let field = |name: &str| {
        text.lines()
            .find(|line| line.starts_with(name))?
            .split_whitespace()
            .nth(1)?
            .parse::<u64>()
            .ok()
    };
    Memory {
        rss_kib: field("VmRSS:"),
        hwm_kib: field("VmHWM:"),
    }
}

fn nanos(duration: Duration) -> u64 {
    duration.as_nanos().min(u64::MAX as u128) as u64
}

// Exact 0..127 ns bins, then 128 bins per power-of-two interval. At most
// 1/128 relative bucket width. No sampling, overflow truncation or allocation.
struct Histogram {
    bins: [u64; 7424],
    count: u64,
    min: u64,
    max: u64,
}

impl Histogram {
    fn new() -> Self {
        Self {
            bins: [0; 7424],
            count: 0,
            min: u64::MAX,
            max: 0,
        }
    }

    fn add(&mut self, value: u64) {
        let index = if value < 128 {
            value as usize
        } else {
            let power = 63 - value.leading_zeros() as usize;
            128 + (power - 7) * 128 + ((value >> (power - 7)) as usize - 128)
        };
        self.bins[index] += 1;
        self.count += 1;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
    }

    fn percentile_upper(&self, percent: u64) -> u64 {
        let rank = (u128::from(self.count) * u128::from(percent)).div_ceil(100);
        let mut seen = 0u128;
        for (index, count) in self.bins.iter().enumerate() {
            seen += u128::from(*count);
            if seen >= rank {
                if index < 128 {
                    return index as u64;
                }
                let relative = index - 128;
                let shift = relative / 128;
                let top = (129u128 + (relative % 128) as u128) << shift;
                return (top - 1).min(u64::MAX as u128) as u64;
            }
        }
        self.max
    }
}

struct Measurement {
    cycles: u64,
    elapsed_ns: u64,
    cpu_ns: Option<u64>,
    warmup_ns: u64,
    histogram: Histogram,
    before: Memory,
    after: Memory,
    allocations: Allocations,
}

fn measure(config: &Config, mut cycle: impl FnMut() -> io::Result<()>) -> io::Result<Measurement> {
    let warmup_start = Instant::now();
    for _ in 0..config.warmup {
        cycle()?;
    }
    let warmup_ns = nanos(warmup_start.elapsed());
    let mut histogram = Histogram::new();
    let before = memory();
    let duration = Duration::from_millis(config.duration_ms);
    let allocations_before = allocation_snapshot();
    let cpu_before = cpu_nanos();
    let started = Instant::now();
    let mut cycles = 0u64;
    loop {
        let batch_started = Instant::now();
        for _ in 0..config.batch {
            cycle()?;
        }
        histogram.add(nanos(batch_started.elapsed()));
        cycles += config.batch as u64;
        if started.elapsed() >= duration {
            break;
        }
    }
    let elapsed_ns = nanos(started.elapsed());
    let cpu_ns = cpu_nanos()
        .zip(cpu_before)
        .and_then(|(after, before)| after.checked_sub(before));
    let allocations = allocation_snapshot().since(allocations_before);
    let after = memory();
    Ok(Measurement {
        cycles,
        elapsed_ns,
        cpu_ns,
        warmup_ns,
        histogram,
        before,
        after,
        allocations,
    })
}

fn members(count: usize, marker: u8) -> Vec<Vec<u8>> {
    (0..count)
        .map(|index| {
            let mut value = vec![marker; MEMBER_BYTES];
            value[..8].copy_from_slice(&(index as u64).to_be_bytes());
            value[8..16].copy_from_slice(&(!(index as u64)).to_be_bytes());
            value
        })
        .collect()
}

fn hash_bytes(state: &mut u64, bytes: &[u8]) {
    for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *state = (*state ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
}

fn hash_values(values: &[Vec<u8>]) -> u64 {
    let mut hash = FNV_OFFSET;
    for value in values {
        hash_bytes(&mut hash, value);
    }
    hash
}

#[derive(Clone, Copy)]
struct ListLayout {
    count: usize,
    head: usize,
    used: usize,
    capacity: usize,
    wrapped_large_elements: usize,
}

impl ListLayout {
    fn json(self) -> String {
        format!(
            "{{\"count\":{},\"head\":{},\"used_bytes\":{},\"capacity_bytes\":{},\
             \"wrapped_large_elements\":{}}}",
            self.count, self.head, self.used, self.capacity, self.wrapped_large_elements
        )
    }
}

// Read-only fixture verification. Production APIs construct every list. Never
// write a fabricated image or alter an image to make a candidate look favorable.
fn list_layout(db: &Native<ByteStore>, large_bytes: usize) -> io::Result<ListLayout> {
    let raw = db
        .backend()
        .get_owned(KEY)
        .ok_or_else(|| io::Error::other("missing list"))?;
    ensure!(
        raw.len() >= 90 && raw[..2] == [0xff, b'l'],
        "unexpected list encoding"
    );
    let read = |at: usize| u64::from_le_bytes(raw[at..at + 8].try_into().unwrap()) as usize;
    let mut layout = ListLayout {
        count: read(2),
        head: read(10),
        used: read(18),
        capacity: raw.len() - 26,
        wrapped_large_elements: 0,
    };
    ensure!(
        layout.head < layout.capacity && layout.used <= layout.capacity,
        "bad list header"
    );
    let length = |at: usize| {
        let bytes = std::array::from_fn(|i| raw[26 + (at + i) % layout.capacity]);
        u32::from_le_bytes(bytes) as usize
    };
    let mut offset = 0usize;
    for _ in 0..layout.count {
        ensure!(offset + 8 <= layout.used, "bad list record bound");
        let at = (layout.head + offset) % layout.capacity;
        let len = length(at);
        ensure!(len <= layout.used - offset - 8, "bad list payload bound");
        ensure!(
            length((at + 4 + len) % layout.capacity) == len,
            "bad list trailer"
        );
        let payload_at = (at + 4) % layout.capacity;
        if len == large_bytes && payload_at + len > layout.capacity {
            layout.wrapped_large_elements += 1;
        }
        offset += len + 8;
    }
    ensure!(offset == layout.used, "bad list final cursor");
    Ok(layout)
}

fn prepare_wrapped_list(
    db: &Native<ByteStore>,
    config: &Config,
    left: bool,
) -> io::Result<Vec<Vec<u8>>> {
    ensure!(
        config.cardinality >= 8,
        "wrapped workloads require cardinality >= 8"
    );
    let large = vec![b'X'; config.large_bytes];
    // Different length prevents the initial tail from coinciding with the ring
    // boundary for these 32-byte ordinary members. This is public RPUSH data.
    let spacer = vec![b'Y'; config.large_bytes + 1];
    let small = members(config.cardinality - 1, b'l');
    let mut initial = Vec::with_capacity(config.cardinality + 1);
    initial.push(large.as_slice());
    initial.push(spacer.as_slice());
    initial.extend(small.iter().map(Vec::as_slice));
    ensure!(
        db.rpush(KEY, &initial)? == initial.len(),
        "initial RPUSH count"
    );
    ensure!(
        db.lpop(KEY)?.as_deref() == Some(large.as_slice()),
        "initial LPOP A"
    );
    ensure!(
        db.rpush(KEY, &[large.as_slice()])? == initial.len(),
        "wrapping RPUSH A"
    );
    ensure!(
        db.lpop(KEY)?.as_deref() == Some(spacer.as_slice()),
        "initial LPOP B"
    );
    let expected = if left {
        for value in &small {
            ensure!(
                db.lpop(KEY)?.as_deref() == Some(value.as_slice()),
                "rotating small LPOP"
            );
            ensure!(
                db.rpush(KEY, &[value.as_slice()])? == config.cardinality,
                "rotating RPUSH"
            );
        }
        let mut values = vec![large];
        values.extend(small);
        values
    } else {
        let mut values = small;
        values.push(large);
        values
    };
    ensure!(
        db.lrange(KEY, 0, -1)? == expected,
        "wrapped fixture logical contents"
    );
    let layout = list_layout(db, config.large_bytes)?;
    ensure!(
        layout.count == config.cardinality,
        "wrapped fixture cardinality"
    );
    ensure!(
        layout.wrapped_large_elements == 1,
        "legal recipe did not produce a wrapped large payload"
    );
    Ok(expected)
}

fn quoted(value: &str) -> String {
    let mut result = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            ch if ch < ' ' => result.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => result.push(ch),
        }
    }
    result.push('\"');
    result
}

fn optional(value: Option<u64>) -> String {
    value.map_or_else(|| "null".to_owned(), |value| value.to_string())
}

fn emit(
    config: &Config,
    measurement: Measurement,
    preparation_ns: u64,
    commands_per_cycle: u64,
    effective_cardinality: usize,
    final_hash: u64,
    layout: Option<ListLayout>,
) {
    let seconds = measurement.elapsed_ns as f64 / 1e9;
    let commands = measurement.cycles * commands_per_cycle;
    let cpu_per_cycle = measurement.cpu_ns.map_or_else(
        || "null".to_owned(),
        |ns| format!("{:.9}", ns as f64 / measurement.cycles as f64),
    );
    let cpu_per_command = measurement.cpu_ns.map_or_else(
        || "null".to_owned(),
        |ns| format!("{:.9}", ns as f64 / commands as f64),
    );
    println!(
        "{{\"schema\":\"pr158-session-b-native-v1\",\"status\":\"ok\",\
         \"label\":{},\"workload\":{},\"allocation_probe\":{},\
         \"n\":{},\"requested_cardinality\":{},\"effective_cardinality\":{},\
         \"member_bytes\":{},\"large_bytes\":{},\"shards\":{},\
         \"target_duration_ms\":{},\"batch_cycles\":{},\"warmup_cycles\":{},\
         \"preparation_ns\":{},\"warmup_ns\":{},\"elapsed_ns\":{},\
         \"cycles\":{},\"commands_per_cycle\":{},\"commands\":{},\
         \"cycles_per_second\":{:.9},\"commands_per_second\":{:.9},\
         \"cpu_ns\":{},\"cpu_ns_per_cycle\":{},\"cpu_ns_per_command\":{},\
         \"latency_samples\":{},\"batch_min_ns\":{},\"batch_p50_upper_ns\":{},\
         \"batch_p99_upper_ns\":{},\"batch_max_ns\":{},\
         \"histogram_max_relative_bin_width\":0.0078125,\
         \"rss_kib_before\":{},\"rss_kib_after\":{},\"hwm_kib_after\":{},\
         \"allocations\":{},\"fixture_layout\":{},\
         \"final_state_verified\":true,\"final_state_fnv64\":\"{:016x}\"}}",
        quoted(&config.label),
        quoted(&config.workload),
        cfg!(allocation_probe),
        config.n,
        config.cardinality,
        effective_cardinality,
        MEMBER_BYTES,
        config.large_bytes,
        config.shards,
        config.duration_ms,
        config.batch,
        config.warmup,
        preparation_ns,
        measurement.warmup_ns,
        measurement.elapsed_ns,
        measurement.cycles,
        commands_per_cycle,
        commands,
        measurement.cycles as f64 / seconds,
        commands as f64 / seconds,
        optional(measurement.cpu_ns),
        cpu_per_cycle,
        cpu_per_command,
        measurement.histogram.count,
        measurement.histogram.min,
        measurement.histogram.percentile_upper(50),
        measurement.histogram.percentile_upper(99),
        measurement.histogram.max,
        optional(measurement.before.rss_kib),
        optional(measurement.after.rss_kib),
        optional(measurement.after.hwm_kib),
        measurement.allocations.json(measurement.cycles),
        layout.map_or_else(|| "null".to_owned(), ListLayout::json),
        final_hash,
    );
}

fn run_zpop(config: &Config) -> io::Result<()> {
    let preparation = Instant::now();
    let db = Native::new(ByteStore::new(config.shards));
    let values = members(config.cardinality, b'z');
    let score = |index: usize| index as f64 * 0.5;
    let all: Vec<_> = values
        .iter()
        .enumerate()
        .map(|(i, v)| (score(i), v.as_slice()))
        .collect();
    ensure!(
        db.zadd_multiple(KEY, &all)? == config.cardinality,
        "initial ZADD"
    );
    let count = if config.workload == "zpop-zero" {
        0
    } else {
        config.n
    };
    let take = count.min(config.cardinality);
    let max = config.workload == "zpop-max";
    let indices: Vec<_> = if max {
        (config.cardinality - take..config.cardinality)
            .rev()
            .collect()
    } else {
        (0..take).collect()
    };
    // Inputs are prepared exactly once. Every measured cycle still performs
    // the real bulk ZADD and checks every returned member/score before restoring.
    let restore: Vec<_> = indices
        .iter()
        .map(|&i| (score(i), values[i].as_slice()))
        .collect();
    let preparation_ns = nanos(preparation.elapsed());
    let measurement = measure(config, || {
        let popped = db.zpop(KEY, count, max)?;
        ensure!(popped.len() == take, "ZPOP response count");
        for ((member, actual_score), &index) in popped.iter().zip(&indices) {
            ensure!(
                member == &values[index] && *actual_score == score(index),
                "ZPOP response content/order"
            );
        }
        black_box(&popped);
        if take != 0 {
            ensure!(
                db.zadd_multiple(KEY, &restore)? == take,
                "ZADD restoration count"
            );
        }
        Ok(())
    })?;
    let final_rows = db.zrange_withscores(KEY, 0, -1)?;
    ensure!(
        final_rows.len() == config.cardinality,
        "final ZSET cardinality"
    );
    let mut final_hash = FNV_OFFSET;
    for (index, (member, actual_score)) in final_rows.iter().enumerate() {
        ensure!(
            member == &values[index] && *actual_score == score(index),
            "final ZSET contents"
        );
        hash_bytes(&mut final_hash, member);
        hash_bytes(&mut final_hash, &actual_score.to_bits().to_le_bytes());
    }
    emit(
        config,
        measurement,
        preparation_ns,
        if take == 0 { 1 } else { 2 },
        config.cardinality,
        final_hash,
        None,
    );
    Ok(())
}

fn run_list_read(config: &Config) -> io::Result<()> {
    let preparation = Instant::now();
    let db = Native::new(ByteStore::new(config.shards));
    let wrapped = config.workload.contains("skip") || config.workload == "lindex-wrapped";
    let left = config.workload.ends_with("left") || config.workload == "lindex-wrapped";
    let expected = if wrapped {
        prepare_wrapped_list(&db, config, left)?
    } else {
        let values = members(config.cardinality, b'l');
        let refs: Vec<_> = values.iter().map(Vec::as_slice).collect();
        ensure!(db.rpush(KEY, &refs)? == values.len(), "initial RPUSH");
        values
    };
    let layout = list_layout(&db, config.large_bytes)?;
    let index = match config.workload.as_str() {
        "lindex-front" | "lindex-wrapped" => 0,
        "lindex-back" => config.cardinality - 1,
        "lindex-middle" => config.cardinality / 2,
        "lindex-skip-left" => 1,
        "lindex-skip-right" => config.cardinality - 2,
        _ => 0,
    };
    let (first, last) = if config.workload.starts_with("range") {
        ensure!(
            config.n > 0 && config.n <= config.cardinality,
            "range requires 1 <= n <= cardinality"
        );
        if wrapped {
            ensure!(
                config.n <= config.cardinality - 3,
                "skip range must force traversal from the skipped end"
            );
            if left {
                (1, config.n)
            } else {
                (config.cardinality - config.n - 1, config.cardinality - 2)
            }
        } else {
            let first = (config.cardinality - config.n) / 2;
            (first, first + config.n - 1)
        }
    } else {
        (0, 0)
    };
    let preparation_ns = nanos(preparation.elapsed());
    let measurement = if config.workload.starts_with("lindex") {
        measure(config, || {
            let value = db.lindex(KEY, index as i64)?;
            ensure!(
                value.as_deref() == Some(expected[index].as_slice()),
                "LINDEX response"
            );
            black_box(&value);
            Ok(())
        })?
    } else {
        measure(config, || {
            let values = db.lrange(KEY, first as i64, last as i64)?;
            ensure!(
                values.as_slice() == &expected[first..=last],
                "LRANGE response"
            );
            black_box(&values);
            Ok(())
        })?
    };
    let final_values = db.lrange(KEY, 0, -1)?;
    ensure!(final_values == expected, "final list contents");
    emit(
        config,
        measurement,
        preparation_ns,
        1,
        config.cardinality,
        hash_values(&final_values),
        Some(layout),
    );
    Ok(())
}

fn run_queue(config: &Config) -> io::Result<()> {
    let preparation = Instant::now();
    let db = Native::new(ByteStore::new(config.shards));
    let value = vec![b'q'; MEMBER_BYTES];
    let initial = [value.as_slice(); 8];
    ensure!(db.rpush(KEY, &initial)? == 8, "initial queue length");
    let preparation_ns = nanos(preparation.elapsed());
    let measurement = measure(config, || {
        ensure!(
            db.lpush(KEY, &[value.as_slice()])? == 9,
            "queue LPUSH length"
        );
        let popped = db.rpop(KEY)?;
        ensure!(
            popped.as_deref() == Some(value.as_slice()),
            "queue RPOP content"
        );
        black_box(&popped);
        Ok(())
    })?;
    let final_values = db.lrange(KEY, 0, -1)?;
    ensure!(
        final_values.len() == 8 && final_values.iter().all(|v| v == &value),
        "final queue contents"
    );
    emit(
        config,
        measurement,
        preparation_ns,
        2,
        8,
        hash_values(&final_values),
        None,
    );
    Ok(())
}

fn run_strings(config: &Config) -> io::Result<()> {
    let preparation = Instant::now();
    let db = Native::new(ByteStore::new(config.shards));
    let keys: Vec<_> = (0..config.cardinality)
        .map(|i| format!("mix:{i:08}").into_bytes())
        .collect();
    let values = [vec![b'a'; MEMBER_BYTES], vec![b'b'; MEMBER_BYTES]];
    let mut states = vec![false; config.cardinality];
    for key in &keys {
        db.set(key, &values[0])?;
    }
    let mut cursor = 0;
    let write = config.workload != "get";
    let read = config.workload != "set";
    let preparation_ns = nanos(preparation.elapsed());
    let measurement = measure(config, || {
        if write {
            states[cursor] = !states[cursor];
            db.set(&keys[cursor], &values[usize::from(states[cursor])])?;
        }
        if read {
            let value = db.get(&keys[cursor])?;
            ensure!(
                value.as_deref() == Some(values[usize::from(states[cursor])].as_slice()),
                "GET response"
            );
            black_box(&value);
        }
        cursor += 1;
        if cursor == keys.len() {
            cursor = 0;
        }
        Ok(())
    })?;
    let mut final_hash = FNV_OFFSET;
    for (key, state) in keys.iter().zip(states) {
        let value = db.get(key)?;
        ensure!(
            value.as_deref() == Some(values[usize::from(state)].as_slice()),
            "final string value"
        );
        hash_bytes(&mut final_hash, key);
        hash_bytes(&mut final_hash, value.as_deref().unwrap());
    }
    emit(
        config,
        measurement,
        preparation_ns,
        u64::from(write) + u64::from(read),
        config.cardinality,
        final_hash,
        None,
    );
    Ok(())
}

// TTL-read fixtures use one explicitly requested shard. All keys are ordinary
// native strings. The live deadline is far outside the whole study budget.
fn run_expiry(config: &Config) -> io::Result<()> {
    let preparation = Instant::now();
    ensure!(
        config.shards == 1,
        "TTL target fixture requires one explicit shard"
    );
    let db = Native::new(ByteStore::new(config.shards));
    let value = vec![b'e'; MEMBER_BYTES];
    let prefix = if config.workload.ends_with("-long") {
        "expiry:long-key:namespace:"
    } else {
        "exp:"
    };
    let permanent: Vec<_> = (0..config.cardinality)
        .map(|i| format!("{prefix}p:{i:04}").into_bytes())
        .collect();
    let live: Vec<_> = (0..config.cardinality)
        .map(|i| format!("{prefix}t:{i:04}").into_bytes())
        .collect();
    let absent: Vec<_> = (0..config.cardinality)
        .map(|i| format!("{prefix}m:{i:04}").into_bytes())
        .collect();
    let dated = config.workload != "expiry-miss-plain";
    let deadline = Instant::now() + Duration::from_secs(3_600);
    for key in &permanent {
        db.set(key, &value)?;
    }
    if dated {
        for key in &live {
            db.backend().put(key, &value, Some(deadline))?;
        }
    }
    let mut cursor = 0usize;
    let mut turn = false;
    let preparation_ns = nanos(preparation.elapsed());
    let measurement = measure(config, || {
        if config.workload == "expiry-many" {
            let keys = [live[cursor].as_slice(), absent[cursor].as_slice()];
            db.backend().read_many_all(&keys, |values| {
                ensure!(
                    values.len() == 2 && values[0] == Some(value.as_slice()) && values[1].is_none(),
                    "borrowed MGET response"
                );
                black_box(values);
                Ok(())
            })??;
        } else {
            let hit = match config.workload.as_str() {
                "expiry-hit-permanent" | "expiry-hit-ttl" | "expiry-hit-ttl-long" => true,
                "expiry-mixed50" => turn,
                _ => false,
            };
            let key = if !hit {
                &absent[cursor]
            } else if config.workload == "expiry-hit-permanent" {
                &permanent[cursor]
            } else {
                &live[cursor]
            };
            let observed = db.get(key)?;
            ensure!(
                observed.as_deref() == if hit { Some(value.as_slice()) } else { None },
                "GET TTL/miss response"
            );
            black_box(&observed);
        }
        turn = !turn;
        cursor += 1;
        if cursor == config.cardinality {
            cursor = 0;
        }
        Ok(())
    })?;
    let mut final_hash = FNV_OFFSET;
    for key in &permanent {
        ensure!(
            db.get(key)?.as_deref() == Some(value.as_slice()),
            "permanent final value"
        );
        ensure!(
            db.backend().key_memory(key).unwrap().expires_at.is_none(),
            "permanent deadline"
        );
        hash_bytes(&mut final_hash, key);
        hash_bytes(&mut final_hash, &value);
    }
    for key in &live {
        ensure!(
            db.get(key)?.as_deref() == if dated { Some(value.as_slice()) } else { None },
            "dated final value"
        );
        if dated {
            ensure!(
                db.backend().key_memory(key).unwrap().expires_at == Some(deadline),
                "live deadline retained"
            );
            hash_bytes(&mut final_hash, key);
            hash_bytes(&mut final_hash, &value);
        }
    }
    for key in &absent {
        ensure!(db.get(key)?.is_none(), "missing key unexpectedly created");
        hash_bytes(&mut final_hash, key);
    }
    emit(
        config,
        measurement,
        preparation_ns,
        1,
        config.cardinality * if dated { 2 } else { 1 },
        final_hash,
        None,
    );
    Ok(())
}

fn run(config: &Config) -> io::Result<()> {
    match config.workload.as_str() {
        "zpop-min" | "zpop-max" | "zpop-zero" => run_zpop(config),
        "range" | "range-skip-left" | "range-skip-right" | "lindex-front" | "lindex-back"
        | "lindex-middle" | "lindex-skip-left" | "lindex-skip-right" | "lindex-wrapped" => {
            run_list_read(config)
        }
        name if name.starts_with("expiry-") => run_expiry(config),
        "queue8" => run_queue(config),
        "get" | "set" | "mixed50" => run_strings(config),
        _ => Err(io::Error::other(format!(
            "unknown workload: {}",
            config.workload
        ))),
    }
}

fn main() {
    let config = match parse() {
        Ok(config) => config,
        Err(error) => {
            println!(
                "{{\"schema\":\"pr158-session-b-native-v1\",\"status\":\"error\",\"phase\":\"arguments\",\"error\":{}}}",
                quoted(&error.to_string())
            );
            std::process::exit(2);
        }
    };
    if let Err(error) = run(&config) {
        println!(
            "{{\"schema\":\"pr158-session-b-native-v1\",\"status\":\"error\",\"label\":{},\"workload\":{},\"error\":{}}}",
            quoted(&config.label),
            quoted(&config.workload),
            quoted(&error.to_string())
        );
        std::process::exit(1);
    }
}
