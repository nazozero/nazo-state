//! Closed-loop, acknowledged synchronous durable operations and exact recovery.
//! Five source-frozen Nazo variants; optional fixed-hash is diagnostic only.
//! All engines receive the same disjoint worker partitions and byte payloads.
//! Comparator failure/visibility guarantees still require the separate source audit.

#[allow(dead_code)]
#[path = "../../../../benchmarks/src/resources.rs"]
mod resources;
#[allow(dead_code)]
#[path = "../../../../benchmarks/src/resp.rs"]
mod resp;

use hdrhistogram::Histogram;
use kevy_embedded::{AppendFsync, Config as KevyConfig, Store as Kevy};
use resp::{Client, Reply};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Barrier, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
type Key = [u8; 16];

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Workload {
    Write,
    Tx2,
    Mixed50,
}

#[derive(Debug, Serialize)]
struct Config {
    engine: String,
    workload: Workload,
    workers: usize,
    keys: usize,
    payload: usize,
    operations_per_worker: u64,
    warmup_per_worker: u64,
    shards: usize,
    directory: PathBuf,
    server: Option<PathBuf>,
    checkpoint: bool,
}

impl Config {
    fn parse() -> Result<Self> {
        let mut config = Self {
            engine: "candidate".into(),
            workload: Workload::Write,
            workers: 1,
            keys: 256,
            payload: 64,
            operations_per_worker: 100_000,
            warmup_per_worker: 100,
            shards: 256,
            directory: std::env::current_dir()
                .map_err(err)?
                .join("durable-bench-data"),
            server: None,
            checkpoint: false,
        };
        let mut args = std::env::args().skip(1);
        let mut total_operations: Option<u64> = None;
        let mut total_warmup: Option<u64> = None;
        while let Some(name) = args.next() {
            if name == "--help" {
                println!(
                    "--engine candidate|baseline|lazy|writev|prior|kevy|redis|valkey --workload write|tx2|mixed50 --workers N --keys N --payload N --ops TOTAL --warmup-ops TOTAL --shards N --directory PARENT [--server EXECUTABLE] [--checkpoint]\nEach run creates and removes only its own child directory. --ops/--warmup-ops totals must divide by workers. --operations/--warmup specify per-worker counts instead. No timing repetitions are implicit. tx2 is a blind atomic two-key write. Kevy tx2 requires --shards 1. Default operations yield 100,000 samples per worker."
                );
                std::process::exit(0);
            }
            if name == "--checkpoint" {
                config.checkpoint = true;
                continue;
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value for {name}"))?;
            match name.as_str() {
                "--engine" => config.engine = value,
                "--workload" => {
                    config.workload = match value.as_str() {
                        "write" => Workload::Write,
                        "tx2" => Workload::Tx2,
                        "mixed50" => Workload::Mixed50,
                        _ => return Err("unknown workload".into()),
                    }
                }
                "--workers" => config.workers = value.parse().map_err(err)?,
                "--keys" => config.keys = value.parse().map_err(err)?,
                "--payload" => config.payload = value.parse().map_err(err)?,
                "--operations" => config.operations_per_worker = value.parse().map_err(err)?,
                "--warmup" => config.warmup_per_worker = value.parse().map_err(err)?,
                "--ops" => total_operations = Some(value.parse().map_err(err)?),
                "--warmup-ops" => total_warmup = Some(value.parse().map_err(err)?),
                "--shards" => config.shards = value.parse().map_err(err)?,
                "--directory" => config.directory = PathBuf::from(value),
                "--server" => config.server = Some(PathBuf::from(value)),
                _ => return Err(format!("unknown argument {name}")),
            }
        }
        for (total, per_worker) in [
            (total_operations, &mut config.operations_per_worker),
            (total_warmup, &mut config.warmup_per_worker),
        ] {
            if let Some(total) = total {
                if config.workers == 0 || !total.is_multiple_of(config.workers as u64) {
                    return Err("total operations/warmup must divide evenly by workers".into());
                }
                *per_worker = total / config.workers as u64;
            }
        }
        if ![
            "candidate",
            "baseline",
            "lazy",
            "writev",
            "prior",
            "kevy",
            "redis",
            "valkey",
        ]
        .contains(&config.engine.as_str())
        {
            return Err("unknown engine".into());
        }
        if config.workers == 0
            || config.keys == 0
            || config.operations_per_worker == 0
            || config.payload < 16
            || !config.keys.is_multiple_of(config.workers)
            || config.shards == 0
            || !config.shards.is_power_of_two()
            || config
                .warmup_per_worker
                .checked_add(config.operations_per_worker)
                .is_none()
        {
            return Err("positive workers/keys/operations, payload>=16, keys divisible by workers, power-of-two shards and nonoverflowing operation count required".into());
        }
        if config.workload == Workload::Tx2 {
            if !(config.keys / config.workers).is_multiple_of(2) {
                return Err("tx2 needs an even key count in every worker partition".into());
            }
            if config.engine == "kevy" && config.shards != 1 {
                return Err(
                    "Kevy cross-shard durable transactions are not atomic; tx2 requires --shards 1"
                        .into(),
                );
            }
        }
        if ["redis", "valkey"].contains(&config.engine.as_str()) && config.server.is_none() {
            return Err("RESP engines require --server; no existing server may be used".into());
        }
        if config.checkpoint
            && !["candidate", "baseline", "lazy", "writev", "prior"]
                .contains(&config.engine.as_str())
        {
            return Err("--checkpoint is an explicitly separate Nazo checkpoint experiment".into());
        }
        Ok(config)
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn key(index: usize) -> Key {
    let mut key = [0; 16];
    key[..8].copy_from_slice(&(index as u64).to_le_bytes());
    key[8..].copy_from_slice(&0x5045_5253_4953_5431u64.to_le_bytes());
    key
}

fn payload(bytes: &mut [u8], index: usize, sequence: u64) {
    bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
    bytes[8..16].copy_from_slice(&sequence.to_le_bytes());
}

// Fixed pseudorandom suffix avoids compressible filler and is built outside
// timing. Only the exact key/sequence header changes for each logical write.
fn template(length: usize) -> Vec<u8> {
    let mut bytes = vec![0; length];
    let mut state = 0x5045_5253_4953_5431u64;
    for byte in &mut bytes {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *byte = state as u8;
    }
    bytes
}

struct Server {
    child: Child,
    address: String,
    version: String,
    loading_polls: u64,
}

impl Server {
    fn start(config: &Config, directory: &Path) -> Result<Self> {
        let binary = config.server.as_ref().ok_or("missing server binary")?;
        let version = Command::new(binary)
            .arg("--version")
            .output()
            .map_err(err)?;
        if !version.status.success() {
            return Err("server --version failed".into());
        }
        let listener = TcpListener::bind("127.0.0.1:0").map_err(err)?;
        let port = listener.local_addr().map_err(err)?.port();
        drop(listener);
        let log = File::options()
            .create(true)
            .append(true)
            .open(directory.join("server.log"))
            .map_err(err)?;
        let child = Command::new(binary)
            .args([
                "--bind",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--save",
                "",
                "--protected-mode",
                "yes",
                "--daemonize",
                "no",
                "--loglevel",
                "warning",
                "--io-threads",
                "1",
                "--appendonly",
                "yes",
                "--appendfsync",
                "always",
                "--no-appendfsync-on-rewrite",
                "no",
                "--auto-aof-rewrite-percentage",
                "0",
                "--aof-load-truncated",
                "no",
                "--dir",
            ])
            .arg(directory)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(err)?)
            .stderr(log)
            .spawn()
            .map_err(err)?;
        let mut server = Self {
            child,
            address: format!("127.0.0.1:{port}"),
            version: String::from_utf8_lossy(&version.stdout).trim().into(),
            loading_polls: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if server.child.try_wait().map_err(err)?.is_some() || Instant::now() >= deadline {
                return Err(format!(
                    "server startup failed: {}",
                    fs::read_to_string(directory.join("server.log")).unwrap_or_default()
                ));
            }
            if let Ok(mut client) = Client::connect(&server.address)
                && let Ok(Reply::Bulk(info)) = client.execute(&[b"INFO", b"server"])
            {
                let pid = std::str::from_utf8(info)
                    .map_err(err)?
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("process_id:")
                            .and_then(|id| id.trim().parse::<u32>().ok())
                    });
                if pid != Some(server.child.id()) {
                    return Err(
                        "RESP endpoint is not the child created by this benchmark; refusing writes"
                            .into(),
                    );
                }
                // INFO is allowed while an AOF is still loading. Identity alone
                // does not mean reads/writes can run: await a normal PING reply.
                match client.execute(&[b"PING"]) {
                    Ok(Reply::Simple(b"PONG")) => break,
                    Err(error) if error.to_string().starts_with("LOADING ") => {
                        server.loading_polls += 1;
                    }
                    Ok(reply) => return Err(format!("unexpected startup PING reply {reply:?}")),
                    Err(error) => return Err(err(error)),
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(server)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum Backend {
    Candidate(nazo_regression_candidate::DurableStore<Key, Vec<u8>>),
    Lazy(nazo_regression_lazy::DurableStore<Key, Vec<u8>>),
    Writev(nazo_regression_writev::DurableStore<Key, Vec<u8>>),
    Prior(nazo_regression_prior::DurableStore<Key, Vec<u8>>),
    Baseline(nazo_regression_baseline::DurableStore<Key, Vec<u8>>),
    Kevy(Kevy),
    Resp(Server),
}

impl Backend {
    #[cfg(feature = "diagnostic")]
    fn take_diagnostic(&self) -> [u64; 12] {
        match self {
            Self::Candidate(_) => nazo_regression_candidate::__research_take(),
            Self::Baseline(_) => nazo_regression_baseline::__research_take(),
            Self::Lazy(_) => nazo_regression_lazy::__research_take(),
            Self::Writev(_) => nazo_regression_writev::__research_take(),
            Self::Prior(_) => nazo_regression_prior::__research_take(),
            Self::Kevy(_) | Self::Resp(_) => [0; 12],
        }
    }

    fn open(config: &Config, directory: &Path) -> Result<Self> {
        match config.engine.as_str() {
            "candidate" => Ok(Self::Candidate(
                nazo_regression_candidate::DurableStore::open_with_shards(directory, config.shards)
                    .map_err(err)?,
            )),
            "lazy" => Ok(Self::Lazy(
                nazo_regression_lazy::DurableStore::open_with_shards(directory, config.shards)
                    .map_err(err)?,
            )),
            "writev" => Ok(Self::Writev(
                nazo_regression_writev::DurableStore::open_with_shards(directory, config.shards)
                    .map_err(err)?,
            )),
            "prior" => Ok(Self::Prior(
                nazo_regression_prior::DurableStore::open_with_shards(directory, config.shards)
                    .map_err(err)?,
            )),
            "baseline" => Ok(Self::Baseline(
                nazo_regression_baseline::DurableStore::open_with_shards(directory, config.shards)
                    .map_err(err)?,
            )),
            "kevy" => Ok(Self::Kevy(
                Kevy::open(
                    KevyConfig::default()
                        .with_shards(config.shards)
                        .with_ttl_reaper_manual()
                        .with_persist(directory)
                        .with_appendfsync(AppendFsync::Always),
                )
                .map_err(err)?,
            )),
            _ => Ok(Self::Resp(Server::start(config, directory)?)),
        }
    }
    fn key_shards(&self, keys: usize) -> Option<Vec<usize>> {
        match self {
            Self::Candidate(store) => Some(
                (0..keys)
                    .map(|index| store.__research_shard(&key(index)))
                    .collect(),
            ),
            Self::Baseline(store) => Some(
                (0..keys)
                    .map(|index| store.__research_shard(&key(index)))
                    .collect(),
            ),
            Self::Lazy(store) => Some(
                (0..keys)
                    .map(|index| store.__research_shard(&key(index)))
                    .collect(),
            ),
            Self::Writev(store) => Some(
                (0..keys)
                    .map(|index| store.__research_shard(&key(index)))
                    .collect(),
            ),
            Self::Prior(store) => Some(
                (0..keys)
                    .map(|index| store.__research_shard(&key(index)))
                    .collect(),
            ),
            _ => None,
        }
    }
    fn server_pid(&self) -> Option<u32> {
        if let Self::Resp(server) = self {
            Some(server.child.id())
        } else {
            None
        }
    }
    fn loading_polls(&self) -> Option<u64> {
        match self {
            Self::Resp(server) => Some(server.loading_polls),
            _ => None,
        }
    }
    fn version(&self) -> String {
        match self {
            Self::Candidate(_) => "working-tree candidate (record source manifest)".into(),
            Self::Lazy(_) => "baseline with prior lazy persistence clocks only".into(),
            Self::Writev(_) => "baseline with prior bounded writev journal only".into(),
            Self::Prior(_) => "fea801e0e62a8936300f9520768d37836c7986ab".into(),
            Self::Baseline(_) => "306d40af3cbf2fa591ddc7735064078ce2000903".into(),
            Self::Kevy(_) => {
                "kevy-embedded 7.0.0 / e756b61f68c90f889757914eed4ebe608e1ea0dd".into()
            }
            Self::Resp(server) => server.version.clone(),
        }
    }
    fn checkpoint(&self) -> Result<()> {
        match self {
            Self::Candidate(store) => store.checkpoint().map_err(err),
            Self::Lazy(store) => store.checkpoint().map_err(err),
            Self::Writev(store) => store.checkpoint().map_err(err),
            Self::Prior(store) => store.checkpoint().map_err(err),
            Self::Baseline(store) => store.checkpoint().map_err(err),
            _ => Err("unsupported checkpoint".into()),
        }
    }
}

struct Worker<'a> {
    backend: &'a Backend,
    client: Option<Client>,
}

impl<'a> Worker<'a> {
    fn new(backend: &'a Backend) -> Result<Self> {
        let client = if let Backend::Resp(server) = backend {
            Some(Client::connect(&server.address).map_err(err)?)
        } else {
            None
        };
        Ok(Self { backend, client })
    }
    fn set(&mut self, key: Key, value: &[u8]) -> Result<()> {
        match self.backend {
            Backend::Candidate(store) => store.insert(key, value.to_vec()).map(|_| ()).map_err(err),
            Backend::Lazy(store) => store.insert(key, value.to_vec()).map(|_| ()).map_err(err),
            Backend::Writev(store) => store.insert(key, value.to_vec()).map(|_| ()).map_err(err),
            Backend::Prior(store) => store.insert(key, value.to_vec()).map(|_| ()).map_err(err),
            Backend::Baseline(store) => store.insert(key, value.to_vec()).map(|_| ()).map_err(err),
            Backend::Kevy(store) => store.set(&key, value).map(|_| ()).map_err(err),
            Backend::Resp(_) => expect_ok(
                self.client
                    .as_mut()
                    .unwrap()
                    .execute(&[b"SET", &key, value])
                    .map_err(err)?,
            ),
        }
    }
    fn pair(&mut self, first: Key, a: &[u8], second: Key, b: &[u8]) -> Result<()> {
        match self.backend {
            Backend::Candidate(store) => store
                .transaction([first, second], |_| {
                    (
                        [
                            nazo_regression_candidate::Change::set(a.to_vec()),
                            nazo_regression_candidate::Change::set(b.to_vec()),
                        ],
                        (),
                    )
                })
                .map_err(err),
            Backend::Lazy(store) => store
                .transaction([first, second], |_| {
                    (
                        [
                            nazo_regression_lazy::Change::set(a.to_vec()),
                            nazo_regression_lazy::Change::set(b.to_vec()),
                        ],
                        (),
                    )
                })
                .map_err(err),
            Backend::Writev(store) => store
                .transaction([first, second], |_| {
                    (
                        [
                            nazo_regression_writev::Change::set(a.to_vec()),
                            nazo_regression_writev::Change::set(b.to_vec()),
                        ],
                        (),
                    )
                })
                .map_err(err),
            Backend::Prior(store) => store
                .transaction([first, second], |_| {
                    (
                        [
                            nazo_regression_prior::Change::set(a.to_vec()),
                            nazo_regression_prior::Change::set(b.to_vec()),
                        ],
                        (),
                    )
                })
                .map_err(err),
            Backend::Baseline(store) => store
                .transaction([first, second], |_| {
                    (
                        [
                            nazo_regression_baseline::Change::set(a.to_vec()),
                            nazo_regression_baseline::Change::set(b.to_vec()),
                        ],
                        (),
                    )
                })
                .map_err(err),
            Backend::Kevy(store) => store
                .atomic(|tx| {
                    tx.set(&first, a);
                    tx.set(&second, b);
                    Ok(())
                })
                .map_err(err),
            Backend::Resp(_) => expect_ok(
                self.client
                    .as_mut()
                    .unwrap()
                    .execute(&[b"MSET", &first, a, &second, b])
                    .map_err(err)?,
            ),
        }
    }
    fn equal(&mut self, key: Key, expected: &[u8]) -> Result<bool> {
        match self.backend {
            Backend::Candidate(store) => store
                .read(&key, |value| {
                    value.is_some_and(|v| v.as_slice() == expected)
                })
                .map_err(err),
            Backend::Lazy(store) => store
                .read(&key, |value| {
                    value.is_some_and(|v| v.as_slice() == expected)
                })
                .map_err(err),
            Backend::Writev(store) => store
                .read(&key, |value| {
                    value.is_some_and(|v| v.as_slice() == expected)
                })
                .map_err(err),
            Backend::Prior(store) => store
                .read(&key, |value| {
                    value.is_some_and(|v| v.as_slice() == expected)
                })
                .map_err(err),
            Backend::Baseline(store) => store
                .read(&key, |value| {
                    value.is_some_and(|v| v.as_slice() == expected)
                })
                .map_err(err),
            Backend::Kevy(store) => store
                .get_with(&key, |value| value.is_some_and(|v| v == expected))
                .map_err(err),
            Backend::Resp(_) => match self
                .client
                .as_mut()
                .unwrap()
                .execute(&[b"GET", &key])
                .map_err(err)?
            {
                Reply::Bulk(value) => Ok(value == expected),
                Reply::Nil => Ok(false),
                reply => Err(format!("unexpected GET reply {reply:?}")),
            },
        }
    }
}

impl Worker<'_> {
    fn cardinality(&mut self) -> Result<usize> {
        match self.backend {
            Backend::Candidate(store) => store.resident_len().map_err(err),
            Backend::Lazy(store) => store.resident_len().map_err(err),
            Backend::Writev(store) => store.resident_len().map_err(err),
            Backend::Prior(store) => store.resident_len().map_err(err),
            Backend::Baseline(store) => store.resident_len().map_err(err),
            Backend::Kevy(store) => Ok(store.dbsize()),
            Backend::Resp(_) => match self
                .client
                .as_mut()
                .unwrap()
                .execute(&[b"DBSIZE"])
                .map_err(err)?
            {
                Reply::Integer(size) => usize::try_from(size).map_err(err),
                reply => Err(format!("unexpected DBSIZE reply {reply:?}")),
            },
        }
    }
}

fn expect_ok(reply: Reply<'_>) -> Result<()> {
    if reply == Reply::Simple(b"OK") {
        Ok(())
    } else {
        Err(format!("unexpected write reply {reply:?}"))
    }
}

#[derive(Serialize)]
struct Snapshot {
    client: resources::Usage,
    server: Option<resources::Usage>,
}
impl Snapshot {
    fn read(server: Option<u32>, ticks: f64) -> Self {
        Self {
            client: resources::usage(std::process::id(), ticks),
            server: server.map(|pid| resources::usage(pid, ticks)),
        }
    }
    fn cpu(&self) -> Option<f64> {
        match self.server {
            Some(server) => self
                .client
                .cpu_seconds
                .zip(server.cpu_seconds)
                .map(|(a, b)| a + b),
            None => self.client.cpu_seconds,
        }
    }
    fn rss(&self) -> Option<u64> {
        match self.server {
            Some(s) => self.client.rss_kib.zip(s.rss_kib).map(|(a, b)| a + b),
            None => self.client.rss_kib,
        }
    }
    fn pss(&self) -> Option<u64> {
        match self.server {
            Some(s) => self.client.pss_kib.zip(s.pss_kib).map(|(a, b)| a + b),
            None => self.client.pss_kib,
        }
    }
}

fn resource_interval(before: Snapshot, after: Snapshot) -> Value {
    let client_cpu = before
        .client
        .cpu_seconds
        .zip(after.client.cpu_seconds)
        .map(|(before, after)| after - before);
    let server_cpu = match (before.server, after.server) {
        (Some(before), Some(after)) => before
            .cpu_seconds
            .zip(after.cpu_seconds)
            .map(|(before, after)| after - before),
        (None, Some(after)) => after.cpu_seconds,
        (_, None) => None,
    };
    let total_cpu = match after.server {
        Some(_) => client_cpu
            .zip(server_cpu)
            .map(|(client, server)| client + server),
        None => client_cpu,
    };
    json!({
        "client_cpu_seconds":client_cpu,"server_cpu_seconds":server_cpu,
        "cpu_seconds_total":total_cpu,
        "total_rss_kib_before":before.rss(),"total_rss_kib_after":after.rss(),
        "total_pss_kib_before":before.pss(),"total_pss_kib_after":after.pss(),
        "resources_before":before,"resources_after":after,
        "memory_scope":"RSS/PSS are immediate interval endpoints, not transient interval peaks. Each lifetime_rss_peak_kib is the OS-reported VmHWM from /proc/PID/status for that process's entire lifetime, including earlier phases; it is not a checkpoint/recovery peak or a simultaneous summed peak",
        "cpu_scope":"/proc/PID/stat user+system ticks. Same-PID CPU is after minus before; a newly started RESP server contributes its cumulative CPU since startup. CPU includes resource-observation overhead; no extra --version subprocess CPU is counted"
    })
}

struct WorkerResult {
    state: Vec<u64>,
    completed: u64,
    writes: u64,
    reads: u64,
    histogram: Histogram<u64>,
    finished: Duration,
    start_lag: Duration,
    #[cfg(feature = "diagnostic")]
    diagnostic: Vec<[u64; 13]>,
}

struct PreparedWork<'a> {
    worker: Worker<'a>,
    state: Vec<u64>,
    histogram: Histogram<u64>,
    a: Vec<u8>,
    b: Vec<u8>,
    #[cfg(feature = "diagnostic")]
    diagnostic: Vec<[u64; 13]>,
}

fn run_worker(
    prepared: PreparedWork<'_>,
    config: &Config,
    id: usize,
    operations: u64,
    offset: u64,
    epoch: &Instant,
) -> Result<WorkerResult> {
    let PreparedWork {
        mut worker,
        mut state,
        mut histogram,
        mut a,
        mut b,
        #[cfg(feature = "diagnostic")]
        mut diagnostic,
    } = prepared;
    let base = id * state.len();
    let mut random = 0x9e3779b97f4a7c15u64 ^ ((id as u64 + 1) * 0x10001);
    let mut writes = 0;
    let mut reads = 0;
    let start_lag = epoch.elapsed();
    for step in 0..operations {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        let sequence = offset + step + 1;
        let slot = if config.workload == Workload::Tx2 {
            (random as usize % (state.len() / 2)) * 2
        } else {
            random as usize % state.len()
        };
        let index = base + slot;
        let reading = config.workload == Workload::Mixed50 && step % 2 == 1;
        payload(&mut a, index, if reading { state[slot] } else { sequence });
        if config.workload == Workload::Tx2 {
            payload(&mut b, index + 1, sequence);
        }
        let first = key(index);
        let second = key(index + 1);
        let start = Instant::now();
        if reading {
            if !worker.equal(first, &a)? {
                return Err(format!(
                    "read mismatch for key {index} at sequence {sequence}"
                ));
            }
        } else if config.workload == Workload::Tx2 {
            worker.pair(first, &a, second, &b)?;
        } else {
            worker.set(first, &a)?;
        }
        let service_ns = u64::try_from(start.elapsed().as_nanos())
            .map_err(err)?
            .max(1);
        #[cfg(feature = "diagnostic")]
        {
            // Take after the service timestamp. Storage is reserved before the
            // phase, and no code in this block exists in the normal executable.
            let metrics = worker.backend.take_diagnostic();
            let mut row = [0; 13];
            row[0] = service_ns;
            row[1..].copy_from_slice(&metrics);
            diagnostic.push(row);
        }
        histogram.record(service_ns).map_err(err)?;
        if reading {
            reads += 1;
        } else {
            writes += 1;
            state[slot] = sequence;
            if config.workload == Workload::Tx2 {
                state[slot + 1] = sequence;
            }
        }
    }
    Ok(WorkerResult {
        state,
        completed: operations,
        writes,
        reads,
        histogram,
        finished: epoch.elapsed(),
        start_lag,
        #[cfg(feature = "diagnostic")]
        diagnostic,
    })
}

fn phase(
    backend: &Backend,
    config: &Config,
    states: Vec<Vec<u64>>,
    operations: u64,
    offset: u64,
    ticks: f64,
) -> Result<(Vec<Vec<u64>>, Value)> {
    let workers: Vec<_> = states
        .into_iter()
        .map(|state| {
            Ok(PreparedWork {
                worker: Worker::new(backend)?,
                state,
                histogram: Histogram::new_with_bounds(1, 3_600_000_000_000, 3).map_err(err)?,
                a: template(config.payload),
                b: template(config.payload),
                #[cfg(feature = "diagnostic")]
                diagnostic: Vec::with_capacity(usize::try_from(operations).map_err(err)?),
            })
        })
        .collect::<Result<_>>()?;
    let ready = Barrier::new(config.workers + 1);
    let start = Barrier::new(config.workers + 1);
    let epoch = OnceLock::new();
    let (results, before, after, process_clock_ns) = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (id, prepared) in workers.into_iter().enumerate() {
            let ready = &ready;
            let start = &start;
            let epoch = &epoch;
            handles.push(scope.spawn(move || {
                #[cfg(feature = "diagnostic")]
                let _ = prepared.worker.backend.take_diagnostic();
                ready.wait();
                start.wait();
                run_worker(
                    prepared,
                    config,
                    id,
                    operations,
                    offset,
                    epoch.get().unwrap(),
                )
            }));
        }
        ready.wait();
        let before = Snapshot::read(backend.server_pid(), ticks);
        let clock_before = process_cpu_ns();
        epoch.set(Instant::now()).unwrap();
        start.wait();
        let results: Result<Vec<_>> = handles
            .into_iter()
            .map(|h| h.join().map_err(|_| "worker panicked".to_string())?)
            .collect();
        let clock_after = process_cpu_ns();
        let after = Snapshot::read(backend.server_pid(), ticks);
        let process_clock_ns = clock_before
            .zip(clock_after)
            .and_then(|(a, b)| b.checked_sub(a));
        (results, before, after, process_clock_ns)
    });
    let results = results?;
    let elapsed = results
        .iter()
        .map(|r| r.finished)
        .max()
        .unwrap()
        .as_secs_f64();
    let samples: u64 = results.iter().map(|r| r.completed).sum();
    let writes: u64 = results.iter().map(|r| r.writes).sum();
    let reads: u64 = results.iter().map(|r| r.reads).sum();
    let mut histogram = Histogram::<u64>::new_with_bounds(1, 3_600_000_000_000, 3).map_err(err)?;
    for result in &results {
        histogram.add(&result.histogram).map_err(err)?;
    }
    assert_eq!(histogram.len(), samples);
    let cpu = before.cpu().zip(after.cpu()).map(|(a, b)| b - a);
    let output = json!({
        "completed":samples,"writes":writes,"reads":reads,"logical_writes":writes * if config.workload == Workload::Tx2 {2} else {1},"errors":0,
        "seconds":elapsed,"operations_per_second":samples as f64 / elapsed,
        "latency_ns":{"samples":histogram.len(),"p50":histogram.value_at_quantile(0.5),"p95":histogram.value_at_quantile(0.95),"p99":histogram.value_at_quantile(0.99),"p999":histogram.value_at_quantile(0.999),"max":histogram.max(),"significant_digits":3,"p999_upper_tail_samples":samples as f64 * 0.001,"p999_admitted":samples>=100_000},
        "latency_histogram_upper_ns_count":histogram.iter_recorded().map(|v|[v.value_iterated_to(),v.count_since_last_iteration()]).collect::<Vec<_>>(),
        "worker_completed":results.iter().map(|r|r.completed).collect::<Vec<_>>(),
        "worker_start_lag_ns":results.iter().map(|r|r.start_lag.as_nanos()).collect::<Vec<_>>(),
        "worker_finish_ns":results.iter().map(|r|r.finished.as_nanos()).collect::<Vec<_>>(),
        "cpu_seconds_total":cpu,"cpu_ns_per_operation":cpu.map(|c|c*1e9/samples as f64),"mean_cpu_cores_total":cpu.map(|c|c/elapsed),
        "client_process_clock_ns":process_clock_ns,"client_process_clock_ns_per_operation":process_clock_ns.map(|c|c as f64/samples as f64),
        "process_clock_scope":"CLOCK_PROCESS_CPUTIME_ID for the benchmark process only, including embedded engine threads; external RESP server CPU remains separately accounted by proc ticks",
        "total_rss_kib_before":before.rss(),"total_rss_kib_after":after.rss(),"total_pss_kib_before":before.pss(),"total_pss_kib_after":after.pss(),
        "resources_before":before,"resources_after":after,
        "resource_scope":"whole client process including all engine threads, plus known RESP server PID; RSS/PSS are endpoints, not peaks; CPU endpoints include measurement-thread teardown",
        "latency_scope":"closed-loop service time, all successful operations; payload generation and histogram insertion excluded from service latency but included in throughput and CPU; mixed reads compare all bytes"
    });
    #[cfg(feature = "diagnostic")]
    let output = {
        let mut output = output;
        output["diagnostic"] = json!({
            "fields":["service_ns","precommit_ns","serialize_ns","queue_lock_ns","frame_prepare_write_ns","sync_ns","leader_finish_ns","committer_total_ns","leader_count","leader_batch_frames","condvar_wait_ns","durable_change_or_tx_total_ns","condvar_wait_count"],
            "worker_joint_samples":results.iter().map(|r|&r.diagnostic).collect::<Vec<_>>(),
            "scope":"diagnostic-only executable; internal timestamps perturb operation and batching costs. Each worker retains operation order. Inclusive committer, wait and durable totals overlap other fields and must not be summed. Follower sync is represented in its wait, not its own sync_ns. External engines have zero internal metrics."
        });
        output
    };
    Ok((results.into_iter().map(|r| r.state).collect(), output))
}

fn process_cpu_ns() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes the valid timespec pointer synchronously.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) } != 0 {
        return None;
    }
    u64::try_from(time.tv_sec)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(time.tv_nsec).ok()?)
}

fn verify(backend: &Backend, config: &Config, states: &[Vec<u64>]) -> Result<u64> {
    let mut worker = Worker::new(backend)?;
    let mut expected = template(config.payload);
    let mut count = 0;
    for (id, sequences) in states.iter().enumerate() {
        for (slot, &sequence) in sequences.iter().enumerate() {
            let index = id * sequences.len() + slot;
            payload(&mut expected, index, sequence);
            if !worker.equal(key(index), &expected)? {
                return Err(format!(
                    "exact state mismatch at key {index}, expected sequence {sequence}"
                ));
            }
            count += 1;
        }
    }
    let cardinality = worker.cardinality()?;
    if cardinality != config.keys {
        return Err(format!(
            "state cardinality mismatch: expected {}, got {cardinality}",
            config.keys
        ));
    }
    Ok(count)
}

fn bytes_on_disk(path: &Path) -> io::Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            bytes += bytes_on_disk(&entry.path())?;
        } else if metadata.is_file() {
            bytes += metadata.len();
        }
    }
    Ok(bytes)
}

// Establish a stable initial directory/file namespace for the steady-state
// comparison. Does not alter any operation's configured fsync policy.
fn sync_tree(path: &Path) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        } else if entry.file_type()?.is_file() {
            File::open(entry.path())?.sync_all()?;
        }
    }
    File::open(path)?.sync_all()
}

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn phase_marker(name: &str) {
    if std::env::var_os("NAZO_PHASE_MARKERS").is_some() {
        eprintln!("NAZO_PHASE {name} pid={}", std::process::id());
    }
}

fn run(config: Config) -> Result<Value> {
    fs::create_dir_all(&config.directory).map_err(err)?;
    let directory = config.directory.join(format!(
        "nazo-persistence-{}-{}",
        config.engine,
        std::process::id()
    ));
    fs::create_dir(&directory).map_err(err)?;
    let directory = Directory(fs::canonicalize(directory).map_err(err)?);
    let ticks = resources::ticks_per_second()?;
    let open_start = Instant::now();
    let backend = Backend::open(&config, &directory.0)?;
    let initial_open_seconds = open_start.elapsed().as_secs_f64();
    let version = backend.version();
    let key_shards = backend.key_shards(config.keys);
    let initialize = Instant::now();
    let mut worker = Worker::new(&backend)?;
    let mut value = template(config.payload);
    for index in 0..config.keys {
        payload(&mut value, index, 0);
        worker.set(key(index), &value)?;
    }
    drop(worker);
    sync_tree(&directory.0).map_err(err)?;
    // The child name, and any newly created parent names, need directory syncs
    // too. Setup is outside the measured operation interval.
    let mut ancestor = directory.0.parent();
    while let Some(path) = ancestor {
        File::open(path)
            .and_then(|file| file.sync_all())
            .map_err(err)?;
        ancestor = path.parent();
    }
    let initialize_seconds = initialize.elapsed().as_secs_f64();
    let states = vec![vec![0; config.keys / config.workers]; config.workers];
    phase_marker("warmup_start");
    let (states, warmup) = phase(
        &backend,
        &config,
        states,
        config.warmup_per_worker,
        0,
        ticks,
    )?;
    phase_marker("warmup_end");
    let disk_before = bytes_on_disk(&directory.0).map_err(err)?;
    phase_marker("measurement_start");
    let (states, measurement) = phase(
        &backend,
        &config,
        states,
        config.operations_per_worker,
        config.warmup_per_worker,
        ticks,
    )?;
    phase_marker("measurement_end");
    let disk_after = bytes_on_disk(&directory.0).map_err(err)?;
    let verify_start = Instant::now();
    let verified_keys = verify(&backend, &config, &states)?;
    let verify_seconds = verify_start.elapsed().as_secs_f64();
    let checkpoint = if config.checkpoint {
        let before = Snapshot::read(backend.server_pid(), ticks);
        let start = Instant::now();
        backend.checkpoint()?;
        let seconds = start.elapsed().as_secs_f64();
        let after = Snapshot::read(backend.server_pid(), ticks);
        let resources = resource_interval(before, after);
        Some(
            json!({"seconds":seconds,"resources":resources,"bytes_before":disk_after,"bytes_after":bytes_on_disk(&directory.0).map_err(err)?,"verified_keys":verify(&backend,&config,&states)?,"resource_interval_scope":"checkpoint call only; subsequent file-length traversal and state verification excluded"}),
        )
    } else {
        None
    };
    drop(backend);
    let reopen_before = Snapshot::read(None, ticks);
    phase_marker("recovery_start");
    let reopen_start = Instant::now();
    let recovered = Backend::open(&config, &directory.0)?;
    let reopen_seconds = reopen_start.elapsed().as_secs_f64();
    phase_marker("recovery_end");
    let reopen_after = Snapshot::read(recovered.server_pid(), ticks);
    let reopen_resources = resource_interval(reopen_before, reopen_after);
    let loading_polls = recovered.loading_polls();
    let recovered_key_shards = recovered.key_shards(config.keys);
    let verify_start = Instant::now();
    let recovered_keys = verify(&recovered, &config, &states)?;
    let recovered_verify_seconds = verify_start.elapsed().as_secs_f64();
    let recovery_resources = Snapshot::read(recovered.server_pid(), ticks);
    drop(recovered);
    fs::remove_dir_all(&directory.0).map_err(err)?;
    let equivalence = match config.engine.as_str() {
        "candidate" | "baseline" | "lazy" | "writev" | "prior" => {
            "same Nazo contract: sync-before-publication, atomic frame recovery, fail-stop I/O"
        }
        "kevy" => {
            "Always successful-path control; not a full equivalent guarantee: injected sync failure can leave new data visible; cross-shard durable transactions excluded"
        }
        _ => {
            "always-AOF single-server synchronous-response control; acknowledged data is synced before response under audited source ordering; TCP/service resources included; no power-loss validation"
        }
    };
    Ok(
        json!({"schema":2,"hash_mode":if cfg!(feature="fixed-hash") {"fixed DefaultHasher, benchmark-only Nazo source transform"} else {"production RandomState, independent mapping recorded per open"},"key_shards":key_shards,"recovered_key_shards":recovered_key_shards,"config":config,"version":version,"equivalence":equivalence,"clock_ticks_per_second":ticks,"setup":{"open_seconds":initial_open_seconds,"initialize_seconds":initialize_seconds,"initial_namespace_synced":true},"warmup":warmup,"measurement":measurement,"disk":{"bytes_before":disk_before,"bytes_after":disk_after,"growth_bytes":disk_after.saturating_sub(disk_before),"scope":"logical regular-file lengths including logs; not allocated blocks or device write amplification"},"verification":{"keys":verified_keys,"all_payload_bytes":true,"cardinality_checked":true,"seconds":verify_seconds},"checkpoint":checkpoint,"recovery":{"open_seconds":reopen_seconds,"loading_polls":loading_polls,"open_resources":reopen_resources,"open_resource_scope":"old backend already dropped; open/startup only, before verification. Embedded: parent CPU delta. RESP: parent CPU delta plus new server cumulative CPU. Wall time includes startup polling and --version probe; probe subprocess CPU is excluded","verified_keys":recovered_keys,"all_payload_bytes":true,"cardinality_checked":true,"verify_seconds":recovered_verify_seconds,"resources":recovery_resources,"scope":"embedded clean close/reopen or RESP post-ack SIGKILL/restart; no power-loss claim"},"directory_removed_on_return":true}),
    )
}

fn main() {
    match Config::parse().and_then(run) {
        Ok(value) => println!("{value}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
