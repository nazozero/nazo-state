//! A separate process for each open/checkpoint observation. No hot-path rates.
use nazo_state::DurableStore;
use serde_json::{Value, json};
use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
type Key = [u8; 16];
type Store = DurableStore<Key, Vec<u8>>;

struct Config {
    phase: String,
    engine: String,
    image: String,
    directory: PathBuf,
    acknowledged: usize,
    keys: usize,
    callers: usize,
    payload: usize,
    shards: usize,
    seed: u64,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

impl Config {
    fn parse() -> Result<Self> {
        let mut c = Self {
            phase: "open".into(), engine: "serial".into(), image: "wal".into(),
            directory: PathBuf::new(), acknowledged: 4096, keys: 1024,
            callers: 4, payload: 64, shards: 256, seed: 49,
        };
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            let v = args.next().ok_or_else(|| invalid(&format!("missing {name} value")))?;
            match name.as_str() {
                "--phase" => c.phase = v,
                "--engine" => c.engine = v,
                "--image" => c.image = v,
                "--directory" => c.directory = v.into(),
                "--acknowledged" => c.acknowledged = v.parse()?,
                "--keys" => c.keys = v.parse()?,
                "--callers" => c.callers = v.parse()?,
                "--payload" => c.payload = v.parse()?,
                "--shards" => c.shards = v.parse()?,
                "--seed" => c.seed = v.parse()?,
                _ => return Err(invalid(&format!("unknown argument {name}")).into()),
            }
        }
        if !["prepare", "open", "checkpoint"].contains(&c.phase.as_str())
            || !["serial", "parallel"].contains(&c.engine.as_str())
            || !["wal", "snapshot"].contains(&c.image.as_str())
            || c.callers == 0 || c.keys == 0 || c.acknowledged < c.keys
            || c.keys % c.callers != 0 || c.acknowledged % c.callers != 0
            || ![64, 4096].contains(&c.payload)
            || !c.shards.is_power_of_two() || c.shards > 65536
            || !c.directory.is_absolute()
        {
            return Err(invalid("invalid cold-path configuration").into());
        }
        if c.engine == "parallel" && !cfg!(feature = "parallel") {
            return Err(invalid("parallel mode needs the harness parallel feature").into());
        }
        if c.phase == "prepare" {
            if c.directory.exists() {
                return Err(invalid("prepare requires a new directory").into());
            }
        } else if !c.directory.join("state.wal").is_file() {
            return Err(invalid("measurement requires the prepared directory").into());
        }
        Ok(c)
    }

    fn description(&self) -> Value {
        json!({"engine":self.engine,"image":self.image,"acknowledged":self.acknowledged,
               "keys":self.keys,"callers":self.callers,"payload":self.payload,
               "shards":self.shards,"seed":self.seed,"directory":self.directory})
    }
}

fn open(c: &Config) -> Result<Store> {
    if c.engine == "parallel" {
        #[cfg(feature = "parallel")]
        return Ok(Store::open_parallel_with_shards(&c.directory, c.shards)?);
        #[cfg(not(feature = "parallel"))]
        return Err(invalid("parallel support was not compiled").into());
    }
    Ok(Store::open_with_shards(&c.directory, c.shards)?)
}

fn key(index: usize, seed: u64) -> Key {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&(index as u64).to_le_bytes());
    k[8..].copy_from_slice(&seed.to_le_bytes());
    k
}

fn value(index: usize, version: usize, bytes: usize, seed: u64) -> Vec<u8> {
    let mut out = vec![0; bytes];
    let mut state = seed ^ (index as u64).wrapping_mul(0xD6E8FEB86659FD93) ^ version as u64;
    for part in out.chunks_mut(8) {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = state;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        let encoded = (x ^ (x >> 31)).to_le_bytes();
        part.copy_from_slice(&encoded[..part.len()]);
    }
    out[..8].copy_from_slice(&(index as u64).to_le_bytes());
    out[8..16].copy_from_slice(&(version as u64).to_le_bytes());
    out
}

fn verify(c: &Config, store: &Store) -> Result<String> {
    let each = c.acknowledged / c.callers;
    let keys_each = c.keys / c.callers;
    let mut digest = 0xcbf29ce484222325u64;
    for index in 0..c.keys {
        let offset = index / c.callers;
        let version = (each - 1 - offset) / keys_each + 1;
        let expected = value(index, version, c.payload, c.seed);
        let valid = store.read(&key(index, c.seed), |actual| {
            actual.is_some_and(|actual| {
                if actual != &expected { return false; }
                for byte in actual {
                    digest = (digest ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
                }
                true
            })
        })?;
        if !valid {
            return Err(invalid(&format!("full-value oracle failed for key {index}")).into());
        }
    }
    if store.resident_len()? != c.keys {
        return Err(invalid("unexpected live key count").into());
    }
    Ok(format!("{digest:016x}"))
}

fn emit(event: Value) -> Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, &event)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn gate(expected: &str) -> Result<()> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    if line.trim() != expected {
        return Err(invalid(&format!("expected controller token {expected}")).into());
    }
    Ok(())
}

fn prepare(c: &Config) -> Result<()> {
    let store = Arc::new(open(c)?);
    let barrier = Arc::new(Barrier::new(c.callers));
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for caller in 0..c.callers {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            workers.push(scope.spawn(move || -> Result<()> {
                let keys_each = c.keys / c.callers;
                barrier.wait();
                for n in 0..c.acknowledged / c.callers {
                    let index = caller + c.callers * (n % keys_each);
                    let version = n / keys_each + 1;
                    store.insert(key(index, c.seed), value(index, version, c.payload, c.seed))?;
                }
                Ok(())
            }));
        }
        for worker in workers {
            worker.join().map_err(|_| invalid("preparation writer panicked"))??;
        }
        Ok(())
    })?;
    let digest = verify(c, &store)?;
    if c.image == "snapshot" {
        store.checkpoint()?;
    }
    emit(json!({"event":"prepared","configuration":c.description(),
                "successful_acks":c.acknowledged,"oracle_fnv1a64":digest,
                "unacknowledged_operations":0,"preparation_is_timed":false}))
}

fn run() -> Result<()> {
    let c = Config::parse()?;
    if c.phase == "prepare" { return prepare(&c); }
    // Checkpoint's prerequisite open is outside the checkpoint interval.
    let ready_store = if c.phase == "checkpoint" { Some(open(&c)?) } else { None };
    emit(json!({"event":"ready","phase":c.phase,"pid":std::process::id(),
                "configuration":c.description()}))?;
    gate("GO")?;
    let start = Instant::now();
    let store = match ready_store {
        Some(store) => { store.checkpoint()?; store }
        None => open(&c)?,
    };
    let wall_ns = start.elapsed().as_nanos() as u64;
    std::hint::black_box(&store);
    emit(json!({"event":"done","phase":c.phase,"wall_ns":wall_ns}))?;
    // Keep the store resident while the controller takes its last sample. The
    // full-value oracle allocates only AFTER the measured memory interval ends.
    gate("VERIFY")?;
    let digest = verify(&c, &store)?;
    emit(json!({"event":"verified","oracle_fnv1a64":digest,
                "successful_acks":c.acknowledged,"live_keys":c.keys}))?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("cold-path probe failed: {error}");
        std::process::exit(1);
    }
}
