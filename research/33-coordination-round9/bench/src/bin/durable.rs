//! Sync-before-publication complete-path control; clean reopen is not a crash test.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::CString;
use std::hint::black_box;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const TOTAL: u64 = 1 << 50;
type Result<T> = io::Result<T>;
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

#[derive(Serialize, Deserialize)]
struct Native {
    owner: u64,
    version: u64,
    amount: u64,
    bytes: Vec<u8>,
}
impl Native {
    fn new(owner: u64, version: u64) -> Self {
        Self {
            owner,
            version,
            amount: if owner & 1 == 0 {
                version
            } else {
                TOTAL - version
            },
            bytes: vec![(owner as u8).wrapping_mul(31) ^ version as u8; 64],
        }
    }
    fn check(&self, key: u64, version: u64, full: bool) -> Result<u64> {
        let byte = (key as u8).wrapping_mul(31) ^ version as u8;
        let amount = if key & 1 == 0 {
            version
        } else {
            TOTAL - version
        };
        if self.owner != key
            || self.version != version
            || self.amount != amount
            || self.bytes.len() != 64
            || self.bytes.first() != Some(&byte)
            || self.bytes.last() != Some(&byte)
            || (full && !self.bytes.iter().all(|&value| value == byte))
        {
            return Err(invalid("native identity/version/payload oracle mismatch"));
        }
        Ok(amount)
    }
}

trait Engine: Sync + Sized {
    fn open(path: &Path, shards: usize) -> Result<Self>;
    fn seed(&self, key: u64) -> Result<()>;
    fn write_pair(&self, worker: usize, acknowledged: u64) -> Result<u64>;
    fn read_key(&self, key: u64, version: u64, full: bool) -> Result<u64>;
    fn len(&self) -> Result<usize>;
}
macro_rules! engine {
    ($krate:ident) => {
        impl Engine for $krate::DurableStore<u64, Native> {
            fn open(path: &Path, shards: usize) -> Result<Self> {
                Self::open_with_shards(path, shards)
            }
            fn seed(&self, key: u64) -> Result<()> {
                if self.insert(key, Native::new(key, 0))?.is_some() {
                    return Err(invalid("new journal unexpectedly had an existing key"));
                }
                Ok(())
            }
            fn write_pair(&self, worker: usize, acknowledged: u64) -> Result<u64> {
                let keys = [worker as u64 * 2, worker as u64 * 2 + 1];
                self.transaction(keys, |entries| {
                    let valid = entries.into_iter().zip(keys).try_for_each(|(entry, key)| {
                        entry
                            .ok_or_else(|| invalid("missing pair member"))?
                            .value
                            .check(key, acknowledged, false)
                            .map(|_| ())
                    });
                    match valid {
                        Ok(()) => (
                            keys.map(|key| $krate::Change::set(Native::new(key, acknowledged + 1))),
                            Ok(acknowledged + 1),
                        ),
                        Err(error) => ([$krate::Change::Keep, $krate::Change::Keep], Err(error)),
                    }
                })?
            }
            fn read_key(&self, key: u64, version: u64, full: bool) -> Result<u64> {
                self.read(&key, |value| {
                    value
                        .ok_or_else(|| invalid("missing recovered member"))?
                        .check(key, version, full)
                })?
            }
            fn len(&self) -> Result<usize> {
                self.resident_len()
            }
        }
    };
}
engine!(nazo_state);
engine!(nazo_state_f8);
engine!(nazo_state_reverse);

struct Config {
    engine: String,
    workers: usize,
    ops: usize,
    shards: usize,
    reads: usize,
    latency: bool,
    parent: PathBuf,
}
fn cpu(clock: libc::clockid_t) -> Option<u64> {
    let mut value = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // clock_gettime writes only the initialized timespec passed to it.
    (unsafe { libc::clock_gettime(clock, &mut value) } == 0)
        .then(|| value.tv_sec as u64 * 1_000_000_000 + value.tv_nsec as u64)
}
fn difference(before: Option<u64>, after: Option<u64>) -> Option<u64> {
    after
        .zip(before)
        .and_then(|(after, before)| after.checked_sub(before))
}
fn pin(id: usize) -> Result<()> {
    // cpu_set_t is initialized before setting the one requested CPU bit.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(id, &mut set);
    }
    if unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn filesystem(path: &Path) -> Result<i64> {
    let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| invalid(e.to_string()))?;
    let mut info: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(path.as_ptr(), &mut info) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let kind: i64 = info.f_type;
    if [0x0102_1994, 0x8584_58f6].contains(&kind) {
        return Err(invalid(
            "tmpfs/ramfs cannot be used for this disk durability control",
        ));
    }
    Ok(kind)
}
fn quantiles(samples: &mut [u64]) -> Value {
    if samples.is_empty() {
        return Value::Null;
    }
    samples.sort_unstable();
    let n = samples.len();
    let q = |a: usize, b: usize| samples[(n * a).div_ceil(b) - 1];
    let mut histogram = Vec::<(u64, u64)>::new();
    for &sample in samples.iter() {
        if let Some((_, count)) = histogram.last_mut().filter(|(value, _)| *value == sample) {
            *count += 1;
        } else {
            histogram.push((sample, 1));
        }
    }
    json!({"samples":n,"p95_ns":q(95,100),"p99_ns":q(99,100),
        "p999_ns":(n>=100_000).then(||q(999,1000)),"max_ns":samples[n-1],
        "exact_histogram_ns":histogram})
}
struct Worker {
    id: usize,
    begin: u128,
    end: u128,
    before: Option<u64>,
    after: Option<u64>,
    checksum: u64,
    read_samples: Vec<u64>,
    write_samples: Vec<u64>,
    writes: u64,
    reads: u64,
}
impl Worker {
    fn row(&self) -> Value {
        json!({"worker":self.id,"cpu":self.id+1,"reads":self.reads,"writes":self.writes,
            "start_offset_ns":self.begin,"end_offset_ns":self.end,"elapsed_ns":self.end-self.begin,
            "checksum":self.checksum,"thread_cpu_before_ns":self.before,"thread_cpu_after_ns":self.after,
            "thread_cpu_ns":difference(self.before,self.after)})
    }
}
fn verify<E: Engine>(store: &E, workers: &[Worker]) -> Result<()> {
    if store.len()? != workers.len() * 2 {
        return Err(invalid("resident count mismatch"));
    }
    for (id, worker) in workers.iter().enumerate() {
        let a = store.read_key(id as u64 * 2, worker.writes, true)?;
        let b = store.read_key(id as u64 * 2 + 1, worker.writes, true)?;
        if a.checked_add(b) != Some(TOTAL) {
            return Err(invalid("pair conservation failure"));
        }
    }
    Ok(())
}
fn run<E: Engine>(c: &Config, directory: &Path, filesystem_type: i64) -> Result<Value> {
    let setup = Instant::now();
    let store = E::open(directory, c.shards)?;
    for key in 0..c.workers as u64 * 2 {
        store.seed(key)?;
    }
    let setup_ns = setup.elapsed().as_nanos();
    let ready = Barrier::new(c.workers + 1);
    let start = Barrier::new(c.workers + 1);
    let epoch = Instant::now();
    let (mut workers, wall_ns, process_before, process_after) = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for id in 0..c.workers {
            let (store, ready, start) = (&store, &ready, &start);
            handles.push(scope.spawn(move || -> Result<Worker> {
                let affinity = pin(id + 1);
                let expected_writes = if c.reads == 50 {
                    c.ops.div_ceil(2)
                } else {
                    c.ops
                };
                let mut read_samples = Vec::with_capacity(if c.latency {
                    c.ops - expected_writes
                } else {
                    0
                });
                let mut write_samples =
                    Vec::with_capacity(if c.latency { expected_writes } else { 0 });
                ready.wait();
                start.wait();
                affinity?;
                let begin = epoch.elapsed().as_nanos();
                let before = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                let (mut writes, mut reads, mut checksum) = (0u64, 0u64, 0u64);
                for operation in 0..c.ops {
                    let is_read = c.reads == 50 && operation & 1 == 1;
                    let stamp = c.latency.then(Instant::now);
                    if is_read {
                        checksum = checksum.wrapping_add(black_box(store.read_key(
                            id as u64 * 2 + ((operation / 2) & 1) as u64,
                            writes,
                            false,
                        )?));
                        reads += 1;
                    } else {
                        writes = black_box(store.write_pair(id, writes)?);
                    }
                    if let Some(stamp) = stamp {
                        let elapsed = stamp.elapsed().as_nanos() as u64;
                        if is_read {
                            read_samples.push(elapsed);
                        } else {
                            write_samples.push(elapsed);
                        }
                    }
                }
                let after = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                let end = epoch.elapsed().as_nanos();
                if writes as usize != expected_writes || writes + reads != c.ops as u64 {
                    return Err(invalid("acknowledged operation count mismatch"));
                }
                Ok(Worker {
                    id,
                    begin,
                    end,
                    before,
                    after,
                    checksum,
                    read_samples,
                    write_samples,
                    writes,
                    reads,
                })
            }));
        }
        ready.wait();
        let before = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
        let begin = Instant::now();
        start.wait();
        let rows: Result<Vec<Worker>> = handles
            .into_iter()
            .map(|h| h.join().map_err(|_| invalid("worker panicked"))?)
            .collect();
        let elapsed = begin.elapsed().as_nanos();
        let after = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
        rows.map(|rows| (rows, elapsed, before, after))
    })?;
    let live_verify = Instant::now();
    verify(&store, &workers)?;
    let live_verify_ns = live_verify.elapsed().as_nanos();
    let wal_bytes = std::fs::metadata(directory.join("state.wal"))?.len();
    let close = Instant::now();
    drop(store);
    let close_ns = close.elapsed().as_nanos();
    let reopen = Instant::now();
    let recovered = E::open(directory, c.shards)?;
    let reopen_ns = reopen.elapsed().as_nanos();
    let check = Instant::now();
    verify(&recovered, &workers)?;
    let recovered_verify_ns = check.elapsed().as_nanos();
    let close = Instant::now();
    drop(recovered);
    let recovered_close_ns = close.elapsed().as_nanos();
    let teardown = Instant::now();
    std::fs::remove_dir_all(directory)?;
    let teardown_ns = teardown.elapsed().as_nanos();
    let (mut read_samples, mut write_samples) = (Vec::new(), Vec::new());
    for worker in &mut workers {
        read_samples.append(&mut worker.read_samples);
        write_samples.append(&mut worker.write_samples);
    }
    let operations = c.workers * c.ops;
    Ok(
        json!({"correct":true,"engine":c.engine,"workers_count":c.workers,"operations_per_worker":c.ops,
        "shards":c.shards,"read_percent":c.reads,"pass":if c.latency{"latency"}else{"throughput"},
        "directory":directory,"filesystem_type":filesystem_type,"wal_bytes":wal_bytes,"operations":operations,
        "acknowledged_writes":workers.iter().map(|w|w.writes).sum::<u64>(),"reads":workers.iter().map(|w|w.reads).sum::<u64>(),
        "wall_ns":wall_ns,"operations_per_second":operations as f64*1e9/wall_ns as f64,
        "process_cpu_before_ns":process_before,"process_cpu_after_ns":process_after,
        "process_cpu_ns":difference(process_before,process_after),
        "process_cpu_ns_per_operation":difference(process_before,process_after).map(|v|v as f64/operations as f64),
        "read_latency":quantiles(&mut read_samples),"write_latency":quantiles(&mut write_samples),
        "workers":workers.iter().map(Worker::row).collect::<Vec<_>>(),
        "lifecycle_ns":{"setup":setup_ns,"live_verify":live_verify_ns,"close":close_ns,"reopen":reopen_ns,
            "recovered_verify":recovered_verify_ns,"recovered_close":recovered_close_ns,"teardown":teardown_ns},
        "contract":{"payload_bytes":64,"native_clone":false,"writers_own_logically_disjoint_pairs":true,
            "random_state_routing_varies_between_processes":true,"sync_before_ack":true,"warmup_operations":0,
            "all_acknowledged_versions_clean_reopen_verified":true,"power_loss_test":false,
            "latency":"exact nearest-rank closed-loop full API call; no timer subtraction; p999 requires 100000 role samples",
            "timed_scope":"full calls including callback construction and synchronous retired-value Drop; barrier release and joins in batch wall/process CPU; lifecycle separately reported"}}),
    )
}
fn main() -> Result<()> {
    let a: Vec<_> = std::env::args().collect();
    if a.len() != 8 {
        return Err(invalid(
            "durable f8|reverse|candidate WORKERS OPS_PER_WORKER SHARDS READ_PERCENT throughput|latency /absolute/workspace/parent",
        ));
    }
    let number = |i: usize| a[i].parse::<usize>().map_err(|e| invalid(e.to_string()));
    let c = Config {
        engine: a[1].clone(),
        workers: number(2)?,
        ops: number(3)?,
        shards: number(4)?,
        reads: number(5)?,
        latency: a[6] == "latency",
        parent: PathBuf::from(&a[7]),
    };
    if !["f8", "reverse", "candidate"].contains(&c.engine.as_str())
        || ![1, 4, 8].contains(&c.workers)
        || c.ops == 0
        || c.ops > 100_000_000
        || !c.shards.is_power_of_two()
        || c.shards > 65536
        || ![0, 50].contains(&c.reads)
        || !["throughput", "latency"].contains(&a[6].as_str())
        || !c.parent.is_absolute()
    {
        return Err(invalid("invalid durable control arguments"));
    }
    let parent = c.parent.canonicalize()?;
    if !parent.starts_with("/workspace") || !parent.is_dir() {
        return Err(invalid(
            "WAL parent must be an existing absolute workspace directory",
        ));
    }
    let filesystem_type = filesystem(&parent)?;
    pin(0)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| invalid(e.to_string()))?
        .as_nanos();
    let directory = parent.join(format!(
        "p9-durable-{}-{}-{nonce}",
        c.engine,
        std::process::id()
    ));
    let create = Instant::now();
    std::fs::create_dir(&directory)?;
    std::fs::File::open(&parent)?.sync_all()?;
    let create_ns = create.elapsed().as_nanos();
    eprintln!("wal_directory={}; retained on failure", directory.display());
    let mut result = match c.engine.as_str() {
        "f8" => run::<nazo_state_f8::DurableStore<u64, Native>>(&c, &directory, filesystem_type),
        "reverse" => {
            run::<nazo_state_reverse::DurableStore<u64, Native>>(&c, &directory, filesystem_type)
        }
        _ => run::<nazo_state::DurableStore<u64, Native>>(&c, &directory, filesystem_type),
    }?;
    result["lifecycle_ns"]["directory_create_parent_sync"] = json!(create_ns);
    println!("{result}");
    Ok(())
}
