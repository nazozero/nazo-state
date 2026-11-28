mod backend;
mod config;
#[allow(dead_code)] // Reusable reference operations include NX+TTL API checks.
mod kevy_reference;
mod resources;
mod resp;
mod runner;

use backend::{Generator, KevyBackend, NativeInline, Nazo, Valkey};
use config::{Config, Engine};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize)]
struct Report<'a> {
    schema: u32,
    harness_version: u32,
    unix_seconds: u64,
    repetition: usize,
    config: &'a Config,
    measurement: runner::Measurement,
    rustc: &'static str,
    source_revision: String,
    source_dirty: bool,
    kevy_version: &'static str,
    valkey_version: Option<String>,
    kernel: String,
    logical_cpus_visible: Option<usize>,
    histogram_significant_digits: u8,
    resource_sampling_ms: u64,
    storage_comparison: bool,
    workload_definition: &'static str,
}

struct RunDirectory(PathBuf);
impl Drop for RunDirectory {
    fn drop(&mut self) {
        // Only the unique subdirectory successfully created by this run.
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!(
                "could not remove benchmark data {}: {error}",
                self.0.display()
            );
        }
    }
}

fn command(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn main() {
    if let Err(error) = execute() {
        eprintln!("benchmark failed: {error}");
        std::process::exit(1);
    }
}

fn execute() -> Result<(), String> {
    let c = Config::parse()?;
    let keys = config::keys(c.keys);
    let payload = vec![b'x'; c.payload];
    let ticks = resources::ticks_per_second()?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let revision = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let dirty = Command::new("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(true);
    std::fs::create_dir_all(&c.directory).map_err(|e| e.to_string())?;
    let valkey_version = if c.engine == Engine::Valkey {
        c.valkey_server
            .as_ref()
            .and_then(|p| Command::new(p).arg("--version").output().ok())
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    } else {
        None
    };
    for repetition in 0..c.repetitions {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let path = c.directory.join(format!(
            "run-{}-{}-{repetition}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        let dir = RunDirectory(path);
        let measurement = match c.engine {
            Engine::Generator => runner::run(&Generator, &c, &keys, &payload, repetition, ticks)?,
            Engine::Nazo => runner::run(
                &Nazo::new(&c, &dir.0, &keys, &payload)?,
                &c,
                &keys,
                &payload,
                repetition,
                ticks,
            )?,
            Engine::NazoInline => runner::run(
                &NativeInline::new(&c, &keys, &payload)?,
                &c,
                &keys,
                &payload,
                repetition,
                ticks,
            )?,
            Engine::Kevy => runner::run(
                &KevyBackend::new(&c, &dir.0, &keys, &payload)?,
                &c,
                &keys,
                &payload,
                repetition,
                ticks,
            )?,
            Engine::Valkey => runner::run(
                &Valkey::new(&c, &dir.0, &keys, &payload)?,
                &c,
                &keys,
                &payload,
                repetition,
                ticks,
            )?,
        };
        let failed = measurement.errors > 0 || !measurement.invariant_ok;
        let report = Report {
            schema: 1,
            harness_version: 3,
            unix_seconds: timestamp.as_secs(),
            repetition,
            config: &c,
            measurement,
            rustc: env!("BENCH_RUSTC_VERSION"),
            source_revision: revision.clone(),
            source_dirty: dirty,
            kevy_version: "7.0.0",
            valkey_version: valkey_version.clone(),
            kernel: command("uname", &["-sr"]),
            logical_cpus_visible: std::thread::available_parallelism().ok().map(usize::from),
            histogram_significant_digits: 3,
            resource_sampling_ms: 100,
            storage_comparison: c.engine != Engine::Generator,
            workload_definition: if c.engine == Engine::NazoInline {
                match c.workload {
                    config::Workload::Read => {
                        "borrowed hit reads of native fixed-size [u8;64] values; no separate value heap allocation; ordinary randomized hashing"
                    }
                    config::Workload::Mixed50 => {
                        "independently random 50% borrowed native [u8;64] reads / 50% owned 64-byte array overwrite; no separate value heap allocation; ordinary randomized hashing"
                    }
                    config::Workload::Write => {
                        "overwrite native fixed-size [u8;64] values with an owned 64-byte array copy; no separate value heap allocation; ordinary randomized hashing"
                    }
                    _ => unreachable!("nazo-inline profile was validated before execution"),
                }
            } else {
                match c.workload {
                    config::Workload::Read => {
                        "borrowed hit reads; checksum consumes length and first/last payload byte"
                    }
                    config::Workload::TtlRead => {
                        "borrowed live TTL hit reads; 1-hour expiry margin avoids unintended misses"
                    }
                    config::Workload::Mixed50 => {
                        "independently random 50% borrowed reads / 50% owned payload overwrite"
                    }
                    config::Workload::Write => {
                        "overwrite existing keys; both embedded engines own a payload copy"
                    }
                    config::Workload::Churn => {
                        "one logical operation = GETDEL then TTL SET; the pair is not a transaction"
                    }
                    config::Workload::Nx => {
                        "one logical operation = nonexpiring NX claim; only winner releases with GETDEL; rejects are successful decisions"
                    }
                    config::Workload::Incr => {
                        "atomic signed integer increment; native i64 in nazo, numeric string commands in references"
                    }
                    config::Workload::Txn => {
                        "isolated two-key +1/-1 on valid existing integers; Kevy atomic at one shard, atomic_all_shards otherwise; successful-path memory semantics only"
                    }
                }
            },
        };
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
        if failed {
            return Err(
                "operation error or final invariant violation; inspect the emitted row".into(),
            );
        }
    }
    Ok(())
}
