use serde::Serialize;
use std::env;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    Nazo,
    #[serde(rename = "nazo-inline")]
    NazoInline,
    Kevy,
    Valkey,
    Generator,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Workload {
    Read,
    Mixed50,
    Write,
    TtlRead,
    Churn,
    Nx,
    Incr,
    Txn,
}

impl Workload {
    pub fn integers(self) -> bool {
        matches!(self, Self::Incr | Self::Txn)
    }
    pub fn ttl(self) -> bool {
        matches!(self, Self::TtlRead | Self::Churn)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Memory,
    Durable,
}

#[derive(Clone, Debug, Serialize)]
pub struct Config {
    pub engine: Engine,
    pub workload: Workload,
    pub mode: Mode,
    pub threads: usize,
    pub shards: usize,
    pub keys: usize,
    pub payload: usize,
    pub seconds: f64,
    pub warmup: f64,
    pub repetitions: usize,
    pub seed: u64,
    pub hot: bool,
    pub hot_keys: usize,
    pub sample_every: u64,
    pub ttl_ms: u64,
    pub maintenance_ms: u64,
    pub target_rate: Option<u64>,
    pub pipeline: usize,
    pub io_threads: usize,
    pub directory: PathBuf,
    pub valkey_server: Option<PathBuf>,
}

impl Config {
    pub fn parse() -> Result<Self, String> {
        let mut c = Self {
            engine: Engine::Nazo,
            workload: Workload::Read,
            mode: Mode::Memory,
            threads: 1,
            shards: 256,
            keys: 65536,
            payload: 64,
            seconds: 3.0,
            warmup: 1.0,
            repetitions: 3,
            seed: 0x4e415a4f53544154,
            hot: false,
            hot_keys: 1,
            sample_every: 64,
            ttl_ms: 1000,
            maintenance_ms: 100,
            target_rate: None,
            pipeline: 1,
            io_threads: 1,
            directory: PathBuf::from("benchmark-data"),
            valkey_server: env::var_os("VALKEY_SERVER").map(PathBuf::from),
        };
        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--help" {
                println!(
                    "nazo-state-bench --engine nazo|nazo-inline|kevy|valkey|generator --workload read|mixed50|write|ttl_read|churn|nx|incr|txn\n  --mode memory|durable --threads N --shards N --keys N --payload N\n  --seconds S --warmup S --repetitions N --seed N --distribution uniform|hot --hot-keys N\n  --sample-every N --ttl-ms N --maintenance-ms N --target-rate N\n  --pipeline N (Valkey read/write only; batch latency is labelled)\n  --io-threads N --directory PATH --valkey-server PATH\n  nazo-inline requires memory mode, payload 64, and read/mixed50/write.\nOutputs one JSON object per repetition. Directories must be dedicated to this benchmark."
                );
                std::process::exit(0);
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {arg}"))?;
            macro_rules! number {
                ($field:ident) => {
                    c.$field = value
                        .parse()
                        .map_err(|_| format!("invalid {arg}: {value}"))?
                };
            }
            match arg.as_str() {
                "--engine" => {
                    c.engine = match value.as_str() {
                        "nazo" => Engine::Nazo,
                        "nazo-inline" => Engine::NazoInline,
                        "kevy" => Engine::Kevy,
                        "valkey" => Engine::Valkey,
                        "generator" => Engine::Generator,
                        _ => return Err("invalid engine".into()),
                    }
                }
                "--workload" => {
                    c.workload = match value.as_str() {
                        "read" => Workload::Read,
                        "mixed50" => Workload::Mixed50,
                        "write" => Workload::Write,
                        "ttl_read" => Workload::TtlRead,
                        "churn" => Workload::Churn,
                        "nx" => Workload::Nx,
                        "incr" => Workload::Incr,
                        "txn" => Workload::Txn,
                        _ => return Err("invalid workload".into()),
                    }
                }
                "--mode" => {
                    c.mode = match value.as_str() {
                        "memory" => Mode::Memory,
                        "durable" => Mode::Durable,
                        _ => return Err("invalid mode".into()),
                    }
                }
                "--threads" => number!(threads),
                "--shards" => number!(shards),
                "--keys" => number!(keys),
                "--payload" => number!(payload),
                "--seconds" => number!(seconds),
                "--warmup" => number!(warmup),
                "--repetitions" => number!(repetitions),
                "--seed" => number!(seed),
                "--hot-keys" => number!(hot_keys),
                "--sample-every" => number!(sample_every),
                "--ttl-ms" => number!(ttl_ms),
                "--maintenance-ms" => number!(maintenance_ms),
                "--pipeline" => number!(pipeline),
                "--io-threads" => number!(io_threads),
                "--target-rate" => c.target_rate = Some(value.parse().map_err(|_| "invalid rate")?),
                "--distribution" => {
                    c.hot = match value.as_str() {
                        "uniform" => false,
                        "hot" => true,
                        _ => return Err("invalid distribution".into()),
                    }
                }
                "--directory" => c.directory = PathBuf::from(value),
                "--valkey-server" => c.valkey_server = Some(PathBuf::from(value)),
                _ => return Err(format!("unknown option {arg}")),
            }
        }
        if c.threads == 0
            || c.keys < 2
            || c.payload == 0
            || c.repetitions == 0
            || c.sample_every == 0
            || !c.seconds.is_finite()
            || c.seconds <= 0.0
            || !c.warmup.is_finite()
            || c.warmup < 0.0
            || c.target_rate == Some(0)
            || c.hot_keys == 0
            || c.ttl_ms == 0
            || c.pipeline == 0
            || c.io_threads == 0
        {
            return Err("numeric options out of range".into());
        }
        if !c.shards.is_power_of_two() || c.shards > 65536 {
            return Err("shards must be a power of two <= 65536".into());
        }
        if c.mode == Mode::Durable && c.workload == Workload::Txn {
            return Err("cross-shard durable transaction equivalence is not established; use memory txn or the engine recovery tests".into());
        }
        if c.engine == Engine::NazoInline
            && (c.mode != Mode::Memory
                || c.payload != 64
                || !matches!(
                    c.workload,
                    Workload::Read | Workload::Mixed50 | Workload::Write
                ))
        {
            return Err(
                "nazo-inline supports only memory read/mixed50/write with --payload 64".into(),
            );
        }
        if c.engine == Engine::Generator
            && (c.mode != Mode::Memory
                || !matches!(
                    c.workload,
                    Workload::Read | Workload::Mixed50 | Workload::Write
                ))
        {
            return Err("generator diagnostic supports memory read/mixed50/write only".into());
        }
        if c.pipeline > 1
            && (c.engine != Engine::Valkey
                || !matches!(c.workload, Workload::Read | Workload::Write)
                || c.target_rate.is_some())
        {
            return Err(
                "pipeline > 1 is a separately labelled closed-loop Valkey read/write scenario"
                    .into(),
            );
        }
        Ok(c)
    }

    pub fn live_ttl(&self) -> Duration {
        if self.workload == Workload::TtlRead {
            Duration::from_secs_f64(self.warmup + self.seconds + 3600.0)
        } else {
            Duration::from_millis(self.ttl_ms)
        }
    }
}

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        // Worker seeds are separated by the SplitMix increment. Mixing the
        // initial state prevents their traces from being adjacent positions in
        // the same stream (which creates artificial cross-worker contention).
        Self(Self::mix(seed))
    }
    #[inline]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        Self::mix(self.0)
    }
    #[inline]
    fn mix(mut z: u64) -> u64 {
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn index(&mut self, c: &Config) -> usize {
        let hot = c.hot && !self.next().is_multiple_of(10);
        let range = if hot { c.hot_keys.min(c.keys) } else { c.keys };
        (self.next() % range as u64) as usize
    }
}

pub fn keys(count: usize) -> Vec<[u8; 16]> {
    (0..count)
        .map(|n| {
            let mut key = *b"nazo-key00000000";
            key[8..].copy_from_slice(&(n as u64).to_le_bytes());
            key
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn workers_do_not_replay_adjacent_key_sequences() {
        for base in [0u64, 0x4e415a4f53544154, u64::MAX] {
            let traces: Vec<Vec<u64>> = (0u64..32)
                .map(|worker| {
                    let mut rng =
                        Rng::new(base.wrapping_add(worker.wrapping_mul(0x9e3779b97f4a7c15)));
                    (0..64).map(|_| rng.next() % 65536).collect()
                })
                .collect();
            for left in 0..traces.len() {
                for right in left + 1..traces.len() {
                    let offset = right - left;
                    assert_ne!(
                        traces[left][offset..],
                        traces[right][..64 - offset],
                        "worker {right} repeats worker {left}'s key sequence at offset {offset}"
                    );
                }
            }
        }
    }
}
