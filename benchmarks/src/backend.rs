use crate::config::{Config, Mode, Workload};
use crate::kevy_reference::Kevy;
use crate::resp::{Client, Reply};
use nazo_state::{Change, DurableStore, Store};
use std::fs::File;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Key = [u8; 16];
pub type BenchResult<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub struct Job<'a> {
    pub key: &'a Key,
    pub next: &'a Key,
    pub payload: &'a [u8],
    pub write: bool,
    pub workload: Workload,
    pub ttl: Duration,
}

#[derive(Default)]
pub struct Outcome {
    pub checksum: u64,
    pub claimed: bool,
    pub rejected: bool,
}

pub trait Worker: Send {
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome>;
    fn batch(&mut self, _keys: &[Key], _value: &[u8], _write: bool) -> BenchResult<Outcome> {
        Err("batch not supported for this backend".into())
    }
}

pub trait Backend: Sync {
    type Worker: Worker;
    fn worker(&self) -> BenchResult<Self::Worker>;
    fn maintain(&self) -> BenchResult<()>;
    fn server_pid(&self) -> Option<u32> {
        None
    }
    fn integer_sum(&self, keys: &[Key]) -> BenchResult<i128>;
}

#[inline]
fn inspect(value: &[u8]) -> u64 {
    value.len() as u64 + u64::from(value[0]) + u64::from(value[value.len() - 1])
}

trait Bytes {
    fn read(&self, key: &Key) -> BenchResult<Option<u64>>;
    fn set(&self, key: Key, value: Vec<u8>, deadline: Option<Instant>) -> BenchResult<()>;
    fn claim(&self, key: Key, value: Vec<u8>) -> BenchResult<bool>;
    fn take(&self, key: &Key) -> BenchResult<Option<Vec<u8>>>;
}

impl Bytes for Store<Key, Vec<u8>> {
    #[inline]
    fn read(&self, key: &Key) -> BenchResult<Option<u64>> {
        Ok(Store::read(self, key, |v| v.map(|b| inspect(b))))
    }
    #[inline]
    fn set(&self, key: Key, value: Vec<u8>, deadline: Option<Instant>) -> BenchResult<()> {
        match deadline {
            Some(d) => {
                self.insert_until(key, value, d);
            }
            None => {
                self.insert(key, value);
            }
        }
        Ok(())
    }
    #[inline]
    fn claim(&self, key: Key, value: Vec<u8>) -> BenchResult<bool> {
        Ok(self.insert_if_absent(key, value, None))
    }
    #[inline]
    fn take(&self, key: &Key) -> BenchResult<Option<Vec<u8>>> {
        Ok(self.remove(key))
    }
}

impl Bytes for DurableStore<Key, Vec<u8>> {
    #[inline]
    fn read(&self, key: &Key) -> BenchResult<Option<u64>> {
        DurableStore::read(self, key, |v| v.map(|b| inspect(b))).map_err(err)
    }
    #[inline]
    fn set(&self, key: Key, value: Vec<u8>, deadline: Option<Instant>) -> BenchResult<()> {
        match deadline {
            Some(d) => {
                self.insert_until(key, value, d).map_err(err)?;
            }
            None => {
                self.insert(key, value).map_err(err)?;
            }
        }
        Ok(())
    }
    #[inline]
    fn claim(&self, key: Key, value: Vec<u8>) -> BenchResult<bool> {
        self.insert_if_absent(key, value, None).map_err(err)
    }
    #[inline]
    fn take(&self, key: &Key) -> BenchResult<Option<Vec<u8>>> {
        self.remove(*key).map_err(err)
    }
}

#[inline]
fn byte_job(store: &impl Bytes, job: Job<'_>) -> BenchResult<Outcome> {
    let mut out = Outcome::default();
    match job.workload {
        Workload::Read | Workload::TtlRead => {
            out.checksum = store.read(job.key)?.ok_or("unexpected read miss")?
        }
        Workload::Mixed50 if !job.write => {
            out.checksum = store.read(job.key)?.ok_or("unexpected read miss")?
        }
        Workload::Write | Workload::Mixed50 => store.set(*job.key, job.payload.to_vec(), None)?,
        Workload::Churn => {
            out.checksum = store.take(job.key)?.as_deref().map_or(0, inspect);
            store.set(
                *job.key,
                job.payload.to_vec(),
                Some(Instant::now() + job.ttl),
            )?;
        }
        Workload::Nx => {
            out.claimed = store.claim(*job.key, job.payload.to_vec())?;
            out.rejected = !out.claimed;
            if out.claimed {
                out.checksum = inspect(&store.take(job.key)?.ok_or("lost nonexpiring claim")?);
            }
        }
        _ => return Err("integer workload used with byte store".into()),
    }
    Ok(out)
}

pub enum NazoStore {
    Bytes(Store<Key, Vec<u8>>),
    Numbers(Store<Key, i64>),
    DurableBytes(DurableStore<Key, Vec<u8>>),
    DurableNumbers(DurableStore<Key, i64>),
}

pub struct Nazo {
    store: Arc<NazoStore>,
    shards: usize,
}
pub struct NazoWorker(Arc<NazoStore>);

impl Nazo {
    pub fn new(c: &Config, dir: &Path, keys: &[Key], payload: &[u8]) -> BenchResult<Self> {
        let store = match (c.mode, c.workload.integers()) {
            (Mode::Memory, false) => NazoStore::Bytes(Store::with_shards(c.keys, c.shards)),
            (Mode::Memory, true) => NazoStore::Numbers(Store::with_shards(c.keys, c.shards)),
            (Mode::Durable, false) => {
                NazoStore::DurableBytes(DurableStore::open_with_shards(dir, c.shards).map_err(err)?)
            }
            (Mode::Durable, true) => NazoStore::DurableNumbers(
                DurableStore::open_with_shards(dir, c.shards).map_err(err)?,
            ),
        };
        if c.workload != Workload::Nx {
            for key in keys {
                let deadline = c.workload.ttl().then(|| Instant::now() + c.live_ttl());
                match &store {
                    NazoStore::Bytes(s) => Bytes::set(s, *key, payload.to_vec(), deadline)?,
                    NazoStore::Numbers(s) => {
                        s.insert(*key, 0);
                    }
                    NazoStore::DurableBytes(s) => Bytes::set(s, *key, payload.to_vec(), deadline)?,
                    NazoStore::DurableNumbers(s) => {
                        s.insert(*key, 0).map_err(err)?;
                    }
                }
            }
        }
        Ok(Self {
            store: Arc::new(store),
            shards: c.shards,
        })
    }
}

impl Worker for NazoWorker {
    #[inline]
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        let mut out = Outcome::default();
        match self.0.as_ref() {
            NazoStore::Bytes(s) => return byte_job(s, job),
            NazoStore::DurableBytes(s) => return byte_job(s, job),
            NazoStore::Numbers(s) => match job.workload {
                Workload::Incr => {
                    out.checksum = s.update(*job.key, |v| {
                        let next = v
                            .map_or(0, |e| *e.value)
                            .checked_add(1)
                            .expect("benchmark counter overflow");
                        (Change::set(next), next as u64)
                    })
                }
                Workload::Txn => {
                    out.checksum = s
                        .transaction([*job.key, *job.next], |v| {
                            let a = v[0].map_or(0, |e| *e.value) + 1;
                            let b = v[1].map_or(0, |e| *e.value) - 1;
                            ([Change::set(a), Change::set(b)], a as u64)
                        })
                        .map_err(err)?
                }
                _ => return Err("byte workload used with integer store".into()),
            },
            NazoStore::DurableNumbers(s) => {
                if job.workload != Workload::Incr {
                    return Err("durable transaction comparison disabled".into());
                }
                out.checksum = s
                    .update(*job.key, |v| {
                        let next = v
                            .map_or(0, |e| *e.value)
                            .checked_add(1)
                            .expect("benchmark counter overflow");
                        (Change::set(next), next as u64)
                    })
                    .map_err(err)?;
            }
        }
        Ok(out)
    }
}

impl Backend for Nazo {
    type Worker = NazoWorker;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(NazoWorker(self.store.clone()))
    }
    fn maintain(&self) -> BenchResult<()> {
        match self.store.as_ref() {
            NazoStore::Bytes(s) => {
                s.sweep(self.shards);
            }
            NazoStore::Numbers(s) => {
                s.sweep(self.shards);
            }
            NazoStore::DurableBytes(s) => {
                s.sweep(self.shards).map_err(err)?;
            }
            NazoStore::DurableNumbers(s) => {
                s.sweep(self.shards).map_err(err)?;
            }
        }
        Ok(())
    }
    fn integer_sum(&self, keys: &[Key]) -> BenchResult<i128> {
        let mut total = 0;
        for key in keys {
            total += match self.store.as_ref() {
                NazoStore::Numbers(s) => s.read(key, |v| v.copied().unwrap_or(0)) as i128,
                NazoStore::DurableNumbers(s) => {
                    s.read(key, |v| v.copied().unwrap_or(0)).map_err(err)? as i128
                }
                _ => return Ok(0),
            };
        }
        Ok(total)
    }
}

/// Native fixed-size values in the same ordinary Store, with default RandomState.
/// The profile is restricted by Config; it does not replace the Vec backend.
pub struct NativeInline(Arc<Store<Key, [u8; 64]>>);
pub struct NativeInlineWorker(Arc<Store<Key, [u8; 64]>>);

impl NativeInline {
    pub fn new(c: &Config, keys: &[Key], payload: &[u8]) -> BenchResult<Self> {
        let value: [u8; 64] = payload
            .try_into()
            .map_err(|_| "nazo-inline requires a 64-byte payload")?;
        let store = Store::with_shards(c.keys, c.shards);
        for key in keys {
            store.insert(*key, value);
        }
        Ok(Self(Arc::new(store)))
    }
}

impl Worker for NativeInlineWorker {
    #[inline]
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        let mut out = Outcome::default();
        match job.workload {
            Workload::Read => {
                out.checksum = self
                    .0
                    .read(job.key, |value| value.map(|v| inspect(v)))
                    .ok_or("unexpected read miss")?;
            }
            Workload::Mixed50 if !job.write => {
                out.checksum = self
                    .0
                    .read(job.key, |value| value.map(|v| inspect(v)))
                    .ok_or("unexpected read miss")?;
            }
            Workload::Write | Workload::Mixed50 => {
                let value: [u8; 64] = job
                    .payload
                    .try_into()
                    .map_err(|_| "nazo-inline requires a 64-byte payload")?;
                self.0.insert(*job.key, value);
            }
            _ => return Err("nazo-inline profile supports read/mixed50/write only".into()),
        }
        Ok(out)
    }
}

impl Backend for NativeInline {
    type Worker = NativeInlineWorker;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(NativeInlineWorker(self.0.clone()))
    }
    fn maintain(&self) -> BenchResult<()> {
        Ok(())
    }
    fn integer_sum(&self, _: &[Key]) -> BenchResult<i128> {
        Err("integer workloads are outside the nazo-inline profile".into())
    }
}

pub struct KevyBackend(Arc<Kevy>);
pub struct KevyWorker(Arc<Kevy>);

impl KevyBackend {
    pub fn new(c: &Config, dir: &Path, keys: &[Key], payload: &[u8]) -> BenchResult<Self> {
        let store = match c.mode {
            Mode::Memory => Kevy::memory(c.shards),
            Mode::Durable => Kevy::durable(dir, c.shards),
        }
        .map_err(err)?;
        if c.workload != Workload::Nx {
            for key in keys {
                if c.workload.integers() {
                    store.set(key, b"0").map_err(err)?;
                } else if c.workload.ttl() {
                    store.set_ttl(key, payload, c.live_ttl()).map_err(err)?;
                } else {
                    store.set(key, payload).map_err(err)?;
                }
            }
        }
        Ok(Self(Arc::new(store)))
    }
}

impl Worker for KevyWorker {
    #[inline]
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        let mut out = Outcome::default();
        match job.workload {
            Workload::Read | Workload::TtlRead => {
                out.checksum = self
                    .0
                    .with_value(job.key, |v| v.map(inspect))
                    .map_err(err)?
                    .ok_or("unexpected read miss")?
            }
            Workload::Mixed50 if !job.write => {
                out.checksum = self
                    .0
                    .with_value(job.key, |v| v.map(inspect))
                    .map_err(err)?
                    .ok_or("unexpected read miss")?
            }
            Workload::Write | Workload::Mixed50 => self.0.set(job.key, job.payload).map_err(err)?,
            Workload::Churn => {
                out.checksum = self
                    .0
                    .take(job.key)
                    .map_err(err)?
                    .as_deref()
                    .map_or(0, inspect);
                self.0.set_ttl(job.key, job.payload, job.ttl).map_err(err)?;
            }
            Workload::Nx => {
                out.claimed = self.0.insert_if_absent(job.key, job.payload).map_err(err)?;
                out.rejected = !out.claimed;
                if out.claimed {
                    out.checksum = inspect(
                        &self
                            .0
                            .take(job.key)
                            .map_err(err)?
                            .ok_or("lost nonexpiring claim")?,
                    );
                }
            }
            Workload::Incr => out.checksum = self.0.increment(job.key, 1).map_err(err)? as u64,
            Workload::Txn => {
                out.checksum = self.0.increment_pair(job.key, job.next).map_err(err)? as u64
            }
        }
        Ok(out)
    }
}

impl Backend for KevyBackend {
    type Worker = KevyWorker;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(KevyWorker(self.0.clone()))
    }
    fn maintain(&self) -> BenchResult<()> {
        self.0.maintain();
        Ok(())
    }
    fn integer_sum(&self, keys: &[Key]) -> BenchResult<i128> {
        let mut total = 0;
        for key in keys {
            let n = self
                .0
                .with_value(key, |v| {
                    v.and_then(|b| std::str::from_utf8(b).ok())
                        .and_then(|s| s.parse::<i64>().ok())
                })
                .map_err(err)?;
            total += i128::from(n.ok_or("missing or invalid counter")?);
        }
        Ok(total)
    }
}

const PAIR_SCRIPT: &[u8] =
    b"local a=redis.call('INCRBY',KEYS[1],1);redis.call('INCRBY',KEYS[2],-1);return a";

pub struct Valkey {
    child: Child,
    address: String,
    script: Vec<u8>,
}
pub struct ValkeyWorker {
    client: Client,
    script: Vec<u8>,
    ttl_arg: Vec<u8>,
}

impl Valkey {
    pub fn new(c: &Config, dir: &Path, keys: &[Key], payload: &[u8]) -> BenchResult<Self> {
        std::fs::create_dir_all(dir).map_err(err)?;
        let path = c
            .valkey_server
            .as_ref()
            .ok_or("set VALKEY_SERVER or --valkey-server to the built executable")?;
        let socket = TcpListener::bind("127.0.0.1:0").map_err(err)?;
        let port = socket.local_addr().map_err(err)?.port();
        drop(socket);
        let log = File::create(dir.join("valkey.log")).map_err(err)?;
        let mut command = Command::new(path);
        command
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
                &c.io_threads.to_string(),
                "--hz",
                &(1000 / c.maintenance_ms.max(10)).clamp(1, 500).to_string(),
                "--dir",
            ])
            .arg(dir)
            .args([
                "--appendonly",
                if c.mode == Mode::Durable { "yes" } else { "no" },
                "--appendfsync",
                "always",
                "--no-appendfsync-on-rewrite",
                "no",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().map_err(err)?))
            .stderr(Stdio::from(log));
        let child = command.spawn().map_err(err)?;
        let address = format!("127.0.0.1:{port}");
        let mut source = Self {
            child,
            address,
            script: Vec::new(),
        };
        let timeout = Instant::now() + Duration::from_secs(15);
        let mut client = loop {
            match Client::connect(&source.address) {
                Ok(mut client) => {
                    expect_ok(client.execute(&[b"PING"]).map_err(err)?, b"PONG")?;
                    break client;
                }
                Err(e) => {
                    if source.child.try_wait().map_err(err)?.is_some() || Instant::now() >= timeout
                    {
                        return Err(format!(
                            "Valkey startup failed: {e}; {}",
                            std::fs::read_to_string(dir.join("valkey.log")).unwrap_or_default()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        source.script = match client
            .execute(&[b"SCRIPT", b"LOAD", PAIR_SCRIPT])
            .map_err(err)?
        {
            Reply::Bulk(s) => s.to_vec(),
            _ => return Err("invalid SCRIPT LOAD reply".into()),
        };
        if c.workload != Workload::Nx {
            let ttl_arg = c.live_ttl().as_millis().to_string();
            let value = if c.workload.integers() { b"0" } else { payload };
            for chunk in keys.chunks(256) {
                client
                    .send_set_pipeline(chunk, value, c.workload.ttl().then_some(ttl_arg.as_bytes()))
                    .map_err(err)?;
                for _ in chunk {
                    expect_ok(client.read_reply().map_err(err)?, b"OK")?;
                }
            }
        }
        Ok(source)
    }
}

impl Drop for Valkey {
    fn drop(&mut self) {
        // This process and its unique data directory belong to this run.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn expect_ok(reply: Reply<'_>, expected: &[u8]) -> BenchResult<()> {
    if reply == Reply::Simple(expected) {
        Ok(())
    } else {
        Err(format!("unexpected reply: {reply:?}"))
    }
}
fn bulk_checksum(reply: Reply<'_>, required: bool) -> BenchResult<u64> {
    match reply {
        Reply::Bulk(v) => Ok(inspect(v)),
        Reply::Nil if !required => Ok(0),
        _ => Err(format!("unexpected bulk reply: {reply:?}")),
    }
}
fn integer(reply: Reply<'_>) -> BenchResult<i64> {
    match reply {
        Reply::Integer(v) => Ok(v),
        _ => Err(format!("unexpected integer reply: {reply:?}")),
    }
}

impl Worker for ValkeyWorker {
    #[inline]
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        let mut out = Outcome::default();
        match job.workload {
            Workload::Read | Workload::TtlRead => {
                out.checksum =
                    bulk_checksum(self.client.execute(&[b"GET", job.key]).map_err(err)?, true)?
            }
            Workload::Mixed50 if !job.write => {
                out.checksum =
                    bulk_checksum(self.client.execute(&[b"GET", job.key]).map_err(err)?, true)?
            }
            Workload::Write | Workload::Mixed50 => expect_ok(
                self.client
                    .execute(&[b"SET", job.key, job.payload])
                    .map_err(err)?,
                b"OK",
            )?,
            Workload::Churn => {
                out.checksum = bulk_checksum(
                    self.client.execute(&[b"GETDEL", job.key]).map_err(err)?,
                    false,
                )?;
                self.ttl_arg.clear();
                use std::io::Write;
                write!(self.ttl_arg, "{}", job.ttl.as_millis()).map_err(err)?;
                expect_ok(
                    self.client
                        .execute(&[b"SET", job.key, job.payload, b"PX", &self.ttl_arg])
                        .map_err(err)?,
                    b"OK",
                )?;
            }
            Workload::Nx => {
                out.claimed = match self
                    .client
                    .execute(&[b"SET", job.key, job.payload, b"NX"])
                    .map_err(err)?
                {
                    Reply::Simple(b"OK") => true,
                    Reply::Nil => false,
                    reply => return Err(format!("unexpected NX reply: {reply:?}")),
                };
                out.rejected = !out.claimed;
                if out.claimed {
                    out.checksum = bulk_checksum(
                        self.client.execute(&[b"GETDEL", job.key]).map_err(err)?,
                        true,
                    )?;
                }
            }
            Workload::Incr => {
                out.checksum = integer(
                    self.client
                        .execute(&[b"INCRBY", job.key, b"1"])
                        .map_err(err)?,
                )? as u64
            }
            Workload::Txn => {
                out.checksum = integer(
                    self.client
                        .execute(&[b"EVALSHA", &self.script, b"2", job.key, job.next])
                        .map_err(err)?,
                )? as u64
            }
        }
        Ok(out)
    }

    fn batch(&mut self, keys: &[Key], value: &[u8], write: bool) -> BenchResult<Outcome> {
        self.client
            .send_kv_pipeline(keys, write.then_some(value))
            .map_err(err)?;
        let mut out = Outcome::default();
        for _ in keys {
            let reply = self.client.read_reply().map_err(err)?;
            if write {
                expect_ok(reply, b"OK")?;
            } else {
                out.checksum = out.checksum.wrapping_add(bulk_checksum(reply, true)?);
            }
        }
        Ok(out)
    }
}

impl Backend for Valkey {
    type Worker = ValkeyWorker;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(ValkeyWorker {
            client: Client::connect(&self.address).map_err(err)?,
            script: self.script.clone(),
            ttl_arg: Vec::with_capacity(24),
        })
    }
    fn maintain(&self) -> BenchResult<()> {
        Ok(())
    } // Valkey owns active expiry.
    fn server_pid(&self) -> Option<u32> {
        Some(self.child.id())
    }
    fn integer_sum(&self, _keys: &[Key]) -> BenchResult<i128> {
        let mut client = Client::connect(&self.address).map_err(err)?;
        let script = b"local s=0;for _,k in ipairs(redis.call('KEYS','*')) do s=s+tonumber(redis.call('GET',k));end;return s";
        Ok(i128::from(integer(
            client.execute(&[b"EVAL", script, b"0"]).map_err(err)?,
        )?))
    }
}

/// No-storage control for measuring generator, scheduling and sampling cost.
/// Its results must never appear in a state-engine ranking.
// The retained-engine soak binary shares this module but excludes no-state runs.
#[allow(dead_code)]
pub struct Generator;
impl Backend for Generator {
    type Worker = Generator;
    fn worker(&self) -> BenchResult<Self::Worker> {
        Ok(Generator)
    }
    fn maintain(&self) -> BenchResult<()> {
        Ok(())
    }
    fn integer_sum(&self, _: &[Key]) -> BenchResult<i128> {
        Ok(0)
    }
}
impl Worker for Generator {
    fn apply(&mut self, job: Job<'_>) -> BenchResult<Outcome> {
        std::hint::black_box(job.key);
        std::hint::black_box(job.next);
        std::hint::black_box(job.write);
        Ok(Outcome {
            checksum: inspect(std::hint::black_box(job.payload)),
            ..Outcome::default()
        })
    }
}
