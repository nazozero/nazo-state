//! Separate semantic kernels: this is a research harness, not an engine.
use std::hint::black_box;
use std::time::Instant;

pub mod allocations;
pub mod calibration;
pub mod layouts;
pub mod pmu;
pub mod resources;
pub mod seals;

pub fn json_string(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Debug)]
pub struct Config {
    pub n: usize,
    pub ops: usize,
    pub threads: usize,
    pub key_bytes: usize,
    pub payload_bytes: usize,
    /// 0: throughput pass; 1: all operations; powers of two: hash-selected samples.
    pub sample_every: usize,
    pub seed: u64,
    pub read_pct: u32,
    pub census: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            n: 4096,
            ops: 100_000,
            threads: 1,
            key_bytes: 16,
            payload_bytes: 64,
            sample_every: 0,
            seed: 0x4e415a4f,
            read_pct: 95,
            census: false,
        }
    }
}

pub struct RunResult {
    pub operations: u64,
    pub elapsed_ns: u128,
    pub samples_ns: Vec<u64>,
    pub checksum: u64,
    /// Software work observations or derived exact source counts; never PMU events.
    pub metrics: Vec<(&'static str, u64)>,
    pub semantics: &'static str,
    pub pmu: pmu::Observation,
}

#[inline]
pub fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

/// A separate hash domain from key, hit/miss and operation selection. Reusing
/// workload low bits here biases sampled tails toward particular keys/misses.
pub fn sample_decision(index: usize, seed: u64, rate: usize) -> bool {
    const SAMPLING_SALT: u64 = 0xd6e8_feb8_6659_fd93;
    rate != 0 && (mix64(index as u64 ^ seed ^ SAMPLING_SALT) as usize & (rate - 1)) == 0
}

/// Setup and post-run validation belong outside this closure. All operations in
/// a kernel's declared contract (including lookup or planning) belong inside it.
/// Throughput and sampled latency are separate invocations; do not subtract timer cost.
pub fn measure(cfg: &Config, mut operation: impl FnMut(usize) -> u64) -> RunResult {
    assert!(cfg.ops > 0);
    assert!(cfg.sample_every == 0 || cfg.sample_every.is_power_of_two());
    let expected_samples = cfg.ops.checked_div(cfg.sample_every).unwrap_or(0);
    let mut samples =
        Vec::with_capacity(expected_samples.saturating_add(expected_samples / 2 + 128));
    let mut checksum = 0_u64;
    let mut counters = pmu::Group::open();
    let resources_before = resources::Usage::current();
    counters.start();
    if cfg.census {
        allocations::start();
    }
    let start = Instant::now();
    for i in 0..cfg.ops {
        let sampled = sample_decision(i, cfg.seed, cfg.sample_every);
        if sampled {
            let sample_start = Instant::now();
            let value = black_box(operation(black_box(i)));
            let duration = sample_start.elapsed().as_nanos() as u64;
            checksum = checksum.wrapping_add(value);
            samples.push(duration);
        } else {
            checksum = checksum.wrapping_add(black_box(operation(black_box(i))));
        }
    }
    let elapsed_ns = start.elapsed().as_nanos();
    let mut metrics = if cfg.census {
        allocations::stop()
    } else {
        Vec::new()
    };
    let pmu = counters.stop();
    metrics.extend(resources::Usage::delta(
        resources_before,
        resources::Usage::current(),
    ));
    RunResult {
        operations: cfg.ops as u64,
        elapsed_ns,
        samples_ns: samples,
        checksum: black_box(checksum),
        metrics,
        semantics: "unspecified",
        pmu,
    }
}

pub fn nearest_rank(sorted: &[u64], numerator: usize, denominator: usize) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (sorted.len() * numerator).div_ceil(denominator).max(1);
    Some(sorted[rank - 1])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quantile_is_nearest_rank() {
        assert_eq!(nearest_rank(&[], 95, 100), None);
        assert_eq!(nearest_rank(&[1, 2, 3, 4], 95, 100), Some(4));
        assert_eq!(nearest_rank(&[1, 2, 3, 4], 50, 100), Some(2));
    }
}
