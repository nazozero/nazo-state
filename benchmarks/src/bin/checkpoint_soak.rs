//! Finite-duration concurrent durable increments and checkpoints on one store.
//!
//! This checks acknowledged commits and a clean reopen on one host. It does not
//! establish long-term stability or power-loss durability. Use a real filesystem
//! for persistence observations; the newly created run directory is retained.
#![forbid(unsafe_code)]

use nazo_state::{Change, DurableStore};
use serde_json::json;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Config {
    seconds: u64,
    threads: usize,
    keys: u64,
    checkpoint_ms: u64,
    directory: PathBuf,
}

impl Config {
    fn parse() -> io::Result<Option<Self>> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let mut config = Self {
            seconds: 60,
            threads: 8,
            keys: 1024,
            checkpoint_ms: 5000,
            directory: PathBuf::from(format!(
                "benchmark-data/checkpoint-soak-{timestamp}-{}",
                std::process::id()
            )),
        };
        let mut args = std::env::args_os().skip(1);
        while let Some(option) = args.next() {
            if option == "--help" {
                println!(
                    "checkpoint_soak [--seconds 60] [--threads 8] [--keys 1024] \
                     [--checkpoint-ms 5000] [--directory NEW_PATH]\n\
                     Integer options must be positive. The run directory must not exist; \
                     it is retained. Outputs JSON lines. A finite single-host run and \
                     clean reopen do not prove long-term stability or power-loss durability."
                );
                return Ok(None);
            }
            let option = option.to_str().ok_or_else(|| invalid("non-UTF-8 option"))?;
            let value = args
                .next()
                .ok_or_else(|| invalid(format!("missing value for {option}")))?;
            if option == "--directory" {
                config.directory = PathBuf::from(value);
                continue;
            }
            let value = value
                .to_str()
                .ok_or_else(|| invalid(format!("non-UTF-8 number for {option}")))?;
            macro_rules! number {
                ($field:ident) => {
                    config.$field = value
                        .parse()
                        .map_err(|_| invalid(format!("invalid {option}: {value}")))?
                };
            }
            match option {
                "--seconds" => number!(seconds),
                "--threads" => number!(threads),
                "--keys" => number!(keys),
                "--checkpoint-ms" => number!(checkpoint_ms),
                _ => return Err(invalid(format!("unknown option: {option}"))),
            }
        }
        if config.seconds == 0
            || config.threads == 0
            || config.keys == 0
            || config.checkpoint_ms == 0
        {
            return Err(invalid("integer options must be positive"));
        }
        Ok(Some(config))
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn emit(value: serde_json::Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &value).map_err(io::Error::other)?;
    writeln!(output)?;
    output.flush()
}

// Also wake the controller and stop peers if a writer returns an error or panics.
struct StopOnExit<'a> {
    stop: &'a AtomicBool,
    controller: thread::Thread,
}
impl Drop for StopOnExit<'_> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.controller.unpark();
    }
}

fn writer(
    store: &DurableStore<u64, u64>,
    keys: u64,
    worker: usize,
    deadline: Instant,
    stop: &AtomicBool,
    committed: &AtomicU64,
) -> io::Result<u64> {
    // Fixed, distinct nonzero seeds; no shared generator or allocation per update.
    let mut random = (worker as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
    let mut accepted = 0u64;
    while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
        random ^= random >> 12;
        random ^= random << 25;
        random ^= random >> 27;
        let key = random.wrapping_mul(0x2545f4914f6cdd1d) % keys;
        let incremented = store.update(key, |entry| {
            match entry.and_then(|entry| entry.value.checked_add(1)) {
                Some(next) => (Change::set(next), true),
                None => (Change::Keep, false),
            }
        })?;
        if !incremented {
            return Err(io::Error::other(format!(
                "key {key} disappeared or its u64 value overflowed"
            )));
        }
        accepted = accepted
            .checked_add(1)
            .ok_or_else(|| io::Error::other("writer commit count overflow"))?;
        // Only count an acknowledgement returned by the public durable API.
        if committed.fetch_add(1, Ordering::Relaxed) == u64::MAX {
            return Err(io::Error::other("total commit count overflow"));
        }
    }
    Ok(accepted)
}

fn monitor(
    config: &Config,
    store: &DurableStore<u64, u64>,
    started: Instant,
    deadline: Instant,
    stop: &AtomicBool,
    committed: &AtomicU64,
) -> io::Result<u64> {
    let interval = Duration::from_millis(config.checkpoint_ms);
    let mut next = started
        .checked_add(interval)
        .ok_or_else(|| invalid("checkpoint interval exceeds the clock range"))?;
    let mut checkpoints = 0;
    loop {
        let now = Instant::now();
        if stop.load(Ordering::Relaxed) || now >= deadline {
            return Ok(checkpoints);
        }
        if now < next {
            thread::park_timeout(next.min(deadline).saturating_duration_since(now));
            continue;
        }
        let before = fs::metadata(config.directory.join("state.wal"))?.len();
        let committed_before = committed.load(Ordering::Relaxed);
        let checkpoint_started = Instant::now();
        store.checkpoint()?;
        let checkpoint_finished = Instant::now();
        let after = fs::metadata(config.directory.join("state.wal"))?.len();
        checkpoints += 1;
        emit(json!({
            "event": "checkpoint",
            "index": checkpoints,
            "started_elapsed_seconds": checkpoint_started.duration_since(started).as_secs_f64(),
            "completed_elapsed_seconds": checkpoint_finished.duration_since(started).as_secs_f64(),
            "checkpoint_ms": checkpoint_finished.duration_since(checkpoint_started).as_secs_f64() * 1000.0,
            "committed_ops_before": committed_before,
            "committed_ops": committed.load(Ordering::Relaxed),
            "wal_bytes_before": before,
            "wal_bytes_after": after,
        }))?;
        // Skip missed intervals instead of repeatedly checkpointing to catch up.
        next = checkpoint_finished
            .checked_add(interval)
            .ok_or_else(|| invalid("checkpoint interval exceeds the clock range"))?;
    }
}

fn snapshot(store: &DurableStore<u64, u64>, keys: u64) -> io::Result<(Vec<u64>, u64)> {
    if store.resident_len()? as u64 != keys {
        return Err(io::Error::other("resident key count changed"));
    }
    let mut values = Vec::new();
    let mut sum = 0u64;
    for key in 0..keys {
        let value = store
            .read(&key, |value| value.copied())?
            .ok_or_else(|| io::Error::other(format!("missing key {key}")))?;
        sum = sum
            .checked_add(value)
            .ok_or_else(|| io::Error::other("snapshot sum overflow"))?;
        values.push(value);
    }
    Ok((values, sum))
}

fn run(config: &Config) -> io::Result<()> {
    let setup_started = Instant::now();
    let parent = config
        .directory
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    fs::create_dir_all(parent)?;
    // Refuse existing data; never reset counters in a previously used store.
    fs::create_dir(&config.directory)?;
    File::open(parent)?.sync_all()?;
    let store = DurableStore::<u64, u64>::open(&config.directory)?;
    for key in 0..config.keys {
        store.insert(key, 0)?;
    }
    store.checkpoint()?;
    emit(json!({
        "event": "start",
        "directory": config.directory,
        "requested_seconds": config.seconds,
        "threads": config.threads,
        "keys": config.keys,
        "checkpoint_interval_ms": config.checkpoint_ms,
        "setup_seconds": setup_started.elapsed().as_secs_f64(),
        "initial_wal_bytes": fs::metadata(config.directory.join("state.wal"))?.len(),
        "operation": "atomic u64 +1; acknowledgement counted only after durable update succeeds",
        "timing": "includes thread startup and draining in-flight writes; excludes setup and verification",
        "wal_observation": "sizes are sampled adjacent to checkpoint; writers remain active and may append between observations",
        "scope": "finite single-host clean-reopen check; not proof of long-term stability or power-loss durability",
    }))?;

    let started = Instant::now();
    let deadline = started
        .checked_add(Duration::from_secs(config.seconds))
        .ok_or_else(|| invalid("run duration exceeds the clock range"))?;
    let stop = AtomicBool::new(false);
    let committed = AtomicU64::new(0);
    let controller = thread::current();
    let (checkpoints, joined_commits) = thread::scope(|scope| {
        let mut handles = Vec::new();
        let mut failure = None;
        for worker in 0..config.threads {
            let store = &store;
            let stop = &stop;
            let committed = &committed;
            let controller = controller.clone();
            match thread::Builder::new()
                .name(format!("checkpoint-writer-{worker}"))
                .spawn_scoped(scope, move || {
                    let _stop_on_exit = StopOnExit { stop, controller };
                    writer(store, config.keys, worker, deadline, stop, committed)
                }) {
                Ok(handle) => handles.push((worker, handle)),
                Err(error) => {
                    failure = Some(io::Error::other(format!("spawn writer {worker}: {error}")));
                    break;
                }
            }
        }
        let mut checkpoints = 0;
        if failure.is_none() {
            match monitor(config, &store, started, deadline, &stop, &committed) {
                Ok(count) => checkpoints = count,
                Err(error) => failure = Some(error),
            }
        }
        stop.store(true, Ordering::Relaxed);
        let mut joined_commits = 0u64;
        for (worker, handle) in handles {
            let result = match handle.join() {
                Ok(result) => result,
                Err(_) => Err(io::Error::other("writer panicked")),
            };
            match result {
                Ok(count) => match joined_commits.checked_add(count) {
                    Some(total) => joined_commits = total,
                    None => {
                        failure.get_or_insert_with(|| {
                            io::Error::other("joined commit count overflow")
                        });
                    }
                },
                Err(error) => {
                    failure.get_or_insert_with(|| {
                        io::Error::other(format!("writer {worker}: {error}"))
                    });
                }
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok((checkpoints, joined_commits)),
        }
    })?;
    let elapsed = started.elapsed();
    let accepted = committed.load(Ordering::Relaxed);
    if accepted != joined_commits {
        return Err(io::Error::other(
            "joined and observed acknowledgement counts differ",
        ));
    }

    let verify_started = Instant::now();
    let (values, sum) = snapshot(&store, config.keys)?;
    if sum != accepted {
        return Err(io::Error::other(format!(
            "live sum {sum} differs from acknowledged commits {accepted}"
        )));
    }
    let wal_bytes = fs::metadata(config.directory.join("state.wal"))?.len();
    drop(store);
    let reopen_started = Instant::now();
    let recovered = DurableStore::<u64, u64>::open(&config.directory)?;
    let reopen_seconds = reopen_started.elapsed().as_secs_f64();
    let (recovered_values, recovered_sum) = snapshot(&recovered, config.keys)?;
    if recovered_values != values || recovered_sum != accepted {
        return Err(io::Error::other(format!(
            "reopened values differ or sum {recovered_sum} differs from acknowledged commits {accepted}"
        )));
    }
    emit(json!({
        "event": "verified",
        "elapsed_seconds": elapsed.as_secs_f64(),
        "committed_ops": accepted,
        "ops_per_second": accepted as f64 / elapsed.as_secs_f64(),
        "checkpoints": checkpoints,
        "keys": config.keys,
        "live_sum": sum,
        "recovered_sum": recovered_sum,
        "per_key_recovery_equal": true,
        "wal_bytes_at_stop": wal_bytes,
        "reopen_seconds": reopen_seconds,
        "verification_seconds": verify_started.elapsed().as_secs_f64(),
        "directory": config.directory,
        "scope": "finite single-host clean-reopen check; not proof of long-term stability or power-loss durability",
    }))
}

fn main() -> ExitCode {
    match Config::parse() {
        Ok(Some(config)) => match run(&config) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "checkpoint_soak: FAIL: {error}; run directory retained: {}",
                    config.directory.display()
                );
                ExitCode::FAILURE
            }
        },
        Ok(None) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("checkpoint_soak: invalid arguments: {error}; use --help");
            ExitCode::FAILURE
        }
    }
}
