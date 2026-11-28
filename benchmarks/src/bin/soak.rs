//! Windowed observation of ONE continuously retained engine and dataset.
//! --repetitions is the number of windows; --seconds is each window's duration.
#[path = "../backend.rs"]
#[allow(dead_code)]
mod backend;
#[path = "../config.rs"]
mod config;
#[path = "../kevy_reference.rs"]
#[allow(dead_code)]
mod kevy_reference;
#[path = "../resources.rs"]
mod resources;
#[path = "../resp.rs"]
mod resp;
#[path = "../runner.rs"]
mod runner;

use backend::{Backend, KevyBackend, NativeInline, Nazo, Valkey};
use config::{Config, Engine};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn observe<B: Backend>(
    backend: B,
    mut config: Config,
    keys: &[backend::Key],
    payload: &[u8],
) -> Result<(), String> {
    let ticks = resources::ticks_per_second()?;
    let windows = config.repetitions;
    let initial = std::time::Instant::now();
    for window in 0..windows {
        let result = runner::run(&backend, &config, keys, payload, window, ticks)?;
        let failed = result.errors != 0 || !result.invariant_ok;
        println!(
            "{}",
            serde_json::json!({
                "harness_version": 3,
                "kind": "retained_engine_window", "window": window,
                "observed_seconds": initial.elapsed().as_secs_f64(),
                "config": config, "measurement": result,
                "note": "same engine and dataset; workers/histograms and maintenance thread restart between windows"
            })
        );
        if failed {
            return Err("soak window failed its invariants".into());
        }
        config.warmup = 0.0;
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let config = Config::parse()?;
    let mut initialization = config.clone();
    if config.workload == config::Workload::TtlRead {
        initialization.seconds *= config.repetitions as f64;
    }
    let keys = config::keys(config.keys);
    let payload = vec![b'x'; config.payload];
    std::fs::create_dir_all(&config.directory).map_err(|e| e.to_string())?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let path = config
        .directory
        .join(format!("soak-{}-{}", std::process::id(), time.as_nanos()));
    std::fs::create_dir(&path).map_err(|e| e.to_string())?;
    let directory = Directory(path);
    match config.engine {
        Engine::Nazo => observe(
            Nazo::new(&initialization, &directory.0, &keys, &payload)?,
            config,
            &keys,
            &payload,
        ),
        Engine::NazoInline => observe(
            NativeInline::new(&config, &keys, &payload)?,
            config,
            &keys,
            &payload,
        ),
        Engine::Kevy => observe(
            KevyBackend::new(&initialization, &directory.0, &keys, &payload)?,
            config,
            &keys,
            &payload,
        ),
        Engine::Valkey => observe(
            Valkey::new(&initialization, &directory.0, &keys, &payload)?,
            config,
            &keys,
            &payload,
        ),
        Engine::Generator => Err("generator does not retain state".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("soak failed: {error}");
        std::process::exit(1);
    }
}
