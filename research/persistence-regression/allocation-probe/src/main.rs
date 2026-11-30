//! Allocation requests on complete, synchronously durable public operations.
//! This binary is diagnostic only and intentionally reports no performance timer.

use serde::Serialize;
use serde_json::json;
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Key = [u8; 16];
const KEYS: usize = 128;

#[cfg(feature = "allocation-counts")]
mod allocation {
    use serde::Serialize;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
    pub struct Counts {
        pub alloc_calls: u64,
        pub alloc_requested_bytes: u64,
        pub realloc_calls: u64,
        pub realloc_old_layout_bytes: u64,
        pub realloc_requested_bytes: u64,
        pub dealloc_calls: u64,
        pub dealloc_layout_bytes: u64,
    }

    impl Counts {
        const ZERO: Self = Self {
            alloc_calls: 0,
            alloc_requested_bytes: 0,
            realloc_calls: 0,
            realloc_old_layout_bytes: 0,
            realloc_requested_bytes: 0,
            dealloc_calls: 0,
            dealloc_layout_bytes: 0,
        };

        pub fn add(&mut self, other: Self) {
            self.alloc_calls += other.alloc_calls;
            self.alloc_requested_bytes += other.alloc_requested_bytes;
            self.realloc_calls += other.realloc_calls;
            self.realloc_old_layout_bytes += other.realloc_old_layout_bytes;
            self.realloc_requested_bytes += other.realloc_requested_bytes;
            self.dealloc_calls += other.dealloc_calls;
            self.dealloc_layout_bytes += other.dealloc_layout_bytes;
        }

        pub fn requested_bytes(self) -> u64 {
            self.alloc_requested_bytes + self.realloc_requested_bytes
        }
    }

    thread_local! {
        // Const-initialized, destructor-free TLS: observing/updating the counters
        // does not allocate and requires no shared atomic or global lock.
        static ENABLED: Cell<bool> = const { Cell::new(false) };
        static COUNTS: Cell<Counts> = const { Cell::new(Counts::ZERO) };
    }

    #[inline]
    fn record(update: impl FnOnce(&mut Counts)) {
        if ENABLED.try_with(Cell::get).unwrap_or(false) {
            let _ = COUNTS.try_with(|counts| {
                let mut value = counts.get();
                update(&mut value);
                counts.set(value);
            });
        }
    }

    pub struct CountingSystem;

    // SAFETY: every operation forwards the original pointer, layout and size to
    // System. The side effect is only allocation-free, thread-local accounting.
    unsafe impl GlobalAlloc for CountingSystem {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record(|c| {
                c.alloc_calls += 1;
                c.alloc_requested_bytes += layout.size() as u64;
            });
            // SAFETY: the caller supplies the GlobalAlloc layout contract.
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record(|c| {
                c.alloc_calls += 1;
                c.alloc_requested_bytes += layout.size() as u64;
            });
            // SAFETY: forwarding the caller's valid allocation layout.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            record(|c| {
                c.realloc_calls += 1;
                c.realloc_old_layout_bytes += layout.size() as u64;
                c.realloc_requested_bytes += new_size as u64;
            });
            // SAFETY: the original pointer/layout/new-size contract is unchanged.
            unsafe { System.realloc(ptr, layout, new_size) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            record(|c| {
                c.dealloc_calls += 1;
                c.dealloc_layout_bytes += layout.size() as u64;
            });
            // SAFETY: forwarding the caller's original allocation and layout.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    struct Scope;
    impl Drop for Scope {
        fn drop(&mut self) {
            ENABLED.with(|enabled| enabled.set(false));
        }
    }

    pub fn measure<T>(operation: impl FnOnce() -> T) -> (T, Counts) {
        ENABLED.with(|enabled| assert!(!enabled.get(), "nested allocation scope"));
        COUNTS.with(|counts| counts.set(Counts::ZERO));
        ENABLED.with(|enabled| enabled.set(true));
        let scope = Scope;
        let result = operation();
        drop(scope);
        (result, COUNTS.with(Cell::get))
    }
}

#[cfg(feature = "allocation-counts")]
#[global_allocator]
static ALLOCATOR: allocation::CountingSystem = allocation::CountingSystem;

#[derive(Debug, Serialize)]
struct Config {
    engine: String,
    payload_bytes: usize,
    directory: PathBuf,
}

impl Config {
    fn parse() -> Result<Self> {
        let mut engine = "candidate".to_string();
        let mut payload_bytes = 64;
        let mut directory = None;
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            if name == "--help" {
                println!(
                    "--engine baseline|prior|candidate --payload 64|4096 --directory EXT4_PARENT\nCreates and removes one new owned child. Exactly 128 prefilled keys, 128 replacement inserts, then one tx2. Allocation diagnostic only; no timing result."
                );
                std::process::exit(0);
            }
            let value = args
                .next()
                .ok_or_else(|| io::Error::other(format!("missing value for {name}")))?;
            match name.as_str() {
                "--engine" => engine = value,
                "--payload" => payload_bytes = value.parse()?,
                "--directory" => directory = Some(PathBuf::from(value)),
                _ => return Err(io::Error::other(format!("unknown argument {name}")).into()),
            }
        }
        if !["baseline", "prior", "candidate"].contains(&engine.as_str())
            || ![64, 4096].contains(&payload_bytes)
        {
            return Err(io::Error::other("unsupported engine or payload size").into());
        }
        Ok(Self {
            engine,
            payload_bytes,
            directory: directory.ok_or_else(|| io::Error::other("--directory is required"))?,
        })
    }
}

enum Backend {
    Baseline(nazo_regression_baseline::DurableStore<Key, Vec<u8>>),
    Prior(nazo_regression_prior::DurableStore<Key, Vec<u8>>),
    Candidate(nazo_regression_candidate::DurableStore<Key, Vec<u8>>),
}

impl Backend {
    fn tx2_shards(&self) -> [usize; 2] {
        match self {
            Self::Baseline(store) => [
                store.__research_shard(&key(0)),
                store.__research_shard(&key(1)),
            ],
            Self::Prior(store) => [
                store.__research_shard(&key(0)),
                store.__research_shard(&key(1)),
            ],
            Self::Candidate(store) => [
                store.__research_shard(&key(0)),
                store.__research_shard(&key(1)),
            ],
        }
    }

    fn open(engine: &str, directory: &Path) -> io::Result<Self> {
        match engine {
            "baseline" => Ok(Self::Baseline(
                nazo_regression_baseline::DurableStore::open(directory)?,
            )),
            "prior" => Ok(Self::Prior(nazo_regression_prior::DurableStore::open(
                directory,
            )?)),
            "candidate" => Ok(Self::Candidate(
                nazo_regression_candidate::DurableStore::open(directory)?,
            )),
            _ => unreachable!(),
        }
    }

    // The caller's owned Vec allocation and the returned old Vec's destruction
    // intentionally occur inside the measured closure around this method.
    fn insert(&self, key: Key, value: &[u8]) -> io::Result<bool> {
        let old = match self {
            Self::Baseline(store) => store.insert(key, value.to_vec())?,
            Self::Prior(store) => store.insert(key, value.to_vec())?,
            Self::Candidate(store) => store.insert(key, value.to_vec())?,
        };
        let replaced = old.is_some();
        drop(old);
        Ok(replaced)
    }

    fn tx2(&self, first: &[u8], second: &[u8]) -> io::Result<()> {
        match self {
            Self::Baseline(store) => store.transaction([key(0), key(1)], |_| {
                (
                    [
                        nazo_regression_baseline::Change::set(first.to_vec()),
                        nazo_regression_baseline::Change::set(second.to_vec()),
                    ],
                    (),
                )
            }),
            Self::Prior(store) => store.transaction([key(0), key(1)], |_| {
                (
                    [
                        nazo_regression_prior::Change::set(first.to_vec()),
                        nazo_regression_prior::Change::set(second.to_vec()),
                    ],
                    (),
                )
            }),
            Self::Candidate(store) => store.transaction([key(0), key(1)], |_| {
                (
                    [
                        nazo_regression_candidate::Change::set(first.to_vec()),
                        nazo_regression_candidate::Change::set(second.to_vec()),
                    ],
                    (),
                )
            }),
        }
    }

    fn equal(&self, key: &Key, expected: &[u8]) -> io::Result<bool> {
        match self {
            Self::Baseline(store) => store.read(key, |value| value.is_some_and(|v| v == expected)),
            Self::Prior(store) => store.read(key, |value| value.is_some_and(|v| v == expected)),
            Self::Candidate(store) => store.read(key, |value| value.is_some_and(|v| v == expected)),
        }
    }

    fn len(&self) -> io::Result<usize> {
        match self {
            Self::Baseline(store) => store.resident_len(),
            Self::Prior(store) => store.resident_len(),
            Self::Candidate(store) => store.resident_len(),
        }
    }
}

fn key(index: usize) -> Key {
    let mut value = [0; 16];
    value[..8].copy_from_slice(&(index as u64).to_le_bytes());
    value[8..].copy_from_slice(&0x5045_5253_4953_5431_u64.to_le_bytes());
    value
}

fn template(length: usize) -> Vec<u8> {
    let mut bytes = vec![0; length];
    let mut state = 0x5045_5253_4953_5431_u64;
    for byte in &mut bytes {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *byte = state as u8;
    }
    bytes
}

fn payload(bytes: &mut [u8], index: usize, sequence: u64) {
    bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
    bytes[8..16].copy_from_slice(&sequence.to_le_bytes());
}

fn verify(store: &Backend, length: usize, sequences: &[u64; KEYS]) -> io::Result<()> {
    if store.len()? != KEYS {
        return Err(io::Error::other("unexpected key count"));
    }
    let mut value = template(length);
    for (index, sequence) in sequences.iter().copied().enumerate() {
        payload(&mut value, index, sequence);
        if !store.equal(&key(index), &value)? {
            return Err(io::Error::other(format!("payload mismatch at key {index}")));
        }
    }
    Ok(())
}

fn ext4_parent(path: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(path)?;
    let path = fs::canonicalize(path)?;
    let name = CString::new(path.as_os_str().as_bytes())?;
    let mut info = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: name is NUL-terminated and statfs receives a valid output pointer.
    if unsafe { libc::statfs(name.as_ptr(), info.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful statfs initialized its output.
    let info = unsafe { info.assume_init() };
    if info.f_type != 0xef53 {
        return Err(io::Error::other(format!(
            "expected ext-family filesystem magic 0xef53, observed {:#x}",
            info.f_type
        )));
    }
    Ok(path)
}

struct OwnedDirectory(PathBuf);
impl Drop for OwnedDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(config: Config) -> Result<serde_json::Value> {
    let parent = ext4_parent(&config.directory)?;
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let directory = parent.join(format!(
        "allocation-{}-{}-{nonce}",
        config.engine,
        std::process::id()
    ));
    fs::create_dir(&directory)?;
    let directory = OwnedDirectory(directory);
    let store = Backend::open(&config.engine, &directory.0)?;
    let tx2_shards = store.tx2_shards();
    let mut value = template(config.payload_bytes);
    for index in 0..KEYS {
        payload(&mut value, index, 0);
        assert!(!store.insert(key(index), &value)?);
    }

    let mut per_operation = Vec::with_capacity(KEYS);
    let mut sequences = [0; KEYS];
    for (index, sequence) in sequences.iter_mut().enumerate() {
        *sequence = index as u64 + 1;
        payload(&mut value, index, *sequence);
        let (result, counts) = allocation::measure(|| store.insert(key(index), &value));
        assert!(result?, "expected replacement of a prefilled key");
        per_operation.push(counts);
    }
    verify(&store, config.payload_bytes, &sequences)?;

    let mut first = template(config.payload_bytes);
    let mut second = template(config.payload_bytes);
    sequences[0] = KEYS as u64 + 1;
    sequences[1] = KEYS as u64 + 1;
    payload(&mut first, 0, sequences[0]);
    payload(&mut second, 1, sequences[1]);
    let (result, transaction) = allocation::measure(|| store.tx2(&first, &second));
    result?;
    verify(&store, config.payload_bytes, &sequences)?;
    drop(store);

    let recovered = Backend::open(&config.engine, &directory.0)?;
    verify(&recovered, config.payload_bytes, &sequences)?;
    drop(recovered);
    fs::remove_dir_all(&directory.0)?;

    let mut totals = allocation::Counts::default();
    for counts in &per_operation {
        totals.add(*counts);
    }
    Ok(json!({
        "schema":1,"config":config,"keys":KEYS,"shards":256,
        "hash_mode":"production RandomState; no fixed-hash feature enabled",
        "allocator":"diagnostic wrapper delegates every operation to std::alloc::System",
        "filesystem_magic":"0xef53 (ext-family; mount receipt distinguishes ext4)",
        "replacement_insert":{
            "operations":KEYS,"prefilled_keys":KEYS,
            "all_operation_counts_identical":per_operation.iter().all(|c|*c==per_operation[0]),
            "total_counts":totals,"total_requested_bytes":totals.requested_bytes(),
            "per_operation_counts":per_operation,
            "scope":"one complete public insert per already present key, including caller to_vec, journal framing/sync/publication and returned old-value destruction"
        },
        "atomic_tx2":{
            "operations":1,"key_shards":tx2_shards,"counts":transaction,"total_requested_bytes":transaction.requested_bytes(),
            "scope":"one complete two-key transaction on existing keys, including both callback to_vec allocations and all internal retirement destruction"
        },
        "verification":{"all_payload_bytes":true,"exact_cardinality":true,"before_tx":true,"after_tx":true,"after_reopen":true},
        "count_scope":"single initiating thread only; counters are off for setup, verification, recovery, aggregates, output and teardown; alloc_zeroed contributes to alloc_calls; requested bytes are allocator request sizes, not RSS, physical copies, retained/live memory or device traffic; realloc may reuse its address",
        "durability":"unchanged synchronous public APIs; no fsync suppression, mock file or alternate persistence path",
        "performance_timing":false,"directory_removed_on_return":true
    }))
}

fn main() {
    match Config::parse().and_then(run) {
        Ok(output) => println!("{output}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
