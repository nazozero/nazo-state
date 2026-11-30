//! Public DurableStore correctness probe. No elapsed time is a performance result.
use nazo_state::{Change, DurableStore};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::json;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

static EVENT_LOCK: Mutex<()> = Mutex::new(());
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn event(mut value: serde_json::Value) {
    let _guard = EVENT_LOCK.lock().unwrap();
    value["sequence"] = json!(SEQUENCE.fetch_add(1, Ordering::Relaxed));
    let mut clock = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Linux-only diagnostic helper; CLOCK_MONOTONIC is shared with the controller.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock) },
        0
    );
    value["monotonic_ns"] = json!(
        u64::try_from(clock.tv_sec).unwrap() * 1_000_000_000
            + u64::try_from(clock.tv_nsec).unwrap()
    );
    let mut out = io::stdout().lock();
    writeln!(out, "{value}").unwrap();
    out.flush().unwrap();
}

// Deliberately not Clone. Each mutation constructs a complete versioned payload.
struct Value {
    key: u64,
    version: u64,
    payload: Vec<u8>,
}

impl Value {
    fn new(key: u64, version: u64) -> Self {
        Self {
            key,
            version,
            payload: (0..64)
                .map(|i| (key as u8).wrapping_add(version as u8).wrapping_add(i))
                .collect(),
        }
    }

    fn valid(&self, key: u64) -> bool {
        self.key == key
            && self.payload.len() == 64
            && self.payload.iter().enumerate().all(|(i, b)| {
                *b == (key as u8)
                    .wrapping_add(self.version as u8)
                    .wrapping_add(i as u8)
            })
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let current = thread::current();
        if let Some(name) = current
            .name()
            .filter(|name| name.starts_with("checkpoint:"))
        {
            event(json!({"event":"snapshot_value", "thread":name,
                "key":self.key, "version":self.version}));
        }
        (self.key, self.version, &self.payload).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (key, version, payload) = Deserialize::deserialize(deserializer)?;
        Ok(Self {
            key,
            version,
            payload,
        })
    }
}

fn recovery(path: &Path) -> io::Result<()> {
    let store = DurableStore::<u64, Value>::open_with_shards(path, 16)?;
    let mut versions = Vec::new();
    for key in 0..3 {
        let value = store.read(&key, |value| value.map(|v| (v.version, v.valid(key))))?;
        let (version, valid) = value.ok_or_else(|| io::Error::other("missing recovered key"))?;
        if !valid {
            return Err(io::Error::other("invalid recovered full payload"));
        }
        versions.push(version);
    }
    event(json!({"event":"recovered", "versions":versions,
        "consistent_pair":versions[0] == versions[1], "payloads_valid":true}));
    Ok(())
}

fn session(path: &Path) -> io::Result<()> {
    let store = Arc::new(DurableStore::<u64, Value>::open_with_shards(path, 16)?);
    for key in 0..3 {
        store.insert(key, Value::new(key, 0))?;
    }
    store.transaction([0, 1], |_| {
        (
            [Change::set(Value::new(0, 1)), Change::set(Value::new(1, 1))],
            (),
        )
    })?;
    event(json!({"event":"setup_ack", "versions":[1, 1, 0]}));
    event(json!({"event":"ready"}));
    let mut workers = Vec::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let words: Vec<_> = line.split_whitespace().collect();
        match words.as_slice() {
            ["checkpoint", name] => {
                let name = (*name).to_owned();
                let store = store.clone();
                workers.push(
                    thread::Builder::new()
                        .name(format!("checkpoint:{name}"))
                        .spawn(move || {
                            event(json!({"event":"cp_started", "name":name}));
                            let result = store.checkpoint();
                            event(json!({"event":"cp_done", "name":name, "ok":result.is_ok(),
                        "error":result.err().map(|e| e.to_string())}));
                        })?,
                );
            }
            ["read", name, key] => {
                let name = (*name).to_owned();
                let key = key.parse::<u64>().map_err(io::Error::other)?;
                let store = store.clone();
                workers.push(thread::spawn(move || {
                    event(json!({"event":"read_started", "name":name, "key":key}));
                    match store.read(&key, |value| value.map(|v| (v.version, v.valid(key)))) {
                        Ok(Some((version, valid))) => {
                            event(json!({"event":"read_done", "name":name,
                            "ok":valid, "version":version, "payload_valid":valid}))
                        }
                        result => event(json!({"event":"read_done", "name":name, "ok":false,
                            "error":format!("{result:?}")})),
                    }
                }));
            }
            ["write", name, version] => {
                let name = (*name).to_owned();
                let version = version.parse::<u64>().map_err(io::Error::other)?;
                let store = store.clone();
                workers.push(thread::spawn(move || {
                    event(json!({"event":"write_started", "name":name, "version":version}));
                    let result = store.transaction([0, 1], |entries| {
                        let before = entries.map(|v| v.unwrap().value.version);
                        assert_eq!(before, [version - 1, version - 1]);
                        event(json!({"event":"write_staged", "name":name,
                            "before":before, "version":version}));
                        (
                            [
                                Change::set(Value::new(0, version)),
                                Change::set(Value::new(1, version)),
                            ],
                            (),
                        )
                    });
                    event(json!({"event":"write_done", "name":name, "version":version,
                        "ack":result.is_ok(), "error":result.err().map(|e| e.to_string())}));
                }));
            }
            ["stop"] => break,
            [] => (),
            _ => return Err(io::Error::other(format!("bad command {line:?}"))),
        }
    }
    for worker in workers {
        worker
            .join()
            .map_err(|_| io::Error::other("worker panicked"))?;
    }
    drop(store);
    event(json!({"event":"stopped"}));
    Ok(())
}

fn run() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [mode, path] if mode == "session" => session(Path::new(path)),
        [mode, path] if mode == "recover" => recovery(Path::new(path)),
        _ => Err(io::Error::other(
            "usage: nazo-u9-io-gate session|recover DIRECTORY",
        )),
    }
}

fn main() {
    if let Err(error) = run() {
        event(json!({"event":"fatal", "error":error.to_string()}));
        std::process::exit(1);
    }
}
